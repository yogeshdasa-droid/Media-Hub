//! Extrae título y año del nombre de un archivo o carpeta de película.

use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub title: String,
    pub year: Option<i32>,
    pub imdb_id: Option<String>,
}

static IMDB_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\btt\d{7,9}\b").unwrap());
static BRACKET_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\[(]((?:19|20)\d{2})[\])]").unwrap());
static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]|\{[^}]*\}").unwrap());
static EMPTY_PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(\s*\)").unwrap());
// Sufijo de copia que ponen Windows o K-Movies al repetir un nombre: "Patata (2)".
static COPY_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(\d{1,2}\)\s*$").unwrap());
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b((?:19|20)\d{2})\b").unwrap());
// Solo palabras inequívocamente técnicas: "Web", "Dual" o "Limited" pueden ser parte de un título.
static JUNK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(",
        r"2160p|1080p|1080i|720p|576p|480p|4k|uhd|hdr10?\+?|hdr|dolby\s?vision|",
        r"blu-?ray|bdrip|brrip|bdremux|remux|web-?dl|web-?rip|hdtv|hdrip|dvdrip|dvdscr|",
        r"x264|x265|h\s?264|h\s?265|hevc|xvid|divx|10bit|",
        r"aac|ac3|eac3|dd\+?5\s1|ddp5\s1|dts(?:-hd)?|truehd|atmos|",
        r"proper|repack|extended|unrated|remastered|directors\s?cut",
        r")\b"
    ))
    .unwrap()
});
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
static GENERIC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(movie|video|film|pelicula|cd\s?\d|disc\s?\d|part\s?\d|vts_\d+_\d+)$").unwrap());

/// Analiza un nombre sin extensión (p. ej. `Blade.Runner.2049.2017.1080p.BluRay`).
pub fn parse_name(name: &str) -> Parsed {
    let imdb_id = IMDB_ID.find(name).map(|m| m.as_str().to_string());
    let mut s = COPY_SUFFIX.replace(name, "").into_owned();
    s = IMDB_ID.replace_all(&s, " ").into_owned();
    s = BRACKET_YEAR.replace_all(&s, " $1 ").into_owned();
    s = BRACKETS.replace_all(&s, " ").into_owned();
    s = EMPTY_PARENS.replace_all(&s, " ").into_owned();
    s = s.replace(['_', '.'], " ");
    s = SPACES.replace_all(&s, " ").trim().to_string();

    // El año válido es el último que no esté al principio ("2001 A Space Odyssey 1968").
    let mut year = None;
    let mut cut = s.len();
    for m in YEAR.find_iter(&s) {
        if m.start() == 0 {
            continue;
        }
        year = m.as_str().parse().ok();
        cut = m.start();
    }
    let mut title = s[..cut].to_string();
    // Sin año, lo que sigue al título suelen ser datos técnicos ("Dune Part Two 1080p WEB-DL").
    // Con año también puede haberlos antes ("Alien Directors Cut 1979").
    if let Some(m) = JUNK.find(&title).filter(|m| m.start() > 0) {
        title.truncate(m.start());
    }
    let title = title
        .trim_end_matches(|c: char| c == '(' || c == '-' || c == '[' || c.is_whitespace())
        .trim()
        .to_string();

    Parsed { title, year, imdb_id }
}

/// Analiza la ruta de un vídeo. Si el nombre del archivo es genérico o no tiene año
/// y la carpeta sí, usa la carpeta (`Matrix (1999)/movie.mkv`).
pub fn parse_path(path: &Path, library_root: &Path) -> Parsed {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let from_file = parse_name(stem);
    let parent = path.parent().filter(|p| *p != library_root && p.starts_with(library_root));
    let Some(dir_name) = parent.and_then(|p| p.file_name()).and_then(|s| s.to_str()) else {
        return from_file;
    };
    let from_dir = parse_name(dir_name);
    let generic = GENERIC.is_match(stem.trim()) || from_file.title.chars().count() < 2;
    let imdb_id = from_file.imdb_id.clone().or(from_dir.imdb_id.clone());
    if generic || (from_file.year.is_none() && from_dir.year.is_some()) {
        Parsed { imdb_id, ..from_dir }
    } else {
        Parsed { imdb_id, ..from_file }
    }
}

