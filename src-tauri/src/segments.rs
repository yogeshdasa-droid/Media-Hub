//! Qué se puede saltar en un vídeo: el resumen, la cabecera y los créditos.
//!
//! Primero se miran los capítulos del archivo. Como casi ninguno trae la cabecera marcada, en las
//! series se busca además por el sonido: la sintonía es el tramo que se repite entre un episodio y
//! sus vecinos de temporada. De cada episodio se guarda una huella (unos 35 KB en la caché), así que
//! su audio solo se lee una vez.

use crate::mpv::{Event, Mpv};
use crate::parse::normalize;
use crate::{AppState, db};
use anyhow::{Result, bail};
use rusqlite::params;
use serde::Serialize;
use std::collections::HashSet;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, Once};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Recap,
    Intro,
    Credits,
}

/// Un tramo que se puede saltar, en segundos.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub kind: Kind,
    pub start: f64,
    pub end: f64,
}

pub fn has(list: &[Segment], kind: Kind) -> bool {
    list.iter().any(|s| s.kind == kind)
}

// ---------------------------------------------------------------------------
// Capítulos

/// Lo que dura como mucho una cabecera o un resumen. Hay archivos con un capítulo "Intro" que llega
/// hasta los créditos (solo marca dónde empieza): esos no sirven.
const MAX_OPENING: f64 = 240.0;
/// Un tramo más corto no merece un botón.
const MIN_CHAPTER: f64 = 8.0;

fn kind_of(title: &str) -> Option<Kind> {
    Some(match normalize(title).as_str() {
        "recap" | "previously" | "previously on" | "resumen" | "anteriormente" | "en episodios anteriores" => Kind::Recap,
        "intro" | "introduction" | "opening" | "opening credits" | "opening titles" | "title sequence" | "main title"
        | "main titles" | "theme song" | "cabecera" | "introduccion" | "creditos iniciales" => Kind::Intro,
        "credits" | "end credits" | "closing credits" | "ending credits" | "outro" | "ending" | "end titles" | "creditos"
        | "creditos finales" => Kind::Credits,
        _ => return None,
    })
}

/// Los tramos que ya marca el archivo (`chapter-list` de mpv: título y comienzo de cada capítulo).
pub fn from_chapters(chapters: &serde_json::Value, duration: f64) -> Vec<Segment> {
    let list: Vec<(&str, f64)> = chapters
        .as_array()
        .map(|a| a.iter().filter_map(|c| Some((c["title"].as_str().unwrap_or(""), c["time"].as_f64()?))).collect())
        .unwrap_or_default();
    let mut out: Vec<Segment> = Vec::new();
    for (i, (title, start)) in list.iter().enumerate() {
        let Some(kind) = kind_of(title) else { continue };
        let segment = Segment { kind, start: *start, end: list.get(i + 1).map_or(duration, |c| c.1) };
        let length = segment.end - segment.start;
        let fits = if kind == Kind::Credits { segment.start > duration / 2.0 } else { length <= MAX_OPENING };
        if fits && length >= MIN_CHAPTER && !has(&out, kind) {
            out.push(segment);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Huella del sonido

/// Con 5,5 kHz basta: la huella solo mira de 200 a 2000 Hz.
const RATE: usize = 5512;
/// Muestras por ventana (0,74 s; larga, para que dé igual que dos episodios no estén alineados).
const WINDOW: usize = 4096;
/// Muestras entre una ventana y la siguiente (0,09 s).
const HOP: usize = 512;
/// Segundos por cada valor de la huella.
const STEP: f64 = HOP as f64 / RATE as f64;
const BANDS: usize = 33;
/// Por debajo de este volumen es silencio, que se parece a cualquier otro silencio: no cuenta.
const SILENCE: f32 = 40.0;
/// Valor de la huella para un momento en silencio.
const SILENT: u32 = 0;

/// La cabecera se busca en los primeros 10 minutos y los créditos en los últimos 4.
const HEAD: f64 = 600.0;
const TAIL: f64 = 240.0;

/// FFT de base 2 (`re` e `im` de longitud `WINDOW`, potencia de 2), con los giros ya calculados.
struct Fft {
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    fn new() -> Self {
        let angle = |k: usize| -2.0 * PI * k as f64 / WINDOW as f64;
        Fft {
            cos: (0..WINDOW / 2).map(|k| angle(k).cos() as f32).collect(),
            sin: (0..WINDOW / 2).map(|k| angle(k).sin() as f32).collect(),
        }
    }

    fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let bits = WINDOW.trailing_zeros();
        for i in 0..WINDOW {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < WINDOW {
            let stride = WINDOW / (half * 2);
            for block in (0..WINDOW).step_by(half * 2) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * stride], self.sin[k * stride]);
                    let (a, b) = (block + k, block + k + half);
                    let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    (re[b], im[b]) = (re[a] - x, im[a] - y);
                    re[a] += x;
                    im[a] += y;
                }
            }
            half *= 2;
        }
    }
}

