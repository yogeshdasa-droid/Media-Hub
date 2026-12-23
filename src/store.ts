import { create } from "zustand";
import {
  api,
  type AppInfo,
  type Item,
  type Library,
  type Notice,
  type NowPlaying,
  type ScanProgress,
  type TransferInfo,
} from "./api";
import { emptyFilters, isView, PAGES, parseFilters, type Filters, type Page, type SortKey, type View, SORT_KEYS, VIEWS } from "./filters";

export type ThemeSetting = "system" | "dark" | "light";

/** Cómo se ve la pestaña Vistas: rejilla de pósters o historial por fechas. */
export type WatchedMode = "grid" | "history";

/** Diálogos que se abren encima de todo. */
export type Dialog =
  | { kind: "subtitles"; fileId: number; title: string }
  | {
      kind: "search";
      mode: "identify" | "pending" | "watched";
      /** Película o serie (al identificar, la del item). */
      mediaKind?: "movie" | "series";
      itemId?: number;
      /** Identificar solo este archivo (no toda la ficha). */
      fileId?: number;
      query: string;
      year?: number | null;
    }
  | { kind: "import"; paths: string[] }
  | { kind: "person"; personId: number };

export type ToastNotice = Notice & { id: number };

/** Pregunta con el estilo de la app (sustituye a los diálogos nativos de Windows). */
export interface Choice {
  title: string;
  message: string;
  options: { value: string; label: string; kind?: "primary" | "danger" }[];
  resolve: (value: string | null) => void;
}

/** Una opción del menú del botón derecho (`null`: separador). */
export type MenuEntry = {
  label: string;
  icon?: React.ComponentType<{ size?: number }>;
  danger?: boolean;
  disabled?: boolean;
  action: () => unknown;
} | null;

/** Menú del botón derecho, propio de la app (en vez del del navegador). */
export interface ContextMenu {
  x: number;
  y: number;
  entries: MenuEntry[];
}

interface State {
  ready: boolean;
  info: AppInfo | null;
  items: Item[];
  /** Sube con cada aviso de cambios. Las fichas que no cambian conservan su objeto, así que lo que
   *  pide datos aparte (la ficha, el historial, el calendario) se recarga mirando esto. */
  revision: number;
  libraries: Library[];
  settings: Record<string, string>;

  /** Página de la barra lateral. */
  page: Page;
  /** La última lista abierta (la de la rejilla y los filtros). */
  view: View;
  query: string;
  sortKey: SortKey;
  sortDesc: boolean;
  filters: Filters;
  gridSize: number;
  filtersOpen: boolean;
  watchedMode: WatchedMode;

  hoveredId: number | null;
  selectedId: number | null;
  settingsOpen: boolean;
  scan: ScanProgress | null;
  scanError: string | null;
  dialog: Dialog | null;
  trailer: string | null;
  choice: Choice | null;
  menu: ContextMenu | null;
  transfers: TransferInfo[];
  notices: ToastNotice[];
  playing: NowPlaying[];

  init: () => Promise<void>;
  refreshItems: () => Promise<void>;
  refreshLibraries: () => Promise<void>;
  setSetting: (key: string, value: string) => void;
  setPage: (page: Page) => void;
  setQuery: (query: string) => void;
  setSort: (key: SortKey, desc: boolean) => void;
  setFilters: (update: (f: Filters) => Filters) => void;
  clearFilters: () => void;
  setGridSize: (size: number) => void;
  toggleFilters: () => void;
  setWatchedMode: (mode: WatchedMode) => void;
  hover: (id: number | null) => void;
  select: (id: number | null) => void;
  openSettings: (open: boolean) => void;
  setScan: (p: ScanProgress | null) => void;
  openDialog: (dialog: Dialog | null) => void;
  setTrailer: (key: string | null) => void;
  setTransfers: (t: TransferInfo[]) => void;
  pushNotice: (n: Notice) => void;
  dropNotice: (id: number) => void;
  setPlaying: (p: NowPlaying[]) => void;
}

let noticeId = 0;

export const GRID_MIN = 110;
export const GRID_MAX = 340;

const timers: Record<string, number> = {};

/** Guarda un ajuste en la base de datos, agrupando cambios rápidos (p. ej. el deslizador). */
function persist(key: string, value: string, delay = 0) {
  window.clearTimeout(timers[key]);
  timers[key] = window.setTimeout(() => void api.setSetting(key, value), delay);
}

/** ¿Son iguales? Solo para datos que vienen de JSON (textos, números, listas y objetos simples). */
function equal(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || a == null || b == null) return false;
  const x = a as Record<string, unknown>;
  const y = b as Record<string, unknown>;
  const keys = Object.keys(x);
  return keys.length === Object.keys(y).length && keys.every((k) => equal(x[k], y[k]));
}

/** Las fichas que no han cambiado conservan su objeto (y si no ha cambiado ninguna, la lista entera):
 *  así un aviso de cambios solo repinta los pósters que de verdad son distintos. */
