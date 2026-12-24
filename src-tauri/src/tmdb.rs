//! Cliente mínimo de la API v3 de TMDb.

use crate::parse::normalize;
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

const API: &str = "https://api.themoviedb.org/3";
pub const IMAGE_BASE: &str = "https://image.tmdb.org/t/p";

#[derive(Clone)]
pub struct Tmdb {
    http: reqwest::Client,
    key: String,
    /// Peticiones simultáneas: TMDb tolera bastantes, pero en el primer escaneo de una
    /// biblioteca grande conviene no saturar ni a TMDb ni a la conexión.
    limit: Arc<Semaphore>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: i64,
    pub title: String,
    pub original_title: String,
    pub year: Option<i32>,
    pub popularity: f64,
    pub poster_path: Option<String>,
    pub overview: String,
}

#[derive(Default)]
pub struct Details {
    /// `movie` | `series`
    pub kind: &'static str,
    pub tmdb_id: i64,
    pub imdb_id: Option<String>,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub release_date: Option<String>,
    pub runtime: Option<i64>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub certification: Option<String>,
    pub original_language: Option<String>,
    pub genres: Vec<String>,
    pub countries: Vec<String>,
    pub languages: Vec<String>,
    pub rating: Option<f64>,
    pub votes: Option<i64>,
    pub trailer_key: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    /// En series, los creadores.
    pub directors: Vec<PersonRef>,
    pub cast: Vec<PersonRef>,
    /// Solo en series.
    pub tv: Option<TvInfo>,
}

/// Lo propio de una serie: estado, temporadas y sus episodios.
#[derive(Default)]
pub struct TvInfo {
    pub status: Option<String>,
    pub season_count: Option<i64>,
    pub episode_total: Option<i64>,
    /// Números de temporada que tiene en TMDb (0 = especiales).
    pub seasons: Vec<i64>,
    /// Se rellenan con `Tmdb::season` antes de guardar la ficha.
    pub episodes: Vec<EpisodeInfo>,
    /// Temporadas que no se han podido descargar: sus episodios se dejan como estaban.
    pub failed: Vec<i64>,
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub name: String,
    pub logo: Option<String>,
    pub priority: i64,
}

/// Plataformas de un país, por tipo. `link`: la página de TMDb (con los enlaces de JustWatch).
#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WatchProviders {
    pub link: Option<String>,
    pub flatrate: Vec<Provider>,
    pub free: Vec<Provider>,
    pub rent: Vec<Provider>,
    pub buy: Vec<Provider>,
}

/// Un episodio de TMDb.
pub struct EpisodeInfo {
    pub season: i64,
    pub episode: i64,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime: Option<i64>,
    pub still_path: Option<String>,
    pub rating: Option<f64>,
}

/// Una película de la filmografía de una persona (de TMDb, la tengas o no).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonCredit {
    pub tmdb_id: i64,
    pub title: String,
    pub year: Option<i32>,
    pub poster_path: Option<String>,
    /// `director` | `cast`
    pub role: &'static str,
    pub character: Option<String>,
    pub popularity: f64,
}

pub struct PersonRef {
    pub tmdb_id: i64,
    pub name: String,
    pub character: Option<String>,
    pub profile_path: Option<String>,
}

fn str_of(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string)
}

fn year_of(date: Option<&str>) -> Option<i32> {
    date.and_then(|d| d.get(..4)).and_then(|y| y.parse().ok())
}

/// ¿Ha contestado TMDb que eso no existe?
pub fn not_found(e: &anyhow::Error) -> bool {
    e.downcast_ref::<reqwest::Error>().and_then(|e| e.status()) == Some(reqwest::StatusCode::NOT_FOUND)
}

