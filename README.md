# 📺 Media Hub

> **Media Hub** (antes *Series Hub*; desde la 5.5 también tiene podcasts) es una versión de [K-Movies](https://github.com/Kobayashi82/K-Movies) (de Kobayashi82) con soporte para **series**. Todo el mérito de la base es de su autor. Es una app aparte (`MediaHub.exe`, datos en
> `%LOCALAPPDATA%\serieshub`), así que no toca la biblioteca de K-Movies; la primera vez copia de K-Movies la clave de
> TMDb y las preferencias del reproductor. Sin sincronización con K-Log.
>
> - Al añadir una carpeta se elige si es de **películas** o de **series**. En una de series, cada subcarpeta es una serie
>   (`Plebs S01-S05`, `The IT Crowd (2006)`…) y los episodios se reconocen por el nombre: `S01E02`, `s01e02`, `02E01`,
>   `1x02`, `S01E01E02`, o `Season 2/03 - Título`. `Specials` / `S00` son los especiales; `Featurettes` y `Extras`
>   salen como extras de la serie.
> - Pestaña **Series**: póster con lo visto (`5/20`), y el círculo del centro pone el episodio que toca.
> - Ficha de la serie: temporadas, episodios de TMDb (título, sinopsis, imagen, fecha), cuáles tienes en disco, marcar
>   episodios o temporadas como vistos, y "Ver S01E03" / "Continuar S01E03".
> - El reproductor integrado marca el episodio como visto al pasar del umbral y, al acabar, empieza el siguiente
>   (se puede quitar en Ajustes → Reproductor).
> - **Saltar cabecera, resumen y créditos** en el reproductor integrado (tecla S). Usa los capítulos del archivo y, si no
>   los trae, encuentra la sintonía comparando el sonido con otros episodios de la temporada (la primera vez tarda unos
>   segundos; después queda guardado). En los créditos finales, el botón pasa al siguiente episodio y da este por visto.
>   En Ajustes → Reproductor se puede hacer que las cabeceras se salten solas, o quitarlo.
> - Una sola app para todo: la primera vez importa también la biblioteca de K-Movies (películas, historial, progreso).
> - Una carpeta de series puede estar dentro de una de películas (o al revés): cada vídeo es de la más concreta.
> - **Actualizaciones** dentro de la app: comprueba las Releases de GitHub al abrir, verifica el SHA-256 y se reinicia
>   con la versión nueva.
> - **Subtítulos** de [OpenSubtitles](https://www.opensubtitles.com) (con tu propia clave gratuita): búsqueda por hash del
>   archivo (coincidencia exacta) y por serie/temporada/episodio, descarga junto al vídeo (`Nombre.en.srt`, el
>   reproductor lo carga solo). Avisa a los 50 días sin descargar, porque OpenSubtitles borra las claves a los 60.
> - **Dónde verlo**: plataformas por país (suscripción, gratis, alquiler, compra), datos de JustWatch vía TMDb.
> - **Episodios que faltan** por temporada (con filtro), fecha del próximo episodio, actualización cada 3 días de las
>   series en emisión y aviso de episodios nuevos.
> - **Listas de YouTube**: se vincula una lista oficial a una temporada (p. ej. los especiales) y cada vídeo se empareja
>   con su episodio; se ven en el reproductor de YouTube de la app. No descarga nada.
> - **Inicio**: por dónde vas a lo grande y a un clic de seguir, y debajo seguir viendo (películas y series juntas),
>   añadido hace poco, próximos estrenos, series por empezar, películas sin ver, podcasts a medias y Pendientes. Su
>   buscador mira en toda la biblioteca.
> - **Barra lateral** con todas las páginas (se puede recoger; en ventanas estrechas se recoge sola). Ctrl+1, Ctrl+2…
>   abren cada página por orden.
> - **Calendario de estrenos** de tus series y **estadísticas** (horas, episodios, películas, series terminadas,
>   rachas, horas por mes, series más vistas).
> - **Recomendaciones** de TMDb en cada ficha y en Inicio ("Porque viste…", a partir de lo último que has visto), con un
>   clic para añadirlas a Pendientes.
> - **Copia de seguridad** diaria de la base de datos (por defecto en `G:\Series Hub Backup`, se guardan 14). Si esa
>   unidad no está conectada, se guarda en la carpeta de datos. En Ajustes → Copia de seguridad se puede **volver a
>   cualquiera de ellas**; antes se guarda cómo está todo, por si hay que deshacerlo.
> - **Podcasts** de tus series y películas: se pega el enlace de una lista de YouTube (p. ej. el podcast oficial de
>   *Alien: Earth*) y se enlaza sola con la serie de la biblioteca. Portada, episodios con duración, fecha y
>   descripción, "Continuar · Ep. 3", visto/no visto, aviso de episodios nuevos y aviso de **spoiler** si aún no has
>   visto el episodio de la serie del que hablan. En la ficha, botón **Podcast oficial**; en el podcast, **Ver serie**.
>   Se ven en el reproductor de YouTube de la app, que recuerda por dónde vas, pasa al siguiente al acabar y se puede
>   hacer pequeño para seguir escuchando mientras navegas. No descarga nada.
> - **Canales de YouTube**: se pega el enlace de un canal y salen todas sus listas en cuadrícula (con buscador); la que
>   se abre pasa a verse como un podcast más. Busca listas nuevas una vez al día.

---

*Lo que sigue es el README original de K-Movies.*

<div align="center">

# 🎬 K-Movies

**Tu catálogo de películas en Windows, con su propio reproductor.**

Pósters y datos de TMDb, notas de IMDb, reproductor integrado (mpv), seguir viendo,<br>
historial, Letterboxd y sincronización con K-Log.

**Español** · [English](README.en.md)

![Biblioteca de K-Movies con el panel de filtros y la fila Seguir viendo](docs/screenshot-es.jpg)

</div>

## Qué hace

**Biblioteca**
- Una o varias carpetas (locales o de red). Las películas nuevas, borradas o renombradas aparecen solas.
- Identificación automática con TMDb (por el nombre del archivo, el `.nfo` de Jellyfin/Kodi o un id de IMDb), con corrección manual si se equivoca.
- Rejilla de pósters con tamaño ajustable, fluida con miles de películas. Las que TMDb no tiene llevan de póster un fotograma de la propia película. El círculo del centro del póster reproduce; el resto abre la ficha.
- Tres listas: **Películas** (en disco), **Pendientes** (las que quieres conseguir) y **Vistas** (tu historial, aunque borres el archivo).
- Búsqueda por título, director o reparto, y filtros combinables: género, año, nota de IMDb y tu nota, duración, país, idioma, clasificación, vista o no, y subtítulos. Los filtros y las vistas se recuerdan al volver a abrir.
- Orden por título, fecha de añadido o de estreno, nota de IMDb o TMDb, tu nota, duración, última vez vista o tamaño.
- Ficha con fondo, sinopsis, reparto con fotos, tráiler dentro de la app y página de cada actor o director con toda su filmografía (las que tienes, vistas, pendientes y el resto). Títulos, sinopsis y pósters en el idioma de la interfaz (o el que elijas); al cambiarlo se actualizan solos.
- Menú propio con el botón derecho en pósters, Seguir viendo e historial: reproducir, ver la ficha, marcar como vista, Pendientes, carpeta, corregir y borrar.
- Importar, copiar y mover archivos con progreso (los subtítulos van con el vídeo) y borrar a la papelera la película con sus subtítulos. Arrastrar vídeos a la ventana los importa.

**Reproducción**
- **Reproductor integrado** (mpv): todos los formatos, pistas de audio y subtítulos, retardos, proporción y recorte, volumen con la rueda y pantalla completa (también al abrir, si quieres). Varias películas a la vez, cada una en su ventana. Se puede dejar siempre encima y hacer pequeño, con controles mínimos.
- Subtítulos a tu gusto: tamaño, altura, letra, color, contorno o caja de fondo, con vista previa en Ajustes. Lo que cambies durante una película se recuerda solo para esa película.
- Idiomas preferidos de audio y subtítulos (por ejemplo: castellano y, si no hay, versión original con subtítulos).
- Continúa donde lo dejaste, fila **Seguir viendo** y marca la película como vista al pasar del 90 % (configurable).
- También funciona con VLC u otro reproductor.

**Ventana**
- Icono en el área de notificación: cerrar o minimizar a él, y minimizarse o esconderse mientras ves una película (y volver al terminar, si quieres).
- Iniciar con Windows, minimizado si quieres. Recuerda el tamaño y la posición de las ventanas.

**Letterboxd**
- Exporta tu historial (con fechas, notas y revisionados) en el formato de su importador: solo lo nuevo o todo.
- Importa tu exportación de Letterboxd: vistas, diario, notas y, si quieres, la watchlist a Pendientes.
- Notas propias con estrellas en cada visionado.

**K-Log**
- Sincroniza el historial y Pendientes con [K-Log](https://gitea.kobayashi82.net/Kobayashi82/KobaNet/src/branch/main/docs/KLOG.md), tu web de películas y juegos, en los dos sentidos: lo que ves aquí llega allí al momento y lo de allí llega aquí en menos de 30 s.
- Se conecta en **Ajustes → K-Log** con la dirección de tu K-Log y su clave. La primera vez guarda una copia de tu biblioteca antes de enlazar nada.

**Además:** español e inglés (se pueden añadir idiomas sin recompilar), tema claro u oscuro y película al azar (la reproduce directamente).

## Atajos de teclado

| Dónde | Tecla | Qué hace |
|---|---|---|
| Biblioteca | Flechas · Re Pág / Av Pág · Inicio / Fin | Moverse por los pósters |
| | Intro · P | Abrir la ficha · Reproducir |
| | Ctrl+F o / | Buscar |
| | Ctrl+1 … Ctrl+8 | Ir a cada página de la barra lateral |
| Ficha | P · Esc | Reproducir · Cerrar |
| Reproductor | Espacio o K | Pausa |
| | S | Saltar la cabecera, el resumen o los créditos |
| | ← → (con Mayús: 1 min) | Retroceder / avanzar 10 s |
| | ↑ ↓ o rueda del ratón · M | Volumen · Silenciar |
| | F o Intro · T · Esc | Pantalla completa · Siempre encima · Salir |
| | B · V | Siguiente pista de audio · Siguiente subtítulo |
| | Z · X | Retrasar / adelantar los subtítulos |
| | Ctrl − · Ctrl + | Retrasar / adelantar el audio |
| | A · C | Proporción · Recorte (como en VLC) |

## Uso

1. Descarga `K-Movies.exe` de la [última versión](https://gitea.kobayashi82.net/Kobayashi82/K-Movies/releases/latest) (o compílalo: ver [Compilar](#compilar)). Es un solo archivo, sin instalador: cópialo donde quieras y ábrelo. Necesita Windows 10 u 11 con WebView2 (en Windows 11 ya viene).
2. En **Ajustes**, añade tu carpeta de películas y tu clave gratuita de TMDb ([themoviedb.org/settings/api](https://www.themoviedb.org/settings/api)).

Tus datos (biblioteca, ajustes, caché de imágenes y el reproductor) se guardan en `%LOCALAPPDATA%\kmovies`.

## Compilar

Requisitos: [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) y las *Build Tools* de Visual Studio con C++ (ver los [requisitos de Tauri](https://tauri.app/start/prerequisites/)).

```sh
npm install
npm run libmpv         # descarga libmpv-2.dll para el reproductor integrado (una vez)
npm run tauri dev      # desarrollo, con recarga en caliente
npm run check          # todas las comprobaciones: textos, estilo, tipos y pruebas
npm run tauri build    # bin/K-Movies.exe (copiado de src-tauri/target/release), con todo dentro
cd src-tauri && cargo test
```

`libmpv-2.dll` va comprimida dentro del ejecutable (ver [src-tauri/lib/README.md](src-tauri/lib/README.md)).

Hecho con [Tauri 2](https://tauri.app), React, TypeScript y Rust; SQLite para los datos y [mpv](https://mpv.io) para el reproductor. Sucesor de K-Movies 4.0 (VB.NET).

## Traducciones

Los textos están en [src/i18n/locales/](src/i18n/locales/). Para añadir un idioma, copia `en.json` con el código del idioma (por ejemplo `fr.json`), cambia `_name` y traduce los valores. También se puede dejar el archivo en `%LOCALAPPDATA%\kmovies\locales\` sin recompilar.

## Créditos

Este producto usa la API de TMDB, pero TMDB no lo respalda ni lo certifica. Las notas de IMDb proceden de los [datasets públicos de IMDb](https://developer.imdb.com/non-commercial-datasets/) (uso personal y no comercial). El reproductor integrado usa [libmpv](https://mpv.io) (compilación de [shinchiro](https://github.com/shinchiro/mpv-winbuild-cmake)).