// ---------------------------------------------------------------------------
// Series

/// Un episodio: la serie (de la carpeta o del nombre) y su temporada y número.
#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeParsed {
    pub title: String,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub episode_end: Option<i32>,
}

// "S01E02", "s02e01", "S01E01E02", "S01E01-E02", "S1 E3".
static SXXEYY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z0-9])s(\d{1,2})[ ._-]?e(\d{1,3})(?:[ ._-]?-?[ ._-]?e(\d{1,3}))?").unwrap());
// "02E01" (sin la S).
static NNENN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z0-9])(\d{1,2})e(\d{1,3})(?:[^0-9]|$)").unwrap());
// "1x02".
static NXNN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z0-9])(\d{1,2})x(\d{2,3})(?:[^a-z0-9]|$)").unwrap());
// "Episode 5", "Ep 05", "Capítulo 3", "E05".
static EPISODE_ONLY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^a-z0-9])(?:episode|episodio|ep|cap[ií]tulo|cap|e)[ ._-]?(\d{1,3})(?:[^0-9]|$)").unwrap()
});
// "01 - Título", "01. Título".
static LEADING_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,3})(?:\s*[-.)]\s*|\s+)").unwrap());
// Carpeta de temporada: "Season 1", "Temporada 2", "S03", "Derry Girls S01", "Series 2".
static SEASON_DIR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z0-9])(?:season|temporada|series|s)[ ._-]?(\d{1,2})$").unwrap());
static SPECIALS_DIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(specials?|especiales?|season 0+)$").unwrap());
// Lo que sobra en el nombre de la carpeta de una serie: "S01-S10", "S01 - S03", "Season 1-3", "S1", "+ Specials".
static SERIES_JUNK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\+.*$|",
        r"\b(?:season|seasons|temporadas?|series)\s*\d{1,2}(?:\s*-\s*\d{1,2})?\b|",
        r"\bs\d{1,2}(?:\s*-\s*s?\d{1,2})?\b|",
        r"\b(?:complete|completa|integral)\b"
    ))
    .unwrap()
});

/// Título y año de una serie a partir del nombre de su carpeta (`Little Britain (2003) Season 1-3 S01-S03 + Specials`).
pub fn parse_series_name(name: &str) -> Parsed {
    let cleaned = SERIES_JUNK.replace_all(name, " ");
    let mut p = parse_name(&cleaned);
    // Sin año entre paréntesis, uno suelto al final también vale ("Fawlty Towers 1975").
    if p.title.is_empty() {
        p = parse_name(name);
    }
    p
}

fn num(m: Option<regex::Match>) -> Option<i32> {
    m.and_then(|m| m.as_str().parse().ok())
}

/// Temporada y episodio del nombre de un archivo (sin extensión).
pub fn parse_episode_name(stem: &str) -> (Option<i32>, Option<i32>, Option<i32>, Option<usize>) {
    if let Some(c) = SXXEYY.captures(stem) {
        let start = c.get(0).map(|m| m.start());
        return (num(c.get(1)), num(c.get(2)), num(c.get(3)), start);
    }
    if let Some(c) = NNENN.captures(stem).or_else(|| NXNN.captures(stem)) {
        let start = c.get(0).map(|m| m.start());
        return (num(c.get(1)), num(c.get(2)), None, start);
    }
    if let Some(c) = EPISODE_ONLY.captures(stem) {
        let start = c.get(0).map(|m| m.start());
        return (None, num(c.get(1)), None, start);
    }
    if let Some(c) = LEADING_NUMBER.captures(stem) {
        return (None, num(c.get(1)), None, Some(0));
    }
    (None, None, None, None)
}