impl Tmdb {
    pub fn new(http: reqwest::Client, key: &str) -> Self {
        Tmdb { http, key: key.trim().to_string(), limit: Arc::new(Semaphore::new(6)) }
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let _permit = self.limit.acquire().await?;
        // Admite la clave v3 (32 caracteres) y el token de lectura v4 (un JWT).
        let bearer = self.key.starts_with("eyJ");
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut req = self.http.get(format!("{API}{path}")).query(query);
            req = if bearer { req.bearer_auth(&self.key) } else { req.query(&[("api_key", &self.key)]) };
            match req.send().await {
                Ok(resp) if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS && attempt < 6 => {
                    let wait = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1u64);
                    tokio::time::sleep(Duration::from_secs(wait.max(1))).await;
                }
                Ok(resp) if resp.status() == reqwest::StatusCode::UNAUTHORIZED => bail!("tmdb_unauthorized"),
                Ok(resp) if resp.status().is_server_error() && attempt < 4 => {
                    tokio::time::sleep(Duration::from_millis(500 * attempt)).await;
                }
                // Sin la dirección en los errores: lleva la clave, y van a parar al registro.
                Ok(resp) => {
                    let value = async { resp.error_for_status()?.json().await }.await;
                    return value.map_err(|e: reqwest::Error| e.without_url().into());
                }
                Err(e) if (e.is_timeout() || e.is_connect()) && attempt < 4 => {
                    tokio::time::sleep(Duration::from_millis(800 * attempt)).await;
                }
                Err(e) => return Err(e.without_url().into()),
            }
        }
    }

    /// Comprueba que la clave funciona.
    pub async fn validate(&self) -> Result<()> {
        self.get("/configuration", &[]).await.map(|_| ())
    }

    pub async fn search(&self, title: &str, year: Option<i32>, language: &str) -> Result<Vec<Candidate>> {
        let year_s = year.map(|y| y.to_string());
        let mut q = vec![("query", title), ("language", language), ("include_adult", "false")];
        if let Some(y) = &year_s {
            q.push(("year", y));
        }
        let mut res = self.get("/search/movie", &q).await?;
        // Con año a veces falla (el archivo trae el año de estreno local): reintenta sin él.
        if year.is_some() && res["results"].as_array().is_none_or(|a| a.is_empty()) {
            q.pop();
            res = self.get("/search/movie", &q).await?;
        }
        Ok(res["results"]
            .as_array()
            .map(|a| a.iter().map(candidate).collect())
            .unwrap_or_default())
    }

    pub async fn find_by_imdb(&self, imdb_id: &str) -> Result<Option<i64>> {
        let res = self.get(&format!("/find/{imdb_id}"), &[("external_source", "imdb_id")]).await?;
        Ok(res["movie_results"].as_array().and_then(|a| a.first()).and_then(|m| m["id"].as_i64()))
    }

    /// Todas las películas de una persona: las que dirigió y en las que actúa.
    pub async fn person_credits(&self, person_id: i64, language: &str) -> Result<Vec<PersonCredit>> {
        let v = self.get(&format!("/person/{person_id}/movie_credits"), &[("language", language)]).await?;
        Ok(person_credits(&v))
    }

    /// Una película concreta como candidato (para cuando se pega un enlace o un id).
    pub async fn candidate_by_id(&self, id: i64, language: &str) -> Result<Candidate> {
        let v = self.get(&format!("/movie/{id}"), &[("language", language)]).await?;
        Ok(candidate(&v))
    }

    /// Ficha completa en `language` (p. ej. `es-ES`), completando con inglés lo que falte.
    pub async fn details(&self, id: i64, language: &str) -> Result<Details> {
        let lang = language.split('-').next().unwrap_or("en");
        let videos_lang = format!("{lang},en,null");
        let v = self
            .get(
                &format!("/movie/{id}"),
                &[
                    ("language", language),
                    ("append_to_response", "credits,videos,release_dates,images"),
                    ("include_video_language", &videos_lang),
                    ("include_image_language", lang),
                ],
            )
            .await?;
        if v.get("id").is_none() {
            return Err(anyhow!("tmdb: película {id} no encontrada"));
        }

        let mut overview = str_of(&v, "overview");
        let mut tagline = str_of(&v, "tagline");
        let mut title = str_of(&v, "title");
        let mut trailer_key = pick_trailer(&v["videos"]["results"], lang);
        if lang != "en"
            && (overview.is_none() || title.is_none() || trailer_key.is_none())
            && let Ok(en) = self
                .get(&format!("/movie/{id}"), &[("language", "en-US"), ("append_to_response", "videos")])
                .await
        {
            overview = overview.or_else(|| str_of(&en, "overview"));
            tagline = tagline.or_else(|| str_of(&en, "tagline"));
            title = title.or_else(|| str_of(&en, "title"));
            trailer_key = trailer_key.or_else(|| pick_trailer(&en["videos"]["results"], "en"));
        }

        let region = language.split('-').nth(1).unwrap_or("US");
        let release_date = str_of(&v, "release_date");
        let crew = v["credits"]["crew"].as_array().cloned().unwrap_or_default();
        let cast = v["credits"]["cast"].as_array().cloned().unwrap_or_default();
        let person = |p: &Value, character: bool| PersonRef {
            tmdb_id: p["id"].as_i64().unwrap_or_default(),
            name: str_of(p, "name").unwrap_or_default(),
            character: if character { str_of(p, "character") } else { None },
            profile_path: str_of(p, "profile_path"),
        };
        let list = |key: &str, field: &str| -> Vec<String> {
            v[key].as_array().map(|a| a.iter().filter_map(|x| str_of(x, field)).collect()).unwrap_or_default()
        };

        Ok(Details {
            kind: "movie",
            tmdb_id: id,
            imdb_id: str_of(&v, "imdb_id"),
            original_title: str_of(&v, "original_title"),
            title: title.or_else(|| str_of(&v, "original_title")).unwrap_or_default(),
            year: year_of(release_date.as_deref()),
            release_date,
            runtime: v["runtime"].as_i64().filter(|r| *r > 0),
            overview,
            tagline,
            certification: pick_certification(&v["release_dates"]["results"], region),
            original_language: str_of(&v, "original_language"),
            genres: list("genres", "name"),
            countries: list("production_countries", "iso_3166_1"),
            languages: list("spoken_languages", "iso_639_1"),
            rating: v["vote_average"].as_f64().filter(|r| *r > 0.0),
            votes: v["vote_count"].as_i64(),
            trailer_key,
            // El póster en el idioma de la información si lo hay (con el título traducido).
            poster_path: pick_poster(&v["images"]["posters"], lang).or_else(|| str_of(&v, "poster_path")),
            backdrop_path: str_of(&v, "backdrop_path"),
            directors: crew.iter().filter(|p| p["job"] == "Director").map(|p| person(p, false)).collect(),
            cast: cast.iter().take(20).map(|p| person(p, true)).collect(),
            tv: None,
        })
    }

    /// Recomendaciones de TMDb para una película o serie (sin las de adultos).
    pub async fn recommendations(&self, kind: &str, id: i64, language: &str) -> Result<Vec<Candidate>> {
        let path = if kind == "series" { format!("/tv/{id}/recommendations") } else { format!("/movie/{id}/recommendations") };
        let v = self.get(&path, &[("language", language)]).await?;
        Ok(v["results"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|m| !m["adult"].as_bool().unwrap_or(false))
                    .map(|m| if kind == "series" { candidate_tv(m) } else { candidate(m) })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Dónde se puede ver (datos de JustWatch vía TMDb) en un país: suscripción, gratis, alquiler y compra.
    pub async fn watch_providers(&self, kind: &str, id: i64, region: &str) -> Result<Option<WatchProviders>> {
        let path = if kind == "series" { format!("/tv/{id}/watch/providers") } else { format!("/movie/{id}/watch/providers") };
        let v = self.get(&path, &[]).await?;
        let r = &v["results"][region];
        if r.is_null() {
            return Ok(None);
        }
        let list = |key: &str| -> Vec<Provider> {
            let mut out: Vec<Provider> = r[key]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|p| Provider {
                            name: str_of(p, "provider_name").unwrap_or_default(),
                            logo: str_of(p, "logo_path"),
                            priority: p["display_priority"].as_i64().unwrap_or(99),
                        })
                        .collect()
                })
                .unwrap_or_default();
            out.sort_by_key(|p| p.priority);
            out
        };
        let mut free = list("free");
        free.extend(list("ads"));
        Ok(Some(WatchProviders {
            link: str_of(r, "link"),
            flatrate: list("flatrate"),
            free,
            rent: list("rent"),
            buy: list("buy"),
        }))
    }

    // -----------------------------------------------------------------------
    // Series

    pub async fn search_tv(&self, title: &str, year: Option<i32>, language: &str) -> Result<Vec<Candidate>> {
        let year_s = year.map(|y| y.to_string());
        let mut q = vec![("query", title), ("language", language), ("include_adult", "false")];
        if let Some(y) = &year_s {
            q.push(("first_air_date_year", y));
        }
        let mut res = self.get("/search/tv", &q).await?;
        if year.is_some() && res["results"].as_array().is_none_or(|a| a.is_empty()) {
            q.pop();
            res = self.get("/search/tv", &q).await?;
        }
        Ok(res["results"].as_array().map(|a| a.iter().map(candidate_tv).collect()).unwrap_or_default())
    }

    pub async fn find_tv_by_imdb(&self, imdb_id: &str) -> Result<Option<i64>> {
        let res = self.get(&format!("/find/{imdb_id}"), &[("external_source", "imdb_id")]).await?;
        Ok(res["tv_results"].as_array().and_then(|a| a.first()).and_then(|m| m["id"].as_i64()))
    }

    pub async fn tv_candidate_by_id(&self, id: i64, language: &str) -> Result<Candidate> {
        let v = self.get(&format!("/tv/{id}"), &[("language", language)]).await?;
        Ok(candidate_tv(&v))
    }

    /// Ficha de una serie (sin los episodios: van aparte, por temporada, con `season`).
    pub async fn tv_details(&self, id: i64, language: &str) -> Result<Details> {
        let lang = language.split('-').next().unwrap_or("en");
        let videos_lang = format!("{lang},en,null");
        let v = self
            .get(
                &format!("/tv/{id}"),
                &[
                    ("language", language),
                    ("append_to_response", "aggregate_credits,videos,content_ratings,external_ids,images"),
                    ("include_video_language", &videos_lang),
                    ("include_image_language", lang),
                ],
            )
            .await?;
        if v.get("id").is_none() {
            return Err(anyhow!("tmdb: serie {id} no encontrada"));
        }

        let mut overview = str_of(&v, "overview");
        let mut tagline = str_of(&v, "tagline");
        let mut title = str_of(&v, "name");
        let mut trailer_key = pick_trailer(&v["videos"]["results"], lang);
        if lang != "en"
            && (overview.is_none() || title.is_none() || trailer_key.is_none())
            && let Ok(en) = self.get(&format!("/tv/{id}"), &[("language", "en-US"), ("append_to_response", "videos")]).await
        {
            overview = overview.or_else(|| str_of(&en, "overview"));
            tagline = tagline.or_else(|| str_of(&en, "tagline"));
            title = title.or_else(|| str_of(&en, "name"));
            trailer_key = trailer_key.or_else(|| pick_trailer(&en["videos"]["results"], "en"));
        }

        let region = language.split('-').nth(1).unwrap_or("US");
        let first_air = str_of(&v, "first_air_date");
        let list = |key: &str, field: &str| -> Vec<String> {
            v[key].as_array().map(|a| a.iter().filter_map(|x| str_of(x, field)).collect()).unwrap_or_default()
        };
        let creators = v["created_by"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| PersonRef {
                        tmdb_id: p["id"].as_i64().unwrap_or_default(),
                        name: str_of(p, "name").unwrap_or_default(),
                        character: None,
                        profile_path: str_of(p, "profile_path"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Reparto de toda la serie (aggregate_credits): cada actor con su personaje principal.
        let cast = v["aggregate_credits"]["cast"]
            .as_array()
            .map(|a| {
                a.iter()
                    .take(20)
                    .map(|p| PersonRef {
                        tmdb_id: p["id"].as_i64().unwrap_or_default(),
                        name: str_of(p, "name").unwrap_or_default(),
                        character: p["roles"].as_array().and_then(|r| r.first()).and_then(|r| str_of(r, "character")),
                        profile_path: str_of(p, "profile_path"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let runtime = v["episode_run_time"]
            .as_array()
            .and_then(|a| a.iter().filter_map(Value::as_i64).find(|r| *r > 0))
            .or_else(|| v["last_episode_to_air"]["runtime"].as_i64().filter(|r| *r > 0));
        let certification = v["content_ratings"]["results"].as_array().and_then(|results| {
            let of = |c: &str| results.iter().find(|r| r["iso_3166_1"] == c).and_then(|r| str_of(r, "rating"));
            of(region).or_else(|| of("US"))
        });
        let seasons = v["seasons"]
            .as_array()
            .map(|a| a.iter().filter_map(|s| s["season_number"].as_i64()).collect())
            .unwrap_or_default();
        let countries = v["origin_country"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
            .unwrap_or_default();

        Ok(Details {
            kind: "series",
            tmdb_id: id,
            imdb_id: v["external_ids"]["imdb_id"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
            original_title: str_of(&v, "original_name"),
            title: title.or_else(|| str_of(&v, "original_name")).unwrap_or_default(),
            year: year_of(first_air.as_deref()),
            release_date: first_air,
            runtime,
            overview,
            tagline,
            certification,
            original_language: str_of(&v, "original_language"),
            genres: list("genres", "name"),
            countries,
            languages: list("spoken_languages", "iso_639_1"),
            rating: v["vote_average"].as_f64().filter(|r| *r > 0.0),
            votes: v["vote_count"].as_i64(),
            trailer_key,
            poster_path: pick_poster(&v["images"]["posters"], lang).or_else(|| str_of(&v, "poster_path")),
            backdrop_path: str_of(&v, "backdrop_path"),
            directors: creators,
            cast,
            tv: Some(TvInfo {
                status: str_of(&v, "status"),
                season_count: v["number_of_seasons"].as_i64(),
                episode_total: v["number_of_episodes"].as_i64(),
                seasons,
                episodes: Vec::new(),
                failed: Vec::new(),
            }),
        })
    }

    /// Episodios de una temporada en `language`. Los títulos y sinopsis que no estén traducidos
    /// (vacíos, o el genérico "Episodio 3") se completan con los de inglés.
    pub async fn season(&self, id: i64, season: i64, language: &str) -> Result<Vec<EpisodeInfo>> {
        let v = self.get(&format!("/tv/{id}/season/{season}"), &[("language", language)]).await?;
        let mut episodes: Vec<EpisodeInfo> =
            v["episodes"].as_array().map(|a| a.iter().map(|e| episode_info(e, season)).collect()).unwrap_or_default();
        let generic = |t: &Option<String>| t.as_deref().is_none_or(|t| GENERIC_EPISODE.is_match(t));
        if !language.starts_with("en")
            && episodes.iter().any(|e| generic(&e.title) || e.overview.is_none())
            && let Ok(en) = self.get(&format!("/tv/{id}/season/{season}"), &[("language", "en-US")]).await
        {
            let en_eps = en["episodes"].as_array().cloned().unwrap_or_default();
            for e in &mut episodes {
                let Some(other) = en_eps.iter().find(|x| x["episode_number"].as_i64() == Some(e.episode)) else { continue };
                if generic(&e.title)
                    && let Some(t) = str_of(other, "name").filter(|t| !GENERIC_EPISODE.is_match(t))
                {
                    e.title = Some(t);
                }
                if e.overview.is_none() {
                    e.overview = str_of(other, "overview");
                }
            }
        }
        Ok(episodes)
    }
}

static GENERIC_EPISODE: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^(episod(e|io)|cap[ií]tulo|épisode|folge|episodio)\s*\d+$").unwrap());

fn episode_info(e: &Value, season: i64) -> EpisodeInfo {
    EpisodeInfo {
        season,
        episode: e["episode_number"].as_i64().unwrap_or_default(),
        title: str_of(e, "name"),
        overview: str_of(e, "overview"),
        air_date: str_of(e, "air_date"),
        runtime: e["runtime"].as_i64().filter(|r| *r > 0),
        still_path: str_of(e, "still_path"),
        rating: e["vote_average"].as_f64().filter(|r| *r > 0.0),
    }
}

fn candidate_tv(m: &Value) -> Candidate {
    Candidate {
        id: m["id"].as_i64().unwrap_or_default(),
        title: str_of(m, "name").unwrap_or_default(),
        original_title: str_of(m, "original_name").unwrap_or_default(),
        year: year_of(m["first_air_date"].as_str()),
        popularity: m["popularity"].as_f64().unwrap_or_default(),
        poster_path: str_of(m, "poster_path"),
        overview: str_of(m, "overview").unwrap_or_default(),
    }
}

/// Las películas de `/person/{id}/movie_credits`: las que dirigió y en las que actúa (con sus
/// personajes juntos si hace varios), sin las de adultos.
fn person_credits(v: &Value) -> Vec<PersonCredit> {
    let mut out: Vec<PersonCredit> = Vec::new();
    let list = |key: &str| v[key].as_array().cloned().unwrap_or_default();
    let credit = |m: &Value, role: &'static str, character: Option<String>| PersonCredit {
        tmdb_id: m["id"].as_i64().unwrap_or_default(),
        title: str_of(m, "title").or_else(|| str_of(m, "original_title")).unwrap_or_default(),
        year: year_of(m["release_date"].as_str()),
        poster_path: str_of(m, "poster_path"),
        role,
        character,
        popularity: m["popularity"].as_f64().unwrap_or_default(),
    };
    for m in list("crew").iter().filter(|m| m["job"] == "Director" && m["adult"] != true) {
        if !out.iter().any(|c| c.role == "director" && c.tmdb_id == m["id"].as_i64().unwrap_or_default()) {
            out.push(credit(m, "director", None));
        }
    }
    for m in list("cast").iter().filter(|m| m["adult"] != true) {
        let id = m["id"].as_i64().unwrap_or_default();
        let character = str_of(m, "character");
        // Varios personajes en la misma película: van juntos.
        match out.iter_mut().find(|c| c.role == "cast" && c.tmdb_id == id) {
            Some(c) => {
                if let Some(ch) = character {
                    c.character = Some(c.character.take().map_or(ch.clone(), |prev| format!("{prev} / {ch}")));
                }
            }
            None => out.push(credit(m, "cast", character)),
        }
    }
    out
}

fn candidate(m: &Value) -> Candidate {
    Candidate {
        id: m["id"].as_i64().unwrap_or_default(),
        title: str_of(m, "title").unwrap_or_default(),
        original_title: str_of(m, "original_title").unwrap_or_default(),
        year: year_of(m["release_date"].as_str()),
        popularity: m["popularity"].as_f64().unwrap_or_default(),
        poster_path: str_of(m, "poster_path"),
        overview: str_of(m, "overview").unwrap_or_default(),
    }
}

/// Tráiler de YouTube: preferimos oficial, de tipo "Trailer" y en el idioma pedido.
fn pick_trailer(videos: &Value, lang: &str) -> Option<String> {
    let videos = videos.as_array()?;
    videos
        .iter()
        .filter(|v| v["site"] == "YouTube" && v["key"].is_string())
        .max_by_key(|v| {
            let mut score = 0;
            if v["type"] == "Trailer" {
                score += 8;
            } else if v["type"] == "Teaser" {
                score += 4;
            }
            if v["iso_639_1"] == lang {
                score += 4;
            } else if v["iso_639_1"] == "en" {
                score += 2;
            }
            if v["official"] == true {
                score += 1;
            }
            score
        })
        .and_then(|v| str_of(v, "key"))
}

/// El póster mejor valorado en ese idioma (`images.posters`, pedidos ya solo en ese idioma).
fn pick_poster(posters: &Value, lang: &str) -> Option<String> {
    let score = |p: &Value| (p["vote_average"].as_f64().unwrap_or(0.0), p["vote_count"].as_i64().unwrap_or(0));
    posters
        .as_array()?
        .iter()
        .filter(|p| p["iso_639_1"] == lang)
        .max_by(|a, b| {
            let (sa, sb) = (score(a), score(b));
            sa.0.total_cmp(&sb.0).then(sa.1.cmp(&sb.1))
        })
        .and_then(|p| str_of(p, "file_path"))
}

/// Clasificación por edades del país pedido; si no hay, la de EE. UU.
fn pick_certification(results: &Value, region: &str) -> Option<String> {
    let results = results.as_array()?;
    let of = |country: &str| {
        results
            .iter()
            .find(|r| r["iso_3166_1"] == country)
            .and_then(|r| r["release_dates"].as_array())
            .and_then(|dates| dates.iter().find_map(|d| str_of(d, "certification")))
    };
    of(region).or_else(|| of("US"))
}

/// Un título dentro del otro, palabra por palabra y con al menos 2 palabras ("Moon Lovers Scarlet Heart
/// Ryeo" contiene "Scarlet Heart Ryeo"): cuenta como bastante parecido, aunque no tanto como igual.
fn contained(a: &str, b: &str) -> f64 {
    let (wa, wb): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    let (short, long) = if wa.len() <= wb.len() { (&wa, &wb) } else { (&wb, &wa) };
    if short.len() < 2 || short.len() == long.len() {
        return 0.0;
    }
    if long.windows(short.len()).any(|w| w == short.as_slice()) { 0.85 } else { 0.0 }
}

/// Elige el mejor candidato para un título y año. `None` si ninguno es suficientemente parecido.
pub fn best_match(candidates: &[Candidate], title: &str, year: Option<i32>) -> Option<i64> {
    let wanted = normalize(title);
    if wanted.is_empty() {
        return None;
    }
    let max_pop = candidates.iter().map(|c| c.popularity).fold(1.0, f64::max);
    candidates
        .iter()
        .map(|c| {
            let sim = strsim::jaro_winkler(&wanted, &normalize(&c.title))
                .max(strsim::jaro_winkler(&wanted, &normalize(&c.original_title)))
                .max(contained(&wanted, &normalize(&c.title)))
                .max(contained(&wanted, &normalize(&c.original_title)));
            let year_score = match (year, c.year) {
                (Some(a), Some(b)) if a == b => 0.25,
                (Some(a), Some(b)) if (a - b).abs() == 1 => 0.15,
                (Some(_), _) => -0.15,
                (None, _) => 0.0,
            };
            let score = sim * 0.75 + year_score + 0.1 * (c.popularity / max_pop);
            (c.id, sim, score)
        })
        .filter(|(_, sim, _)| *sim >= 0.8)
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(id, _, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: i64, title: &str, year: i32, popularity: f64) -> Candidate {
        Candidate {
            id,
            title: title.into(),
            original_title: title.into(),
            year: Some(year),
            popularity,
            poster_path: None,
            overview: String::new(),
        }
    }

    #[test]
    fn person_credits_join_roles_and_characters() {
        let v = serde_json::json!({
            "cast": [
                { "id": 1, "title": "Uno", "release_date": "2001-05-01", "character": "A" },
                { "id": 1, "title": "Uno", "release_date": "2001-05-01", "character": "B" },
                { "id": 2, "title": "", "original_title": "Dos", "release_date": "" },
                { "id": 3, "title": "X", "adult": true }
            ],
            "crew": [
                { "id": 1, "title": "Uno", "job": "Director" },
                { "id": 4, "title": "Cuatro", "job": "Writer" }
            ]
        });
        let c = person_credits(&v);
        let summary: Vec<_> = c.iter().map(|c| (c.role, c.tmdb_id, c.title.as_str(), c.year, c.character.as_deref())).collect();
        assert_eq!(
            summary,
            vec![
                ("director", 1, "Uno", None, None),
                ("cast", 1, "Uno", Some(2001), Some("A / B")),
                ("cast", 2, "Dos", None, None),
            ]
        );
    }

    #[test]
    fn prefers_year_then_popularity() {
        let cs = [c(1, "Dune", 1984, 40.0), c(2, "Dune", 2021, 200.0), c(3, "Dune Drifter", 2020, 5.0)];
        assert_eq!(best_match(&cs, "Dune", Some(1984)), Some(1));
        assert_eq!(best_match(&cs, "Dune", None), Some(2));
        assert_eq!(best_match(&cs, "Something else", None), None);
        let k = [c(66433, "Scarlet Heart: Ryeo", 2016, 14.0)];
        assert_eq!(best_match(&k, "Moon Lovers Scarlet Heart Ryeo", None), Some(66433));
        // Una sola palabra no basta.
        assert_eq!(best_match(&[c(9, "Dune Drifter", 2020, 5.0)], "Drifter", None), None);
    }
}