/// Huella de Haitsma y Kalker: 32 bits por instante, cada uno dice si la diferencia de energía entre
/// dos bandas vecinas sube o baja. Aguanta cambios de volumen, de códec y de bitrate.
fn fingerprint(samples: &[i16]) -> Vec<u32> {
    let edges: Vec<usize> = (0..=BANDS)
        .map(|i| (200.0 * 10f64.powf(i as f64 / BANDS as f64) * WINDOW as f64 / RATE as f64).round() as usize)
        .collect();
    let shape: Vec<f32> =
        (0..WINDOW).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / (WINDOW - 1) as f64).cos()) as f32).collect();
    let fft = Fft::new();
    let (mut re, mut im) = (vec![0f32; WINDOW], vec![0f32; WINDOW]);
    let mut previous: Option<[f32; BANDS]> = None;
    let mut out = Vec::with_capacity(samples.len() / HOP);
    for frame in samples.windows(WINDOW).step_by(HOP) {
        let volume = (frame.iter().map(|s| f32::from(*s).powi(2)).sum::<f32>() / WINDOW as f32).sqrt();
        for i in 0..WINDOW {
            re[i] = f32::from(frame[i]) * shape[i];
            im[i] = 0.0;
        }
        fft.run(&mut re, &mut im);
        let energy: [f32; BANDS] =
            std::array::from_fn(|b| (edges[b]..edges[b + 1]).map(|k| re[k] * re[k] + im[k] * im[k]).sum());
        if let Some(before) = previous {
            let bits = (0..BANDS - 1)
                .filter(|&b| (energy[b + 1] - energy[b]) - (before[b + 1] - before[b]) > 0.0)
                .fold(0u32, |acc, b| acc | 1 << b);
            out.push(if volume < SILENCE { SILENT } else { bits });
        }
        previous = Some(energy);
    }
    out
}

/// Un tramo común a dos huellas: dónde empieza en la primera, cuánto dura (en pasos) y qué parte de
/// los bits no coincide (0 = idéntico; al azar sale 0,5).
#[derive(Clone, Copy, Debug)]
struct Match {
    start: usize,
    length: usize,
    errors: f64,
}

impl Match {
    /// Para elegir entre varios: cuanto más largo y más parecido, mejor.
    fn score(&self) -> f64 {
        self.length as f64 * (0.5 - self.errors)
    }
}

/// Pasos sobre los que se suaviza la comparación (2 s): un ruido suelto no corta el tramo.
const SMOOTH: usize = 21;
/// Bits distintos que se admiten en esos 2 s (37 %).
const MAX_ERRORS: u32 = (32 * SMOOTH as u32 * 37) / 100;

/// Desliza una huella sobre la otra y da, para cada posición, los trozos seguidos en los que casi
/// todos los bits coinciden (en orden).
fn slide(a: &[u32], b: &[u32], mut each: impl FnMut(&[Match])) {
    let (mut diff, mut runs): (Vec<u8>, Vec<Match>) = Default::default();
    for shift in 0..(a.len() + b.len()).saturating_sub(SMOOTH) {
        // `a` empieza en `from_a` cuando `b` empieza en `from_b`.
        let from_a = shift.saturating_sub(b.len());
        let from_b = b.len().saturating_sub(shift);
        if (a.len() - from_a).min(b.len() - from_b) < SMOOTH {
            continue;
        }
        diff.clear();
        diff.extend(a[from_a..].iter().zip(&b[from_b..]).map(|(x, y)| {
            if *x == SILENT || *y == SILENT { 16 } else { (x ^ y).count_ones() as u8 }
        }));
        runs.clear();
        let mut sum: u32 = diff[..SMOOTH].iter().map(|d| u32::from(*d)).sum();
        let (mut run, mut total) = (0usize, 0u64);
        let last = diff.len() - SMOOTH;
        for i in 0..=last {
            if i > 0 {
                sum = sum + u32::from(diff[i + SMOOTH - 1]) - u32::from(diff[i - 1]);
            }
            let fits = sum <= MAX_ERRORS;
            if fits {
                run += 1;
                total += u64::from(sum);
            }
            if run > 0 && (!fits || i == last) {
                let start = from_a + i + usize::from(fits) - run + SMOOTH / 2;
                runs.push(Match { start, length: run, errors: total as f64 / (run * SMOOTH * 32) as f64 });
                (run, total) = (0, 0);
            }
        }
        if !runs.is_empty() {
            each(&runs);
        }
    }
}

