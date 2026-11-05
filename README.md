<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" alt="K-Movies">
</p>

<h1 align="center">K-Movies 5.0</h1>

<p align="center">
  <b>Movie catalog for Windows with TMDb posters and metadata, IMDb ratings,<br>
  a built-in player (mpv), continue watching, watch history and Letterboxd sync.</b>
</p>

<p align="center">
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows&logoColor=white">
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-backend-CE422B?logo=rust&logoColor=white">
  <img alt="React" src="https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black">
  <img alt="Languages" src="https://img.shields.io/badge/languages-en%20%7C%20es-F5C542">
</p>

<p align="center">
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

<p align="center">
  <img src="docs/screenshot.jpg" alt="K-Movies library with the filter panel and the Continue watching row" width="900">
</p>

## Features

**Library**
- One or more folders (local or network). New, deleted or renamed movies show up on their own.
- Automatic identification with TMDb (from the file name, a Jellyfin/Kodi `.nfo` or an IMDb id), with manual correction when it gets one wrong.
- Poster grid with adjustable size, smooth with thousands of movies. Movies TMDb doesn't know get a frame from the movie itself as their poster. The circle in the middle of a poster plays it; the rest opens its details.
- Three lists: **Movies** (on disk), **Pending** (the ones you want to get) and **Watched** (your history, even if you delete the file).
- Search by title, director or cast, and combinable filters: genre, year, IMDb rating and your rating, runtime, country, language, certification, watched or not, and subtitles. Filters and views are remembered between sessions.
- Sort by title, date added or release date, IMDb or TMDb rating, your rating, runtime, last watched or size.
- Details page with backdrop, overview, cast with photos, in-app trailer and a page for every actor or director with their whole filmography (the ones you have, watched, pending and the rest). Titles, overviews and posters in the interface language (or the one you choose); they update on their own when you change it.
- Right-click menu on posters, Continue watching and history: play, details, mark as watched, Pending, open folder, fix match and delete.
- Import, copy and move files with progress (subtitles go along with the video) and send a movie with its subtitles to the Recycle Bin. Dragging videos onto the window imports them.

**Playback**
- **Built-in player** (mpv): every format, audio and subtitle tracks, delays, aspect ratio and crop, volume with the mouse wheel and fullscreen (also on open, if you want). Several movies at once, each in its own window. It can stay on top and be made small, with minimal controls.
- Subtitles your way: size, position, font, color, outline or background box, with a preview in Settings. Whatever you change during a movie is remembered for that movie only.
- Preferred audio and subtitle languages (for example: Spanish and, if there isn't any, original version with subtitles).
- Resumes where you left off, **Continue watching** row, and marks the movie as watched after 90 % (configurable).
- Also works with VLC or another player.

**Window**
- Notification area icon: close or minimize to it, and minimize or hide while you watch a movie (and come back when it ends, if you want).
- Start with Windows, minimized if you want. Remembers window size and position.

**Letterboxd**
- Exports your history (with dates, ratings and rewatches) in the format of its importer: only what's new, or everything.
- Imports your Letterboxd export: watched, diary, ratings and, optionally, your watchlist into Pending.
- Your own star ratings for each viewing.

**Also:** English and Spanish (more languages can be added without recompiling), light or dark theme and a random movie button (it plays it right away).

## Keyboard shortcuts

| Where | Key | What it does |
|---|---|---|
| Library | Arrows · Page Up / Page Down · Home / End | Move through the posters |
| | Enter · P | Open details · Play |
| | Ctrl+F or / | Search |
| Details | P · Esc | Play · Close |
| Player | Space or K | Pause |
| | ← → (with Shift: 1 min) | Back / forward 10 s |
| | ↑ ↓ or mouse wheel · M | Volume · Mute |
| | F or Enter · T · Esc | Fullscreen · Always on top · Exit |
| | B · V | Next audio track · Next subtitle |
| | Z · X | Delay / advance subtitles |
| | Ctrl − · Ctrl + | Delay / advance audio |
| | A · C | Aspect ratio · Crop (as in VLC) |

## Usage

1. Download `K-Movies.exe` from [Releases](https://github.com/Kobayashi82/K-Movies/releases) (or build it: see [Building](#building)). It's a single file, no installer: copy it wherever you want and run it. Requires Windows 10 or 11 with WebView2 (already included in Windows 11).
2. In **Settings**, add your movie folder and your free TMDb API key ([themoviedb.org/settings/api](https://www.themoviedb.org/settings/api)).

Your data (library, settings, image cache and the player) is stored in `%LOCALAPPDATA%\kmovies`.

## Building

Requirements: [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) and the Visual Studio *Build Tools* with C++ (see the [Tauri prerequisites](https://tauri.app/start/prerequisites/)).

```sh
npm install
npm run libmpv         # downloads libmpv-2.dll for the built-in player (once)
npm run tauri dev      # development, with hot reload
npm run tauri build    # bin/K-Movies.exe (copied from src-tauri/target/release), everything bundled
cd src-tauri && cargo test
```

`libmpv-2.dll` is bundled compressed inside the executable (see [src-tauri/lib/README.md](src-tauri/lib/README.md)).

Built with [Tauri 2](https://tauri.app), React, TypeScript and Rust; SQLite for the data and [mpv](https://mpv.io) for the player. Successor to K-Movies 4.0 (VB.NET).

## Translations

The strings live in [src/i18n/locales/](src/i18n/locales/). To add a language, copy `en.json` to a file named after the language code (for example `fr.json`), change `_name` and translate the values. You can also drop the file into `%LOCALAPPDATA%\kmovies\locales\` without recompiling.

## Credits

This product uses the TMDB API but is not endorsed or certified by TMDB. IMDb ratings come from the [IMDb public datasets](https://developer.imdb.com/non-commercial-datasets/) (personal and non-commercial use). The built-in player uses [libmpv](https://mpv.io) (build by [shinchiro](https://github.com/shinchiro/mpv-winbuild-cmake)).