function reuseItems(prev: Item[], next: Item[]): Item[] {
  const byId = new Map(prev.map((i) => [i.id, i]));
  const items = next.map((n) => {
    const p = byId.get(n.id);
    return p && equal(p, n) ? p : n;
  });
  return items.length === prev.length && items.every((n, i) => n === prev[i]) ? prev : items;
}

export const useStore = create<State>((set, get) => ({
  ready: false,
  info: null,
  items: [],
  revision: 0,
  libraries: [],
  settings: {},

  page: "home",
  view: "library",
  query: "",
  sortKey: "added",
  sortDesc: true,
  filters: emptyFilters(),
  gridSize: 180,
  filtersOpen: false,
  watchedMode: "grid",

  hoveredId: null,
  selectedId: null,
  settingsOpen: false,
  scan: null,
  scanError: null,
  dialog: null,
  trailer: null,
  choice: null,
  menu: null,
  transfers: [],
  notices: [],
  playing: [],

  init: async () => {
    const [info, settings, items, libraries] = await Promise.all([
      api.appInfo(),
      api.getSettings(),
      api.listItems(),
      api.listLibraries(),
    ]);
    const sortKey = SORT_KEYS.includes(settings.sortKey as SortKey) ? (settings.sortKey as SortKey) : "added";
    // Sin vista guardada: Series si solo hay carpetas de series.
    const onlySeries = libraries.length > 0 && libraries.every((l) => l.kind === "series");
    const view = VIEWS.includes(settings.view as View) ? (settings.view as View) : onlySeries ? "series" : "library";
    // Se vuelve a la página en la que se quedó; la primera vez, Inicio.
    const page = PAGES.includes(settings.page as Page) ? (settings.page as Page) : "home";
    set({
      ready: true,
      info,
      settings,
      items,
      libraries,
      page,
      view: isView(page) ? page : view,
      sortKey,
      sortDesc: settings.sortDesc ? settings.sortDesc === "true" : true,
      gridSize: Number(settings.gridSize) || 180,
      filtersOpen: settings.filtersOpen === "true",
      watchedMode: settings.watchedMode === "history" ? "history" : "grid",
      filters: parseFilters(settings.filters),
    });
  },

  refreshItems: async () => {
    const next = await api.listItems();
    set((s) => ({ items: reuseItems(s.items, next), revision: s.revision + 1 }));
  },
  refreshLibraries: async () => set({ libraries: await api.listLibraries() }),

  setSetting: (key, value) => {
    set({ settings: { ...get().settings, [key]: value } });
    persist(key, value);
  },
  setPage: (page) => {
    set({ page, selectedId: null, hoveredId: null });
    persist("page", page);
    if (isView(page)) {
      set({ view: page });
      persist("view", page);
    }
  },
  setQuery: (query) => set({ query }),
  setSort: (sortKey, sortDesc) => {
    set({ sortKey, sortDesc });
    persist("sortKey", sortKey);
    persist("sortDesc", String(sortDesc));
  },
  setFilters: (update) => {
    const filters = update(get().filters);
    set({ filters });
    persist("filters", JSON.stringify(filters), 400);
  },
  clearFilters: () => {
    set({ filters: emptyFilters(), query: "" });
    persist("filters", JSON.stringify(emptyFilters()));
  },
  setGridSize: (gridSize) => {
    set({ gridSize });
    persist("gridSize", String(gridSize), 400);
  },
  toggleFilters: () => {
    const filtersOpen = !get().filtersOpen;
    set({ filtersOpen });
    persist("filtersOpen", String(filtersOpen));
  },
  setWatchedMode: (watchedMode) => {
    set({ watchedMode });
    persist("watchedMode", watchedMode);
  },
  hover: (hoveredId) => set({ hoveredId }),
  select: (selectedId) => set({ selectedId }),
  openSettings: (settingsOpen) => set({ settingsOpen }),
  setScan: (p) => {
    if (!p || p.phase === "done") return set({ scan: null });
    if (p.phase === "error") return set({ scan: null, scanError: p.message });
    // Un escaneo nuevo borra el error del anterior.
    const fresh = p.phase === "scanning" && p.current === 0;
    set({ scan: p, scanError: fresh ? null : get().scanError });
  },
  openDialog: (dialog) => set({ dialog }),
  setTrailer: (trailer) => set({ trailer }),
  setTransfers: (transfers) => set({ transfers }),
  pushNotice: (n) => {
    const id = ++noticeId;
    set({ notices: [...get().notices.slice(-3), { ...n, id }] });
    // El de "marcada como vista" dura más: desde él se le pone nota.
    window.setTimeout(() => get().dropNotice(id), n.kind === "markedWatched" && n.detail ? 30000 : 8000);
  },
  dropNotice: (id) => set({ notices: get().notices.filter((n) => n.id !== id) }),
  setPlaying: (playing) => set({ playing }),
}));
