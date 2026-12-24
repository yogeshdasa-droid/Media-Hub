import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export interface Item {
  id: number;
  kind: "movie" | "series";
  tmdbId: number | null;
  imdbId: string | null;
  title: string;
  originalTitle: string | null;
  year: number | null;
  releaseDate: string | null;
  runtime: number | null;
  certification: string | null;
  genres: string[];
  countries: string[];
  languages: string[];
  imdbRating: number | null;
  imdbVotes: number | null;
  tmdbRating: number | null;
  poster: string | null;
  backdrop: string | null;
  /** Fotograma del vídeo, para las que no tienen póster o fondo de TMDb. */
  frame: string | null;
  matched: number;
  watchlist: boolean;
  addedAt: string;
  fileCount: number;
  totalSize: number;
  hasSubs: boolean;
  directors: string[];
  cast: string[];
  watchCount: number;
  lastWatched: string | null;
  position: number | null;
  duration: number | null;
  /** Cuándo se guardó la posición (para ordenar "Seguir viendo"). */
  playbackAt: string | null;
  /** Tu nota (0,5–5): la del visionado más reciente que tenga. */
  myRating: number | null;
  /** Series: episodios en disco (sin especiales) y cuántos de ellos están vistos. */
  episodeCount: number;
  watchedEpisodes: number;
  seasonCount: number | null;
  status: string | null;
  /** Series: el episodio que toca ver (a medias o el siguiente sin ver). */
  nextEpisode: { fileId: number; season: number; episode: number; title: string | null } | null;
  /** Series: episodios ya emitidos (sin especiales) que no tienes en disco. */
  missingEpisodes: number;
  /** Series: el próximo que se emite, si se sabe. */
  nextAir: { season: number; episode: number; airDate: string; title: string | null } | null;
}

export interface Provider {
  name: string;
  logo: string | null;
  priority: number;
}

export interface WatchProviders {
  link: string | null;
  flatrate: Provider[];
  free: Provider[];
  rent: Provider[];
  buy: Provider[];
}

export interface Recommendation {
  id: number;
  title: string;
  originalTitle: string;
  year: number | null;
  posterPath: string | null;
  overview: string;
  kind: "movie" | "series";
  itemId: number | null;
  watchlist: boolean;
}

export interface WatchStats {
  seriesMinutes: number;
  movieMinutes: number;
  episodes: number;
  movies: number;
  seriesStarted: number;
  seriesCompleted: number;
  streakCurrent: number;
  streakBest: number;
  months: { month: string; minutes: number; episodes: number; movies: number }[];
  topSeries: { itemId: number; title: string; episodes: number; minutes: number }[];
}

export interface CalendarEntry {
  itemId: number;
  show: string;
  season: number;
  episode: number;
  title: string | null;
  airDate: string;
  onDisk: boolean;
  watched: boolean;
}

/** Un episodio de un podcast (un vídeo de su lista de YouTube). */
export interface PodcastEpisode {
  videoId: string;
  position: number;
  title: string;
  description: string | null;
  published: string | null;
  /** Segundos. */
  duration: number | null;
  /** Segundos vistos (para continuar). */
  progress: number;
  watchedAt: string | null;
  isNew: boolean;
}

/** Podcast que acompaña a una serie o película: una lista de YouTube. */
export interface Podcast {
  id: number;
  listId: string;
  title: string;
  author: string | null;
  description: string | null;
  cover: string | null;
  /** La serie o película a la que acompaña. */
  itemId: number | null;
  /** El canal del que viene (si se abrió desde un canal). */
  channelId: number | null;
  refreshedAt: string | null;
  episodes: PodcastEpisode[];
}

/** Una lista de un canal de YouTube. */
export interface ChannelList {
  listId: string;
  title: string;
  thumb: string | null;
  videos: number | null;
  /** El podcast, si ya se ha abierto. */
  podcastId: number | null;
}

/** Canal de YouTube: todas sus listas, para elegir cuál ver. */
export interface Channel {
  id: number;
  path: string;
  title: string;
  avatar: string | null;
  description: string | null;
  lists: ChannelList[];
}

export interface SubResult {
  fileId: number;
  name: string;
  language: string;
  downloads: number;
  hashMatch: boolean;
  hearingImpaired: boolean;
}

/** Un episodio de una serie: lo de TMDb, su archivo (si lo tienes) y si está visto. */
export interface Episode {
  season: number;
  episode: number;
  title: string | null;
  overview: string | null;
  airDate: string | null;
  runtime: number | null;
  stillUrl: string | null;
  rating: number | null;
  fileId: number | null;
  path: string | null;
  size: number | null;
  watchedAt: string | null;
  /** Vídeo de YouTube vinculado (para verlo si no está en disco). */
  youtube: string | null;
}

