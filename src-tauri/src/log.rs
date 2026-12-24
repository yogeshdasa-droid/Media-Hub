//! El programa final no tiene consola, así que los mensajes de error (`eprintln!`) no se veían en ningún sitio. Aquí
//! se mandan a `media-hub.log`, en la carpeta de datos. Se guarda ese archivo y el anterior.

use std::fs::OpenOptions;
use std::os::windows::io::IntoRawHandle;
use std::path::Path;

const NAME: &str = "media-hub.log";
/// A partir de este tamaño se empieza uno nuevo (al arrancar).
const MAX_BYTES: u64 = 512 * 1024;

/// Desde aquí, todo lo que salga por stderr (también un cierre inesperado) queda en el archivo. En desarrollo no:
/// se ve en la consola.
pub fn start(data_dir: &Path) {
    if cfg!(debug_assertions) {
        return;
    }
    if let Err(e) = redirect(data_dir) {
        eprintln!("[log] {e}");
    }
}

fn redirect(dir: &Path) -> std::io::Result<()> {
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
    std::fs::create_dir_all(dir)?;
    rotate(dir);
    let file = OpenOptions::new().create(true).append(true).open(dir.join(NAME))?;
    // SAFETY: el archivo se queda abierto hasta que se cierra el programa (nadie más cierra ese identificador).
    if unsafe { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    eprintln!("=== Media Hub {} · {} UTC", env!("CARGO_PKG_VERSION"), now());
    Ok(())
}

fn rotate(dir: &Path) {
    let path = dir.join(NAME);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join("media-hub.old.log"));
    }
}

/// Fecha y hora, con el calendario de SQLite para no traer una librería solo para esto.
fn now() -> String {
    rusqlite::Connection::open_in_memory()
        .and_then(|c| c.query_row("SELECT datetime('now')", [], |r| r.get(0)))
        .unwrap_or_default()
}

/// Algo impide arrancar: se dice en una ventana de Windows. Sin esto el programa se cierra sin más y parece que no
/// hace nada.
pub fn fatal(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    eprintln!("[fatal] {text}");
    let (text, title) = (wide(text), wide("Media Hub"));
    // SAFETY: cadenas terminadas en 0; sin ventana padre.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_a_new_file_when_it_grows() {
        let dir = std::env::temp_dir().join(format!("mediahub-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(NAME), b"poco").unwrap();
        rotate(&dir);
        assert!(dir.join(NAME).exists());
        std::fs::write(dir.join(NAME), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        rotate(&dir);
        assert!(!dir.join(NAME).exists() && dir.join("media-hub.old.log").exists());
        assert_eq!(now().len(), 19);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
