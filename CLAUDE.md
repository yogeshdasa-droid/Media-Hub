# Media Hub

Catálogo de películas, series y podcasts para Windows, con reproductor propio (Tauri 2, Rust, React y libmpv). Es una
versión de [K-Movies](https://github.com/Kobayashi82/K-Movies). Lo que hace está en el [README](README.md); aquí, lo que
hay que saber para seguir trabajando en ella.

## Dónde lo dejamos (24-12-2026)

La 5.9.0 está publicada y no queda nada a medias. Fue una revisión entera: arreglos para no perder datos (escaneo,
copias de archivos, podcasts, actualizaciones), volver a una copia de seguridad y diálogos que se manejan con el teclado.
Lo siguiente está sin elegir.

- **Sin probar en la app de verdad:** reproducir un podcast con la CSP puesta (el tráiler de YouTube sí se probó) y
  desconectar un disco a mitad de un escaneo (solo tiene pruebas de Rust).
- **Ideas sin decidir:** un cuadro de órdenes con Ctrl+K, colecciones automáticas en la barra lateral y pruebas
  automáticas de la interfaz dentro del repositorio.
- **Descartado:** ver la biblioteca desde el móvil o la tele.

## Compilar y probar

| Orden | Qué hace |
|---|---|
| `npm run tauri dev` | Desarrollo, con recarga en caliente |
| `npm run build` | Comprueba los tipos y compila la interfaz |
| `npm run check` | Todo lo que hay que pasar antes de un commit: textos, oxlint, tipos, clippy y pruebas de Rust |
| `cargo test --lib` (en `src-tauri`) | Pruebas de Rust |
| `npm run tauri build` | Ejecutable final, unos 7 minutos. **Sustituye `bin/MediaHub.exe`** |
| `node node_modules/@tauri-apps/cli/tauri.js build` | Lo mismo sin tocar `bin`: queda en `src-tauri/target/release` |

GitHub repite `npm run check` en cada push ([check.yml](.github/workflows/check.yml)).

Las pruebas marcadas `#[ignore]` usan la red o la biblioteca de verdad: se lanzan de una en una, mirando antes qué hacen.

Para abrir la app **sin tocar la biblioteca real**:

- `KMOVIES_DATA_DIR=<carpeta>` usa otra carpeta de datos y no hace la copia de seguridad diaria.
- Con esa carpeta vacía, el primer arranque se trae los ajustes y la biblioteca de K-Movies si está instalado. Para
  evitarlo, se cambia también `LOCALAPPDATA`.
- Con `KMOVIES_DATA_DIR` se puede tener abierta a la vez que la de verdad. Sin ella, el ejecutable final solo se abre una
  vez: la segunda enseña la que ya estaba.
- Para manejarla con Playwright: `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` y
  `WEBVIEW2_USER_DATA_FOLDER=<carpeta>`.

## Costumbres

- Comentarios, `README.md`, commits y notas de publicación, en español. `README.en.md` es el original de K-Movies y no
  recoge los cambios de Media Hub.
- Cada texto de la interfaz va en los dos idiomas: `src/i18n/locales/en.json` y `es.json`.
- Un commit por versión, con el título `X.Y.Z: qué cambia`. El número va en `package.json`, `src-tauri/Cargo.toml`,
  `src-tauri/Cargo.lock` y `src-tauri/tauri.conf.json`.
- Un diálogo nuevo usa `useModal` ([modal.ts](src/modal.ts)): Esc cierra solo el de encima y el foco no se sale.
- Un comando de Rust que tarda lleva `#[tauri::command(async)]`; si no, congela la ventana mientras trabaja.
- La carpeta de datos y la base de datos siguen llamándose `serieshub`. La carpeta sale de `appDirectoriesOverride`, en
  `tauri.conf.json`, y no del identificador. Si se cambia, quien ya usa la app se la encuentra vacía.

## Datos, copias y errores

- Cambiar la base de datos es añadir una migración en `src-tauri/migrations` y a la lista de [db.rs](src-tauri/src/db.rs);
  las publicadas no se tocan. Antes de subir de versión se guarda la de antes al lado, como `serieshub-v<N>.db`.
- Para volver a una versión anterior del programa (la 5.8.0 usa la base de datos 12): con la app cerrada, sacar de la
  carpeta `serieshub.db`, `serieshub.db-wal` y `serieshub.db-shm`, y luego renombrar `serieshub-v12.db` a `serieshub.db`.
  Si se queda el `-wal` de la otra, puede estropear la base de datos.
- Copias diarias y vuelta atrás: [backup.rs](src-tauri/src/backup.rs).
- El ejecutable final no tiene consola: lo que sale por `eprintln!` y los cierres inesperados van a `media-hub.log`, en la
  carpeta de datos. Los errores de TMDb se escriben sin la dirección, que lleva la clave.
- La página solo puede cargar lo que permite la CSP de `tauri.conf.json`. Si una imagen o un vídeo de un sitio nuevo no
  sale, hay que añadirlo ahí.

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