/// El trozo común más largo.
fn common(a: &[u32], b: &[u32]) -> Option<Match> {
    let mut best: Option<Match> = None;
    slide(a, b, |runs| {
        for run in runs {
            if best.is_none_or(|m| run.length > m.length) {
                best = Some(*run);
            }
        }
    });
    best
}

/// Pasos que caben en esos segundos.
const fn steps(seconds: usize) -> usize {
    seconds * RATE / HOP
}

/// Cabecera con un narrador encima (en "Little Britain" dice algo distinto en cada episodio): la
/// sintonía solo coincide a trozos, con huecos mientras habla. Como unos trozos sueltos pueden ser
/// cualquier música, dos vecinos tienen que dar el mismo principio y el mismo final.
fn narrated(own: &[u32], others: &[Print]) -> Option<Match> {
    let mut seen: Vec<Match> = Vec::new();
    for other in others {
        // Lo que suman los trozos, dónde empieza el primero y dónde acaba el último.
        let mut best = (0, 0, 0);
        slide(own, &other.values, |runs| {
            let mut chain = (0, 0, 0);
            for run in runs.iter().filter(|r| r.length >= steps(1)) {
                let end = run.start + run.length;
                chain = if chain.0 > 0 && run.start - chain.2 <= steps(25) {
                    (chain.0 + run.length, chain.1, end)
                } else {
                    (run.length, run.start, end)
                };
                best = best.max(chain);
            }
        });
        let (matched, start, end) = best;
        let found = Match { start, length: end - start, errors: 0.0 };
        if matched < steps(7) || !(steps(15)..=steps(120)).contains(&found.length) {
            continue;
        }
        let near = |x: usize, y: usize| x.abs_diff(y) <= steps(2);
        if seen.iter().any(|m| near(m.start, start) && near(m.start + m.length, end)) {
            return Some(found);
        }
        seen.push(found);
    }
    None
}

/// ¿Es la sintonía? Las coincidencias por casualidad son cortas o poco parecidas.
fn is_intro(m: &Match) -> bool {
    let seconds = m.length as f64 * STEP;
    seconds <= 180.0 && ((seconds >= 10.0 && m.errors <= 0.22) || (seconds >= 20.0 && m.errors <= 0.30))
}

fn is_credits(m: &Match) -> bool {
    let seconds = m.length as f64 * STEP;
    (15.0..=TAIL - 10.0).contains(&seconds) && m.errors <= 0.30
}

/// Qué trozo del episodio: el principio (cabecera) o el final (créditos).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Head,
    Tail,
}

/// La huella de un trozo de un episodio.
#[derive(Debug, PartialEq)]
struct Print {
    /// Lo que dura el episodio entero, en segundos.
    duration: f64,
    values: Vec<u32>,
}

const MAGIC: &[u8; 4] = b"MHF1";

impl Print {
    fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.duration.to_le_bytes());
        out.extend(self.values.iter().flat_map(|v| v.to_le_bytes()));
        out
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(MAGIC)?;
        let duration = f64::from_le_bytes(rest.get(..8)?.try_into().ok()?);
        let values = rest[8..].as_chunks().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        Some(Print { duration, values })
    }
}

/// Si el audio de un archivo no se deja leer en este tiempo (disco lento, archivo roto), se deja.
const TIMEOUT: Duration = Duration::from_secs(90);