/** "S01E03". */
export const episodeCode = (season: number, episode: number) =>
  `S${String(season).padStart(2, "0")}E${String(episode).padStart(2, "0")}`;

/** Un visionado del historial. */
export interface HistoryEntry {
  id: number;
  itemId: number;
  /** `AAAA-MM-DD` o fecha y hora en UTC. */
  watchedAt: string;
  rating: number | null;
  rewatch: boolean;
  source: "manual" | "player" | "letterboxd" | "kmovies4" | "klog";
}

/** Lo que se está reproduciendo ahora. */
export interface NowPlaying {
  itemId: number;
  title: string;
  player: string;
  /** Se sabe por dónde va (VLC); con otros reproductores solo se sabe que está abierto. */
  tracked: boolean;
  position: number | null;
  duration: number | null;
  paused: boolean;
  /** Ya se ha marcado como vista en esta sesión. */
  watched: boolean;
  /** Ventana del reproductor integrado; `null` con reproductores externos. */
  window: string | null;
}

export interface Person {
  id: number;
  tmdbId: number | null;
  name: string;
  role: "director" | "cast";
  character: string | null;
  profileUrl: string | null;
}

/** Una persona con sus películas en K-Movies (de disco, Pendientes y Vistas). */
export interface PersonPage {
  id: number;
  tmdbId: number | null;
  name: string;
  profileUrl: string | null;
  credits: { itemId: number; role: "director" | "cast"; character: string | null }[];
}

/** Una película de la filmografía de una persona en TMDb (la tengas o no). */
export interface PersonCredit {
  tmdbId: number;
  title: string;
  year: number | null;
  posterPath: string | null;
  role: "director" | "cast";
  character: string | null;
  popularity: number;
}

export interface ItemDetail {
  overview: string | null;
  tagline: string | null;
  originalLanguage: string | null;
  tmdbVotes: number | null;
  trailerKey: string | null;
  /** `subs`: subtítulos externos junto al vídeo (rutas). */
  files: {
    id: number;
    path: string;
    size: number;
    hasSubs: boolean;
    addedAt: string;
    subs: string[];
    season: number | null;
    episode: number | null;
  }[];
  people: Person[];
  /** Solo en series. */
  episodes: Episode[];
}

export interface Library {
  id: number;
  path: string;
  kind: string;
  lastScan: string | null;
  fileCount: number;
}

export interface Player {
  kind: string;
  name: string;
  path: string;
}

export interface ScanProgress {
  phase: "scanning" | "matching" | "refreshing" | "frames" | "ratings" | "letterboxd" | "updating" | "done" | "error";
  current: number;
  total: number;
  message: string | null;
}

export interface Candidate {
  id: number;
  title: string;
  originalTitle: string;
  year: number | null;
  popularity: number;
  posterPath: string | null;
  overview: string;
}

export interface TransferInfo {
  id: number;
  kind: "import" | "copy" | "move";
  name: string;
  source: string;
  dest: string;
  total: number;
  done: number;
  state: "queued" | "running" | "done" | "error" | "cancelled";
  error: string | null;
}

export interface Notice {
  kind:
    | "pendingAvailable"
    | "alreadyWatched"
    | "transferDone"
    | "transferError"
    | "markedWatched"
    | "askFinished"
    | "playError"
    | "actionError"
    | "newEpisode"
    | "subtitleReminder";
  title: string;
  itemId: number | null;
  detail: string | null;
}

/** Una pista del archivo tal como la describe mpv (`track-list`). */
export interface Track {
  id: number;
  type: "video" | "audio" | "sub";
  lang?: string;
  title?: string;
  codec?: string;
  selected?: boolean;
  default?: boolean;
  forced?: boolean;
  external?: boolean;
  "demux-channel-count"?: number;
  "external-filename"?: string;
}

/** Un tramo del vídeo que se puede saltar, en segundos. */
export interface Segment {
  kind: "recap" | "intro" | "credits";
  start: number;
  end: number;
}