/// Analiza un vídeo de una carpeta de series. La serie es la primera carpeta bajo la raíz de la
/// biblioteca; si el vídeo está suelto en la raíz, lo que va antes de `S01E02` en su nombre.
pub fn parse_episode_path(path: &Path, library_root: &Path) -> EpisodeParsed {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let rel = path.strip_prefix(library_root).unwrap_or(path);
    let dirs: Vec<&str> = rel
        .parent()
        .map(|p| p.components().filter_map(|c| c.as_os_str().to_str()).collect())
        .unwrap_or_default();

    let (mut season, episode, episode_end, at) = parse_episode_name(stem);

    let series = match dirs.first() {
        Some(dir) => parse_series_name(dir),
        None => {
            // Suelto en la raíz: "The IT Crowd - S01E01 - Yesterday's Jam".
            let head = at.map_or(stem, |i| &stem[..i]);
            let head = head.trim_end_matches(|c: char| c == '-' || c == '.' || c == '_' || c.is_whitespace());
            parse_series_name(if head.is_empty() { stem } else { head })
        }
    };

    if season.is_none() && episode.is_some() {
        // La temporada, de la carpeta más cercana que la diga; si no, la 1.
        season = dirs.iter().skip(1).rev().find_map(|d| {
            if SPECIALS_DIR.is_match(d.trim()) {
                Some(0)
            } else {
                SEASON_DIR.captures(d.trim()).and_then(|c| num(c.get(1)))
            }
        });
        season = season.or(Some(1));
    }

    EpisodeParsed { title: series.title, year: series.year, season, episode, episode_end }
}