/// Audio de `video` desde `start` (segundos), en mono a `RATE` Hz, y lo que dura el vídeo entero.
/// Lo descomprime libmpv, lo más rápido que puede, a un archivo que se borra enseguida.
fn audio(video: &Path, start: f64, length: f64, raw: &Path, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<(Vec<i16>, f64)> {
    let result = (|| {
        let (rate, raw_s) = (RATE.to_string(), raw.to_string_lossy().into_owned());
        let (start, length) = (format!("{start:.3}"), format!("{length:.3}"));
        let mpv = Mpv::new(&[
            ("vid", "no"),
            ("sid", "no"),
            ("sub-auto", "no"),
            ("ao", "pcm"),
            ("ao-pcm-file", &raw_s),
            ("ao-pcm-waveheader", "no"),
            ("audio-samplerate", &rate),
            ("audio-channels", "mono"),
            ("audio-format", "s16"),
            ("start", &start),
            ("length", &length),
            ("hr-seek", "yes"),
            ("keep-open", "no"),
        ])?;
        mpv.command(&["loadfile", &video.to_string_lossy()])?;
        let started = Instant::now();
        let mut duration = 0.0;
        loop {
            match mpv.wait_event(0.5) {
                Some(Event::FileLoaded) => {
                    duration = mpv.get("duration").and_then(|d| d.parse().ok()).unwrap_or(0.0);
                }
                Some(Event::EndFile { reason: 4, .. }) => bail!("audio_failed"),
                Some(Event::EndFile { .. } | Event::Shutdown) => break,
                _ if started.elapsed() > TIMEOUT => bail!("audio_timeout"),
                _ if cancelled() => bail!("cancelled"),
                _ => {}
            }
        }
        // Al cerrarse, mpv termina de escribir el archivo.
        drop(mpv);
        let samples = std::fs::read(raw)?.as_chunks().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        Ok((samples, duration))
    })();
    let _ = std::fs::remove_file(raw);
    result
}

/// Dónde empieza la parte del final que se escucha (como mucho, la segunda mitad).
fn tail_start(duration: f64) -> f64 {
    (duration - TAIL).max(duration / 2.0)
}

/// Las huellas que se están calculando ahora: si otro análisis necesita la misma, la espera en vez de
/// leer el archivo dos veces.
static BUSY: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);
static FREED: Condvar = Condvar::new();

struct Claim(PathBuf);

impl Claim {
    fn take(path: &Path) -> Self {
        let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        while busy.contains(path) {
            busy = FREED.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        busy.insert(path.to_path_buf());
        Claim(path.to_path_buf())
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
        FREED.notify_all();
    }
}

/// La huella de un trozo de un archivo: la guardada (si el archivo no ha cambiado) o, si no, se
/// calcula y se guarda.
fn print_of(dir: &Path, file_id: i64, video: &Path, part: Part, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Print> {
    let meta = std::fs::metadata(video)?;
    let modified = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let version = format!("{file_id}-{}-{modified}", meta.len());
    let saved = dir.join(format!("{version}.{}", if part == Part::Head { "head" } else { "tail" }));
    let _claim = Claim::take(&saved);
    if let Some(print) = std::fs::read(&saved).ok().and_then(|b| Print::from_bytes(&b)) {
        return Ok(print);
    }
    let raw = saved.with_extension(format!("{}.raw", if part == Part::Head { "head" } else { "tail" }));
    let print = match part {
        Part::Head => {
            let (mut samples, duration) = audio(video, 0.0, HEAD, &raw, cancelled)?;
            if duration < 60.0 {
                bail!("too_short");
            }
            samples.truncate((duration / 2.0 * RATE as f64) as usize);
            Print { duration, values: fingerprint(&samples) }
        }
        Part::Tail => {
            let duration = print_of(dir, file_id, video, Part::Head, cancelled)?.duration;
            let (samples, _) = audio(video, tail_start(duration), TAIL, &raw, cancelled)?;
            Print { duration, values: fingerprint(&samples) }
        }
    };
    // Fuera las de una versión anterior del mismo archivo.
    let prefix = format!("{file_id}-");
    for old in std::fs::read_dir(dir)?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && !name.starts_with(&version) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    std::fs::write(&saved, print.to_bytes())?;
    Ok(print)
}

/// Cuántos vecinos se comparan como mucho (el primer episodio de una temporada puede no llevar cabecera).
const NEIGHBOURS: i64 = 3;

/// Un archivo y sus vecinos (id y ruta).
type Neighbourhood = (PathBuf, Vec<(i64, PathBuf)>);

/// El archivo y sus vecinos de temporada, los más cercanos primero y a igual distancia el siguiente.
fn neighbours(conn: &rusqlite::Connection, file_id: i64) -> Result<Option<Neighbourhood>> {
    let Some((item, season, first, last)) = db::file_episode(conn, file_id)? else { return Ok(None) };
    if season == 0 {
        return Ok(None);
    }
    let path: String = conn.query_row("SELECT path FROM files WHERE id = ?1", [file_id], |r| r.get(0))?;
    let mut stmt = conn.prepare(
        "SELECT id, path, MAX(size) FROM files
         WHERE item_id = ?1 AND season = ?2 AND episode IS NOT NULL AND episode NOT BETWEEN ?3 AND ?4
         GROUP BY episode ORDER BY ABS(episode - ?4), episode DESC LIMIT ?5",
    )?;
    let near = stmt
        .query_map(params![item, season, first, last, NEIGHBOURS], |r| Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?))))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some((path.into(), near)))
}

