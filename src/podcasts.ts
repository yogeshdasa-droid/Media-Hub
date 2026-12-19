import { create } from "zustand";
import { api, type Channel, type Item, type Podcast, type PodcastEpisode } from "./api";

/** Lo que se está reproduciendo de un podcast. */
export interface PodcastPlay {
  podcastId: number;
  videoId: string;
  /** Segundo por el que empezar. */
  start: number;
}

interface PodcastState {
  /** La sección Podcasts está abierta (en lugar de la rejilla). */
  open: boolean;
  list: Podcast[];
  channels: Channel[];
  selectedId: number | null;
  /** Canal abierto (su cuadrícula de listas); con `selectedId` de una lista suya, esa lista. */
  channelId: number | null;
  playing: PodcastPlay | null;
  /** Vista del reproductor: grande, flotante (se mueve y cambia de tamaño) o panel a la derecha. */
  view: PodcastView;
  /** Vista a la que vuelve al hacerlo pequeño (flotante o panel). */
  smallView: Exclude<PodcastView, "full">;
  load: () => Promise<void>;
  show: (podcastId?: number | null) => void;
  hide: () => void;
  select: (id: number | null) => void;
  selectChannel: (id: number | null) => void;
  play: (podcastId: number, episode: PodcastEpisode) => void;
  stop: () => void;
  setView: (view: PodcastView) => void;
}

export type PodcastView = "full" | "float" | "side";

const SMALL_KEY = "podcastPlayerSmallView";
const savedSmall = (): Exclude<PodcastView, "full"> => (localStorage.getItem(SMALL_KEY) === "side" ? "side" : "float");

export const usePodcasts = create<PodcastState>((set, get) => ({
  open: false,
  list: [],
  channels: [],
  selectedId: null,
  channelId: null,
  playing: null,
  view: "full",
  smallView: savedSmall(),
  load: async () => {
    const [list, channels] = await Promise.all([api.listPodcasts(), api.listChannels()]);
    let { selectedId, channelId } = get();
    if (channelId != null && !channels.some((c) => c.id === channelId)) channelId = null;
    if (selectedId != null && !list.some((p) => p.id === selectedId)) selectedId = null;
    if (selectedId == null && channelId == null) {
      const first = list.find((p) => p.channelId == null);
      if (first) selectedId = first.id;
      else channelId = channels[0]?.id ?? null;
    }
    set({ list, channels, selectedId, channelId });
  },
  show: (podcastId) =>
    set((s) => {
      if (podcastId == null) return { open: true };
      const p = s.list.find((x) => x.id === podcastId);
      return { open: true, selectedId: podcastId, channelId: p?.channelId ?? null };
    }),
  hide: () => set({ open: false }),
  select: (selectedId) =>
    set((s) => ({ selectedId, channelId: s.list.find((x) => x.id === selectedId)?.channelId ?? null })),
  selectChannel: (channelId) => set({ channelId, selectedId: null }),
  // Si ya suena algo, se queda en la vista que tenga (p. ej. "siguiente" en la flotante no la agranda).
  play: (podcastId, e) =>
    set((s) => ({
      playing: { podcastId, videoId: e.videoId, start: e.watchedAt ? 0 : Math.max(0, e.progress - 3) },
      view: s.playing ? s.view : "full",
    })),
  stop: () => set({ playing: null, view: "full" }),
  setView: (view) => {
    if (view !== "full") localStorage.setItem(SMALL_KEY, view);
    set((s) => ({ view, smallView: view === "full" ? s.smallView : view }));
  },
}));

/** Episodios nuevos sin ver (para el número de la pestaña). */
export const newCount = (list: Podcast[]) => list.reduce((n, p) => n + p.episodes.filter((e) => e.isNew && !e.watchedAt).length, 0);

/** El episodio por el que seguir: el empezado, si no el primero sin ver. */
export function nextEpisode(p: Podcast): PodcastEpisode | null {
  return p.episodes.find((e) => !e.watchedAt && e.progress > 0) ?? p.episodes.find((e) => !e.watchedAt) ?? null;
}

const norm = (s: string) =>
  ` ${s
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9]+/g, " ")
    .trim()} `;

const isShouting = (s: string) => /[A-Z]/.test(s) && s === s.toUpperCase();
const titleCase = (s: string) => s.toLowerCase().replace(/(^|[\s(/-])(\p{L})/gu, (_, a: string, b: string) => a + b.toUpperCase());

/** Título del podcast sin el ruido de YouTube: "WHAT WE DO… | SEASON 3 AFTER THE SHADOWS | FX" → bonito. */
export function podcastTitle(p: Podcast): string {
  const parts = p.title
    .split(/\s+\|\s+/)
    .map((x) => x.trim())
    .filter((x) => x.length > 3);
  const title = (parts.length ? parts : [p.title]).join(" · ");
  return isShouting(title) ? titleCase(title) : title;
}

/** Título del episodio sin repetir el nombre del podcast o de la serie ("Episode 1 - Neverland | Alien: Earth…"). */
export function episodeTitle(e: PodcastEpisode, p: Podcast, item: Item | null): string {
  const noise = [norm(p.title), ...(item ? [norm(item.title), norm(item.originalTitle ?? "")] : [])];
  const parts = e.title.split(/\s+\|\s+/).map((x) => x.trim());
  const kept = parts.filter((x, i) => {
    if (i === 0 && parts.length === 1) return true;
    const n = norm(x);
    if (n.trim().length <= 3) return false;
    return !noise.some((z) => z.trim().length > 3 && (z.includes(n) || n.includes(z.trim())));
  });
  const out = (kept.length ? kept : parts.slice(0, 1)).join(" · ");
  return isShouting(out) ? titleCase(out) : out;
}

/** Temporada y episodio de la serie de los que habla ("Episode 3", "Ep.5"; la temporada, del título del podcast). */
export function seriesEpisodeOf(e: PodcastEpisode, p: Podcast): { season: number; episode: number } | null {
  const ep = /(?:\bep(?:isode|isodio)?\.?|#)\s*(\d{1,3})\b/i.exec(e.title);
  if (!ep) return null;
  const season = /\b(?:season|temporada|sn\.?|s)\s*(\d{1,2})\b/i.exec(`${p.title} ${e.title}`);
  return { season: season ? Number(season[1]) : 1, episode: Number(ep[1]) };
}

export function formatClock(sec: number): string {
  const s = Math.max(0, Math.round(sec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}` : `${m}:${String(r).padStart(2, "0")}`;
}

/** "4 h 40 min" / "37 min". */
export function formatLength(sec: number): string {
  const m = Math.round(sec / 60);
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 ? `${h} h ${m % 60} min` : `${h} h`;
}

export const thumb = (videoId: string, size: "mq" | "hq" | "maxres" = "mq") =>
  `https://i.ytimg.com/vi/${videoId}/${size === "maxres" ? "maxresdefault" : `${size}default`}.jpg`;