/// Normaliza un título para compararlo: minúsculas, sin acentos ni puntuación.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            '\'' | '’' => continue,
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> (String, Option<i32>) {
        let r = parse_name(name);
        (r.title, r.year)
    }

    #[test]
    fn typical_names() {
        assert_eq!(p("Inception (2010)"), ("Inception".into(), Some(2010)));
        assert_eq!(p("The.Dark.Knight.2008.1080p.BluRay.x264-GROUP"), ("The Dark Knight".into(), Some(2008)));
        assert_eq!(p("Blade.Runner.2049.2017.2160p.UHD"), ("Blade Runner 2049".into(), Some(2017)));
        assert_eq!(p("2001 A Space Odyssey (1968)"), ("2001 A Space Odyssey".into(), Some(1968)));
        assert_eq!(p("1917"), ("1917".into(), None));
        assert_eq!(p("Buddy"), ("Buddy".into(), None));
        assert_eq!(p("Amélie [2001] [BDRip]"), ("Amélie".into(), Some(2001)));
        assert_eq!(p("Toy_Story_1995"), ("Toy Story".into(), Some(1995)));
        assert_eq!(p("Alien - 1979"), ("Alien".into(), Some(1979)));
        assert_eq!(p("Dune.Part.Two.1080p.WEB-DL"), ("Dune Part Two".into(), None));
        assert_eq!(p("Sacrifice (tt1234567)"), ("Sacrifice".into(), None));
        assert_eq!(p("Charlotte's Web"), ("Charlotte's Web".into(), None));
        assert_eq!(p("Back.to.the.Future.1985.REMASTERED.1080p"), ("Back to the Future".into(), Some(1985)));
        assert_eq!(p("Ocean's Eleven 2001 DD5.1"), ("Ocean's Eleven".into(), Some(2001)));
        assert_eq!(p("Patata (2)"), ("Patata".into(), None));
        assert_eq!(p("Inception (2010) (3)"), ("Inception".into(), Some(2010)));
        assert_eq!(p("Inception (2010) (3)"), ("Inception".into(), Some(2010)));
    }

    #[test]
    fn imdb_in_name() {
        assert_eq!(parse_name("Sacrifice (tt1234567)").imdb_id.as_deref(), Some("tt1234567"));
    }

    #[test]
    fn uses_folder_when_better() {
        let root = Path::new("V:/Videos/Peliculas");
        let r = parse_path(Path::new("V:/Videos/Peliculas/The Matrix (1999)/movie.mkv"), root);
        assert_eq!((r.title.as_str(), r.year), ("The Matrix", Some(1999)));
        let r = parse_path(Path::new("V:/Videos/Peliculas/Heat (1995)/Heat.mkv"), root);
        assert_eq!((r.title.as_str(), r.year), ("Heat", Some(1995)));
        let r = parse_path(Path::new("V:/Videos/Peliculas/Buddy.mp4"), root);
        assert_eq!((r.title.as_str(), r.year), ("Buddy", None));
    }

    fn series(name: &str) -> (String, Option<i32>) {
        let r = parse_series_name(name);
        (r.title, r.year)
    }

    #[test]
    fn series_folder_names() {
        assert_eq!(series("Benidorm S01-S10"), ("Benidorm".into(), None));
        assert_eq!(series("Derry Girls S01 - S03"), ("Derry Girls".into(), None));
        assert_eq!(series("Fawlty Towers 1975 S01-S02"), ("Fawlty Towers".into(), Some(1975)));
        assert_eq!(series("Little Britain (2003) Season 1-3 S01-S03 + Specials"), ("Little Britain".into(), Some(2003)));
        assert_eq!(series("Little Britain USA (2008) Season 1 S01 + Extras"), ("Little Britain USA".into(), Some(2008)));
        assert_eq!(series("Moon Lovers Scarlet Heart Ryeo S1"), ("Moon Lovers Scarlet Heart Ryeo".into(), None));
        assert_eq!(series("Resident Alien  S01-S04"), ("Resident Alien".into(), None));
        assert_eq!(series("The IT Crowd (2006)"), ("The IT Crowd".into(), Some(2006)));
        assert_eq!(series("The Traitors Australia S02"), ("The Traitors Australia".into(), None));
        assert_eq!(series("What We Do In The Shadows  S01-S06"), ("What We Do In The Shadows".into(), None));
        assert_eq!(series("Breaking.Bad.Complete.1080p.BluRay"), ("Breaking Bad".into(), None));
    }

    fn ep(path: &str) -> (String, Option<i32>, Option<i32>) {
        let r = parse_episode_path(Path::new(path), Path::new("G:/SERIES"));
        (r.title, r.season, r.episode)
    }

    #[test]
    fn episode_paths() {
        assert_eq!(ep("G:/SERIES/Benidorm S01-S10/Season 10/Benidorm S10E03.mp4"), ("Benidorm".into(), Some(10), Some(3)));
        assert_eq!(
            ep("G:/SERIES/Derry Girls S01 - S03/Derry Girls S02/Derry.Girls.S02E04.Episode.4.mkv"),
            ("Derry Girls".into(), Some(2), Some(4))
        );
        assert_eq!(
            ep("G:/SERIES/The Traitors Australia S02/The Traitors Australia.s02e07.Episode 7.mp4"),
            ("The Traitors Australia".into(), Some(2), Some(7))
        );
        assert_eq!(
            ep("G:/SERIES/Little Britain (2003) Season 1-3 S01-S03 + Specials/Specials/Little Britain (2003) - S00E13 - The Jonathan Ross interview (576p DVD x265 Ghost).mkv"),
            ("Little Britain".into(), Some(0), Some(13))
        );
        assert_eq!(
            ep("G:/SERIES/Little Britain USA (2008) Season 1 S01 + Extras/Featurettes/Bloopers.mkv"),
            ("Little Britain USA".into(), None, None)
        );
        assert_eq!(
            ep("G:/SERIES/What We Do In The Shadows  S01-S06/What We Do In The Shadows  S02/What We Do in the Shadows 02E07.mkv"),
            ("What We Do In The Shadows".into(), Some(2), Some(7))
        );
        assert_eq!(ep("G:/SERIES/Show/Season 2/03 - Something.mkv"), ("Show".into(), Some(2), Some(3)));
        assert_eq!(ep("G:/SERIES/Show/Temporada 1/Show 1x05.mkv"), ("Show".into(), Some(1), Some(5)));
        assert_eq!(ep("G:/SERIES/The IT Crowd - S01E02 - Calamity Jen.mp4"), ("The IT Crowd".into(), Some(1), Some(2)));
        let r = parse_episode_path(Path::new("G:/SERIES/X/X S01E01E02.mkv"), Path::new("G:/SERIES"));
        assert_eq!((r.episode, r.episode_end), (Some(1), Some(2)));
    }

    #[test]
    fn normalizes() {
        assert_eq!(normalize("Amélie: El Fabuloso Destino"), "amelie el fabuloso destino");
        assert_eq!(normalize("Fast & Furious"), "fast furious");
        assert_eq!(normalize("Ocean's Eleven"), "oceans eleven");
    }
}
