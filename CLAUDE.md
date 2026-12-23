# Media Hub

Catálogo de películas, series y podcasts para Windows, con reproductor propio (Tauri 2, Rust, React y libmpv). Es una
versión de [K-Movies](https://github.com/Kobayashi82/K-Movies). Lo que hace está en el [README](README.md); aquí, lo que
hay que saber para seguir trabajando en ella.

## Dónde lo dejamos (23-12-2026)

La 5.8.0 está publicada y no queda nada a medias.

- **Ideas sin decidir:** un cuadro de órdenes con Ctrl+K, colecciones automáticas en la barra lateral y pruebas
  automáticas de la interfaz dentro del repositorio.
- **Descartado:** ver la biblioteca desde el móvil o la tele.

## Compilar y probar

| Orden | Qué hace |
|---|---|
| `npm run tauri dev` | Desarrollo, con recarga en caliente |
| `npm run build` | Comprueba los tipos y compila la interfaz |
| `cargo test --lib` (en `src-tauri`) | Pruebas de Rust |
| `npm run tauri build` | Ejecutable final, unos 7 minutos. **Sustituye `bin/MediaHub.exe`** |
| `node node_modules/@tauri-apps/cli/tauri.js build` | Lo mismo sin tocar `bin`: queda en `src-tauri/target/release` |

Las pruebas marcadas `#[ignore]` usan la red o la biblioteca de verdad: se lanzan de una en una, mirando antes qué hacen.

Para abrir la app **sin tocar la biblioteca real**:

- `KMOVIES_DATA_DIR=<carpeta>` usa otra carpeta de datos y no hace la copia de seguridad diaria.
- Con esa carpeta vacía, el primer arranque se trae los ajustes y la biblioteca de K-Movies si está instalado. Para
  evitarlo, se cambia también `LOCALAPPDATA`.
- Para manejarla con Playwright: `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` y
  `WEBVIEW2_USER_DATA_FOLDER=<carpeta>`.

## Costumbres

- Comentarios, `README.md`, commits y notas de publicación, en español. `README.en.md` es el original de K-Movies y no
  recoge los cambios de Media Hub.
- Cada texto de la interfaz va en los dos idiomas: `src/i18n/locales/en.json` y `es.json`.
- Un commit por versión, con el título `X.Y.Z: qué cambia`. El número va en `package.json`, `src-tauri/Cargo.toml`,
  `src-tauri/Cargo.lock` y `src-tauri/tauri.conf.json`.
- Un comando de Rust que tarda lleva `#[tauri::command(async)]`; si no, congela la ventana mientras trabaja.
- La carpeta de datos y la base de datos siguen llamándose `serieshub`. La carpeta sale de `appDirectoriesOverride`, en
  `tauri.conf.json`, y no del identificador. Si se cambia, quien ya usa la app se la encuentra vacía.

## Publicar una versión

1. Probar el ejecutable final, no solo la versión de desarrollo.
2. Crear la publicación como borrador: `gh release create vX.Y.Z --draft --target main --title "Media Hub X.Y.Z"
   --notes-file <archivo>`. Las notas son para quien usa la app.
3. Subir **el mismo programa con dos nombres**, `MediaHub.exe` y `SeriesHub.exe`. Las versiones anteriores a la 5.5.0
   buscan el segundo; sin él no se enteran de la actualización.
4. Comparar el sha256 que da GitHub con el del programa probado y publicar: `gh release edit vX.Y.Z --draft=false
   --latest`. Desde ese momento se ofrece a todas las copias instaladas.

## Saltar la cabecera ([segments.rs](src-tauri/src/segments.rs))

- Primero mira los capítulos con nombre del archivo, que pocos traen. Si no los hay, compara el sonido del episodio con
  el de hasta 3 vecinos de temporada: lo que se repite es la cabecera.
- Necesita 2 episodios de la misma temporada, o 3 si un narrador habla encima de la música.
- En algunas series no encuentra nada, y es a propósito: mejor no enseñar el botón que saltar a un sitio equivocado.
- La prueba `real_episodes` lo ejecuta con vídeos de verdad; cómo lanzarla está en el propio archivo.