/** Estado del reproductor integrado (evento `player-state`). */
export interface PlayerState {
  itemId: number;
  title: string;
  position: number | null;
  duration: number | null;
  paused: boolean;
  buffering: boolean;
  volume: number;
  mute: boolean;
  tracks: Track[] | null;
  audioDelay: number;
  subDelay: number;
  subScale: number;
  /** Distancia de los subtítulos al borde inferior, en píxeles de un vídeo de 720 de alto. */
  subMargin: number;
  subBackground: boolean;
  fullscreen: boolean;
  /** Siempre encima de las demás ventanas. */
  ontop: boolean;
  /** Alto de la ventana y bandas negras de arriba y abajo, en píxeles reales. */
  frame: { h: number; mt: number; mb: number };
  /** Proporción forzada (`16:9`) y recorte (`2.39:1`) de esta sesión; vacío = por defecto. */
  aspect: string;
  crop: string;
  /** Lo que se puede saltar (llega un poco después de abrir el vídeo). */
  segments: Segment[];
  /** Hay un episodio detrás de este. */
  hasNext: boolean;
  /** Ajuste "Saltar cabeceras". */
  skip: "button" | "auto" | "off";
}

/** Qué hacer si el archivo ya existe en el destino. */
export type Conflict = "ask" | "rename" | "replace";

/** Resultado de exportar a Letterboxd. */
export interface LetterboxdExport {
  count: number;
  /** Más de uno si no cabe en 1 MB (el límite de su importador). */
  files: string[];
}

/** Resultado de importar la exportación de Letterboxd. */
export interface LetterboxdImport {
  films: number;
  /** Fichas nuevas (películas que no estaban). */
  added: number;
  viewings: number;
  ratings: number;
  pending: number;
  /** "Título (año)" de las que no se encontraron. */
  unmatched: string[];
}

/** Versión nueva en GitHub. */
export interface Update {
  version: string;
  notes: string;
}

/** Una copia de seguridad de la base de datos. */
export interface Backup {
  path: string;
  /** `AAAA-MM-DD`, o `AAAA-MM-DD HH:MM` en las de antes de restaurar. */
  date: string;
  size: number;
  /** Se hizo sola antes de volver a otra copia. */
  beforeRestore: boolean;
}

export interface BackupInfo {
  dir: string;
  last: string | null;
  copies: Backup[];
}