/// Compara un trozo del episodio con el de sus vecinos, hasta que uno lo deja claro.
fn repeated(
    dir: &Path,
    own: (i64, &Path),
    near: &[(i64, PathBuf)],
    part: Part,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<Segment>> {
    let valid = if part == Part::Head { is_intro } else { is_credits };
    let read = |id: i64, path: &Path| print_of(dir, id, path, part, cancelled);
    let Some((first, rest)) = near.split_first() else { return Ok(None) };
    // El episodio y el primer vecino, a la vez: es lo que se espera la primera vez.
    let (own, first) = std::thread::scope(|s| {
        let other = s.spawn(|| read(first.0, &first.1));
        (read(own.0, own.1), other.join().unwrap_or_else(|_| Err(anyhow::anyhow!("panic"))))
    });
    let own = own?;
    let mut best: Option<Match> = None;
    let mut seen: Vec<Print> = Vec::new();
    // Un vecino que no se puede leer no impide mirar los demás.
    let mut others = std::iter::once(first).chain(rest.iter().map(|(id, path)| read(*id, path)));
    while best.is_none_or(|m| m.errors > 0.2)
        && let Some(other) = others.next()
    {
        if cancelled() {
            bail!("cancelled");
        }
        let Ok(other) = other else { continue };
        if let Some(m) = common(&own.values, &other.values).filter(valid)
            && best.is_none_or(|b| m.score() > b.score())
        {
            best = Some(m);
        }
        seen.push(other);
    }
    if best.is_none() && part == Part::Head {
        best = narrated(&own.values, &seen);
    }
    let (kind, from) = if part == Part::Head { (Kind::Intro, 0.0) } else { (Kind::Credits, tail_start(own.duration)) };
    Ok(best.map(|m| {
        let start = from + m.start as f64 * STEP;
        // Medio segundo antes del final: mejor oír la última nota que perderse el principio de la escena.
        Segment { kind, start, end: start + m.length as f64 * STEP - 0.5 }
    }))
}

/// Borra el audio a medias de un análisis que se cortó al cerrar la app (unos 6 MB cada uno).
fn sweep(dir: &Path) {
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if file.path().extension().is_some_and(|e| e == "raw") {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// Busca por el sonido la cabecera y los créditos de un episodio (lo que no esté ya en `known`) y los
/// va dando según aparecen. Bloquea unos segundos la primera vez (lee el audio del episodio y de sus
/// vecinos); después es inmediato. `cancelled` lo corta.
pub fn from_audio(
    app: &AppHandle,
    file_id: i64,
    known: &[Segment],
    cancelled: &(dyn Fn() -> bool + Sync),
    mut found: impl FnMut(Segment),
) -> Result<()> {
    let state = app.state::<AppState>();
    let Some((video, near)) = neighbours(&state.db(), file_id)? else { return Ok(()) };
    let dir = state.cache_dir.join("prints");
    std::fs::create_dir_all(&dir)?;
    static SWEPT: Once = Once::new();
    SWEPT.call_once(|| sweep(&dir));
    // La cabecera primero: es la que corre prisa.
    for (part, kind) in [(Part::Head, Kind::Intro), (Part::Tail, Kind::Credits)] {
        if !has(known, kind)
            && let Some(s) = repeated(&dir, (file_id, &video), &near, part, cancelled)?
        {
            found(s);
        }
    }
    Ok(())
}

/// El último episodio que interesa: al pasar a otro, lo que se estuviera preparando se deja.
static WANTED: AtomicI64 = AtomicI64::new(0);

/// Se va a ver este episodio: lo que se esté preparando de otro ya no corre prisa.
pub fn want(file_id: i64) {
    WANTED.store(file_id, Ordering::SeqCst);
}

/// Deja calculadas las huellas de un episodio que seguramente se vea ahora (se ha abierto su ficha),
/// para que el botón salga desde el principio.
pub fn prepare(app: &AppHandle, file_id: i64) {
    if WANTED.swap(file_id, Ordering::SeqCst) == file_id {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = from_audio(&app, file_id, &[], &|| WANTED.load(Ordering::SeqCst) != file_id, |_| {});
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chapters_with_names() {
        let chapters = json!([
            { "title": "Recap", "time": 1.0 },
            { "title": "Opening Credits", "time": 65.0 },
            { "title": "Scene 1", "time": 100.0 },
            { "title": "End Credits", "time": 2500.0 }
        ]);
        assert_eq!(
            from_chapters(&chapters, 2560.0),
            vec![
                Segment { kind: Kind::Recap, start: 1.0, end: 65.0 },
                Segment { kind: Kind::Intro, start: 65.0, end: 100.0 },
                Segment { kind: Kind::Credits, start: 2500.0, end: 2560.0 },
            ]
        );
        let spanish = json!([{ "title": "Introducción", "time": 0.0 }, { "title": "Capítulo 1", "time": 40.0 }, { "title": "Créditos", "time": 1300.0 }]);
        assert_eq!(from_chapters(&spanish, 1400.0).iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Intro, Kind::Credits]);
    }

    /// Casos de archivos reales: un "Intro" que llega hasta los créditos y unos créditos de 5 s.
    #[test]
    fn chapters_that_do_not_help() {
        let whole = json!([{ "title": "Scene 1", "time": 0.0 }, { "title": "Intro", "time": 77.0 }, { "title": "Outro", "time": 1520.0 }]);
        assert_eq!(from_chapters(&whole, 1574.0), vec![Segment { kind: Kind::Credits, start: 1520.0, end: 1574.0 }]);
        let short = json!([{ "title": "Scene 1", "time": 0.0 }, { "title": "End Credits", "time": 2639.0 }]);
        assert_eq!(from_chapters(&short, 2644.0), vec![]);
        let numbered = json!([{ "title": "Chapter 01", "time": 0.0 }, { "title": "", "time": 300.0 }]);
        assert_eq!(from_chapters(&numbered, 1400.0), vec![]);
        assert_eq!(from_chapters(&serde_json::Value::Null, 1400.0), vec![]);
    }

    /// Notas al azar (siempre las mismas para una semilla): hace de música o de escena.
    fn notes(seed: u64, seconds: f64) -> Vec<i16> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut out = Vec::new();
        while out.len() < (seconds * RATE as f64) as usize {
            let tones: [f64; 4] = std::array::from_fn(|_| 200.0 + (random() % 1800) as f64);
            for i in 0..RATE / 5 {
                let t = i as f64 / RATE as f64;
                out.push((tones.iter().map(|f| (2.0 * PI * f * t).sin()).sum::<f64>() * 2500.0) as i16);
            }
        }
        out.truncate((seconds * RATE as f64) as usize);
        out
    }

    #[test]
    fn finds_the_theme_two_episodes_share() {
        let theme = notes(7, 25.0);
        // La cabecera entra en momentos distintos, sin alinear, y en uno suena más baja.
        let one = [notes(1, 12.34), theme.clone(), notes(2, 30.0)].concat();
        let two = [notes(3, 31.0), theme.iter().map(|s| s / 3).collect(), notes(4, 20.0)].concat();
        let m = common(&fingerprint(&one), &fingerprint(&two)).unwrap();
        let (start, length) = (m.start as f64 * STEP, m.length as f64 * STEP);
        assert!((start - 12.34).abs() < 1.5, "empieza en {start}");
        assert!((length - 25.0).abs() < 2.0, "dura {length}");
        assert!(is_intro(&m), "{m:?}");
    }

    #[test]
    fn finds_a_theme_with_a_narrator_over_it() {
        let theme = notes(7, 30.0);
        let at = |seconds: f64| (seconds * RATE as f64) as usize;
        // La sintonía suena sola 5 s, el narrador habla 17 (cada vez otra cosa) y vuelve a oírse 8.
        let episode = |seed: u64, before: f64| {
            let voice = notes(seed, 17.0);
            let sound = [notes(seed + 1, before), theme[..at(5.0)].to_vec(), voice, theme[at(22.0)..].to_vec(), notes(seed + 2, 40.0)];
            Print { duration: 0.0, values: fingerprint(&sound.concat()) }
        };
        let (own, one, two) = (episode(10, 3.0), episode(20, 9.5), episode(30, 0.0));
        assert!(!common(&own.values, &one.values).is_some_and(|m| is_intro(&m)), "no llega de un tirón");
        let m = narrated(&own.values, &[one, two]).unwrap();
        let (start, end) = (m.start as f64 * STEP, (m.start + m.length) as f64 * STEP);
        assert!((start - 3.0).abs() < 1.5 && (end - 33.0).abs() < 1.5, "{start} – {end}");
        // Con un solo vecino no basta, y si el otro es de otra cosa, tampoco.
        let (one, other) = (episode(20, 9.5), Print { duration: 0.0, values: fingerprint(&notes(99, 70.0)) });
        assert!(narrated(&own.values, &[one, other]).is_none());
    }

    #[test]
    fn different_episodes_share_nothing() {
        // Con un silencio igual de largo en los dos: no es una cabecera.
        let quiet = vec![0i16; 20 * RATE];
        let one = [notes(1, 30.0), quiet.clone(), notes(2, 10.0)].concat();
        let two = [notes(3, 20.0), quiet, notes(4, 20.0)].concat();
        assert!(!common(&fingerprint(&one), &fingerprint(&two)).is_some_and(|m| is_intro(&m) || is_credits(&m)));
        assert!(common(&[], &[]).is_none());
    }

    #[test]
    fn prints_survive_the_disk() {
        let print = Print { duration: 1400.5, values: vec![1, u32::MAX, 0] };
        let bytes = print.to_bytes();
        assert_eq!(Print::from_bytes(&bytes), Some(print));
        assert_eq!(Print::from_bytes(&bytes[..10]), None);
        assert_eq!(Print::from_bytes(b"otra cosa"), None);
    }

    #[test]
    fn sweeps_only_the_leftovers() {
        let dir = std::env::temp_dir().join(format!("kmovies-sweep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["1-10-20.head", "1-10-20.tail.raw", "2-10-20.head.raw"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        sweep(&dir);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.file_name()).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, ["1-10-20.head"]);
    }

    /// Con vídeos de verdad: `KMOVIES_EPISODES="e1.mkv|e2.mkv|…" cargo test --release real_episodes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_episodes() {
        let dir = std::env::temp_dir().join(format!("kmovies-prints-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let list = std::env::var("KMOVIES_EPISODES").unwrap();
        let clock = |s: f64| format!("{}:{:04.1}", (s / 60.0) as u32, s % 60.0);
        let files: Vec<(i64, PathBuf)> = list.split('|').enumerate().map(|(i, p)| (i as i64, p.into())).collect();
        for (id, path) in &files {
            let near: Vec<_> = files.iter().filter(|f| f.0 != *id).cloned().collect();
            for part in [Part::Head, Part::Tail] {
                let started = Instant::now();
                let found = repeated(&dir, (*id, path), &near, part, &|| false).unwrap();
                let text = found.map_or("nada".into(), |s| format!("{} – {}", clock(s.start), clock(s.end)));
                println!("{id} {part:?}: {text} ({:.1} s)", started.elapsed().as_secs_f64());
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nearest_episodes_first() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE files (id INTEGER PRIMARY KEY, item_id INTEGER, path TEXT, size INTEGER, season INTEGER, episode INTEGER, episode_end INTEGER);
             INSERT INTO files VALUES (1, 1, 'e1', 5, 1, 1, NULL), (2, 1, 'e2', 5, 1, 2, NULL), (3, 1, 'e3', 5, 1, 3, NULL),
                (4, 1, 'e4', 5, 1, 4, NULL), (5, 1, 'e4 mejor', 9, 1, 4, NULL), (6, 1, 'otra temporada', 5, 2, 1, NULL),
                (7, 1, 'especial', 5, 0, 1, NULL), (8, 1, 'extra', 5, NULL, NULL, NULL), (9, 1, 'e9', 5, 1, 9, NULL);",
        )
        .unwrap();
        let near = |id: i64| neighbours(&conn, id).unwrap().map(|(_, l)| l.into_iter().map(|n| n.0).collect::<Vec<_>>());
        assert_eq!(near(3), Some(vec![5, 2, 1]));
        assert_eq!(near(6), Some(vec![]));
        assert_eq!(near(7), None);
        assert_eq!(near(8), None);
    }
}