export interface AppInfo {
  version: string;
  dataDir: string;
  scanning: boolean;
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Record<string, string>>("get_settings"),
  klogTest: (url: string, key: string) => invoke<void>("klog_test", { url, key }),
  klogSync: () => invoke<{ received: number; sent: number }>("klog_sync"),
  setSetting: (key: string, value: string) => invoke<void>("set_setting", { key, value }),
  listLibraries: () => invoke<Library[]>("list_libraries"),
  addLibrary: (path: string, kind: "movies" | "series" = "movies") => invoke<void>("add_library", { path, kind }),
  removeLibrary: (id: number) => invoke<void>("remove_library", { id }),
  startScan: () => invoke<boolean>("start_scan"),
  refreshAll: () => invoke<boolean>("refresh_all"),
  listItems: () => invoke<Item[]>("list_items"),
  getItem: (id: number) => invoke<ItemDetail>("get_item", { id }),
  setWatchlist: (id: number, value: boolean) => invoke<void>("set_watchlist", { id, value }),
  setWatched: (id: number, value: boolean) => invoke<void>("set_watched", { id, value }),
  setEpisodeWatched: (id: number, season: number, episode: number, value: boolean) =>
    invoke<void>("set_episode_watched", { id, season, episode, value }),
  setSeasonWatched: (id: number, season: number, value: boolean) => invoke<void>("set_season_watched", { id, season, value }),
  recommendations: (id: number) => invoke<Recommendation[]>("recommendations", { id }),
  watchStats: () => invoke<WatchStats>("watch_stats"),
  calendar: () => invoke<CalendarEntry[]>("calendar"),
  backupInfo: () => invoke<BackupInfo>("backup_info"),
  backupNow: () => invoke<string>("backup_now"),
  /** Vuelve a una copia. Después hay que recargar la interfaz. */
  restoreBackup: (path: string) => invoke<void>("restore_backup", { path }),
  watchProviders: (id: number, region: string) => invoke<WatchProviders | null>("watch_providers", { id, region }),
  linkPlaylist: (id: number, season: number, url: string) => invoke<number>("link_playlist", { id, season, url }),
  unlinkPlaylist: (id: number, season: number) => invoke<void>("unlink_playlist", { id, season }),
  listPodcasts: () => invoke<Podcast[]>("list_podcasts"),
  listChannels: () => invoke<Channel[]>("list_channels"),
  addChannel: (url: string) => invoke<number>("add_channel", { url }),
  refreshChannel: (id: number) => invoke<void>("refresh_channel", { id }),
  removeChannel: (id: number) => invoke<void>("remove_channel", { id }),
  openChannelList: (channelId: number, listId: string) => invoke<number>("open_channel_list", { channelId, listId }),
  addPodcast: (url: string) => invoke<number>("add_podcast", { url }),
  refreshPodcasts: (force: boolean) => invoke<number>("refresh_podcasts", { force }),
  removePodcast: (id: number) => invoke<void>("remove_podcast", { id }),
  setPodcastItem: (id: number, itemId: number | null) => invoke<void>("set_podcast_item", { id, itemId }),
  podcastProgress: (id: number, video: string, seconds: number, duration: number | null) =>
    invoke<void>("podcast_progress", { id, video, seconds, duration }),
  podcastWatched: (id: number, video: string | null, value: boolean) => invoke<void>("podcast_watched", { id, video, value }),
  searchSubtitles: (fileId: number, languages: string) => invoke<SubResult[]>("search_subtitles", { fileId, languages }),
  downloadSubtitle: (fileId: number, subFileId: number, language: string) =>
    invoke<string>("download_subtitle", { fileId, subFileId, language }),
  validateTmdbKey: (key: string) => invoke<boolean>("validate_tmdb_key", { key }),
  detectPlayers: () => invoke<Player[]>("detect_players"),
  playItem: (id: number, opts: { fileId?: number; fromStart?: boolean } = {}) =>
    invoke<void>("play_item", { id, fileId: opts.fileId, fromStart: opts.fromStart }),
  nowPlaying: () => invoke<NowPlaying[]>("now_playing"),
  internalPlayerAvailable: () => invoke<boolean>("internal_player_available"),
  player: {
    state: () => invoke<PlayerState>("player_state"),
    command: (...args: (string | number)[]) => invoke<void>("player_command", { args: args.map(String) }),
    set: (name: string, value: string | number | boolean) =>
      invoke<void>("player_set", { name, value: typeof value === "boolean" ? (value ? "yes" : "no") : String(value) }),
    get: (name: string) => invoke<number>("player_get", { name }),
    subBackground: (on: boolean) => invoke<void>("player_sub_background", { on }),
    /** Sube (+) o baja (−) los subtítulos esos puntos de %, para esta película. */
    subMargin: (percent: number) => invoke<void>("player_sub_margin", { percent }),
    fullscreen: (on: boolean) => invoke<void>("player_fullscreen", { on }),
    ontop: (on: boolean) => invoke<void>("player_ontop", { on }),
    /** Proporción forzada (`16:9`; vacío = la del vídeo). */
    aspect: (ratio: string) => invoke<void>("player_aspect", { ratio }),
    /** Recorta la imagen a esa proporción (`2.39:1`; vacío = sin recorte). */
    crop: (ratio: string) => invoke<void>("player_crop", { ratio }),
    close: () => invoke<void>("player_close"),
    /** Da este episodio por visto y abre el siguiente. */
    next: () => invoke<void>("player_next"),
  },
  /** Busca ya la cabecera de ese episodio (en segundo plano), porque seguramente se vea ahora. */
  prepareSegments: (fileId: number) => invoke<void>("prepare_segments", { fileId }),
  /** Trae al frente el reproductor integrado de esa película (`false` si no se está viendo en él). */
  focusPlayer: (itemId: number) => invoke<boolean>("player_focus", { itemId }),
  /** La interfaz ya ha pintado: se enseña la ventana (o se queda en el icono al iniciar minimizado). */
  mainReady: () => invoke<void>("main_ready"),
  /** Textos del menú del icono de notificación; también lo enseña o lo quita según los ajustes. */
  trayUpdate: (show: string, quit: string) => invoke<void>("tray_update", { show, quit }),
  autostartEnabled: () => invoke<boolean>("autostart_enabled"),
  setAutostart: (on: boolean) => invoke<void>("set_autostart", { on }),
  /** Manda a la papelera todos los archivos de la película con sus subtítulos externos. */
  deleteItemFiles: (id: number) => invoke<void>("delete_item_files", { id }),
  getPerson: (id: number) => invoke<PersonPage>("get_person", { id }),
  listHistory: (itemId?: number) => invoke<HistoryEntry[]>("list_history", { itemId }),
  addHistory: (id: number, date?: string) => invoke<void>("add_history", { id, date }),
  setHistoryDate: (id: number, date: string) => invoke<void>("set_history_date", { id, date }),
  deleteHistory: (id: number) => invoke<void>("delete_history", { id }),
  /** Nota de un visionado (0,5–5); `null` la quita. */
  setHistoryRating: (id: number, rating: number | null) => invoke<void>("set_history_rating", { id, rating }),
  letterboxdExport: (path: string, onlyNew: boolean) => invoke<LetterboxdExport>("letterboxd_export", { path, onlyNew }),
  letterboxdImport: (path: string, watchlist: boolean) => invoke<LetterboxdImport>("letterboxd_import", { path, watchlist }),
  clearProgress: (id: number) => invoke<void>("clear_progress", { id }),
  searchTmdb: (query: string, year: number | null, kind: "movie" | "series" = "movie") =>
    invoke<Candidate[]>("search_tmdb", { query, year, kind }),
  identifyItem: (id: number, tmdbId: number) => invoke<number>("identify_item", { id, tmdbId }),
  addItem: (tmdbId: number, list: "pending" | "watched", kind: "movie" | "series" = "movie") =>
    invoke<number>("add_item", { tmdbId, list, kind }),
  refreshItem: (id: number) => invoke<void>("refresh_item", { id }),
  identifyFile: (fileId: number, tmdbId: number) => invoke<number>("identify_file", { fileId, tmdbId }),
  importFiles: (paths: string[], libraryId: number, conflict?: Conflict) =>
    invoke<void>("import_files", { paths, libraryId, conflict }),
  transferFile: (fileId: number, destDir: string, mode: "copy" | "move", conflict?: Conflict) =>
    invoke<void>("transfer_file", { fileId, destDir, mode, conflict }),
  listTransfers: () => invoke<TransferInfo[]>("list_transfers"),
  cancelTransfer: (id: number) => invoke<void>("cancel_transfer", { id }),
  dismissTransfers: (id: number | null) => invoke<void>("dismiss_transfers", { id }),
  deleteFile: (fileId: number) => invoke<void>("delete_file", { fileId }),
  /** Abre en el Explorador la carpeta de datos o la de idiomas (la crea si no existe). */
  openFolder: (which: "data" | "locales") => invoke<void>("open_folder", { which }),
  /** Todas las películas de una persona en TMDb (no solo las tuyas). */
  personCredits: (tmdbId: number) => invoke<PersonCredit[]>("person_credits", { tmdbId }),
  checkUpdate: () => invoke<Update | null>("check_update"),
  /** Descarga e instala la actualización y reinicia la app. */
  installUpdate: () => invoke<void>("install_update"),
  /** Sale aunque haya copias de archivos en marcha (las cancela). */
  quitApp: () => invoke<void>("quit_app"),
  userLocales: () => invoke<Record<string, Record<string, unknown>>>("user_locales"),
};

export const onScanProgress = (cb: (p: ScanProgress) => void): Promise<UnlistenFn> =>
  listen<ScanProgress>("scan-progress", (e) => cb(e.payload));

export const onTransfers = (cb: (t: TransferInfo[]) => void): Promise<UnlistenFn> =>
  listen<TransferInfo[]>("transfers", (e) => cb(e.payload));

export const onNotice = (cb: (n: Notice) => void): Promise<UnlistenFn> => listen<Notice>("notice", (e) => cb(e.payload));

export const onPlayback = (cb: (p: NowPlaying[]) => void): Promise<UnlistenFn> =>
  listen<NowPlaying[]>("playback", (e) => cb(e.payload));

/** Solo el estado de esta ventana del reproductor (puede haber varias películas a la vez). */
export const onPlayerState = (cb: (p: PlayerState) => void): Promise<UnlistenFn> =>
  getCurrentWebviewWindow().listen<PlayerState>("player-state", (e) => cb(e.payload));

export const onKlogSynced = (cb: () => void): Promise<UnlistenFn> => listen("klog-synced", () => cb());
/** Se ha pedido salir con copias en marcha. */
export const onConfirmQuit = (cb: () => void): Promise<UnlistenFn> => listen("confirm-quit", () => cb());
export const onLibraryChanged = (cb: () => void): Promise<UnlistenFn> => listen("library-changed", () => cb());

/** Ruta local de la caché → URL que puede cargar el WebView. */
export const fileUrl = (path: string | null) => (path ? convertFileSrc(path) : null);

export const tmdbImage = (path: string | null, size = "w185") =>
  path ? `https://image.tmdb.org/t/p/${size}${path}` : null;

/** Imagen de TMDb servida desde la caché local (protocolo `kimg`; la descarga la primera vez). */
export const cachedTmdbImage = (path: string | null, size = "w185") => (path ? `http://kimg.localhost/${size}${path}` : null);

/** Las fechas y horas de SQLite (`AAAA-MM-DD HH:MM:SS`) están en UTC; las fechas sin hora son días locales. */
export const parseDbDate = (s: string | null) =>
  s ? new Date(s.length > 10 ? s.replace(" ", "T") + "Z" : `${s}T00:00`) : null;
