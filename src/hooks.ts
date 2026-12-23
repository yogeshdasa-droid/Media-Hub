import { useEffect, useMemo, useState, useSyncExternalStore, type RefObject } from "react";
import { useShallow } from "zustand/react/shallow";
import { api, type Item, type NowPlaying, type Recommendation } from "./api";
import { activeFilterCount, inView, matches, queryWords, searchAll, sortItems, VIEWS, type Filters, type SortKey, type View } from "./filters";
import { useStore } from "./store";

/** Una serie empezada: con un episodio a medias, o con algo visto y algo por ver. */
export const seriesInProgress = (i: Item) =>
  i.kind === "series" && i.nextEpisode != null && (i.position != null || i.watchedEpisodes > 0);

/** Cuándo se vio por última vez (para ordenar "Seguir viendo"). */
const lastActivity = (i: Item) => {
  const a = i.playbackAt ?? "";
  const b = i.lastWatched ?? "";
  return a > b ? a : b;
};

const inProgress = (i: Item) => (i.kind === "series" ? seriesInProgress(i) : i.position != null && !!i.duration && i.fileCount > 0);

/** Lo que está a medias en disco, de lo último visto a lo primero: series, películas o, en Inicio, todo. */
export function useContinueItems(): Item[] {
  const items = useStore((s) => s.items);
  const page = useStore((s) => s.page);
  return useMemo(
    () =>
      items
        .filter((i) => inProgress(i) && (page === "home" || (page === "series") === (i.kind === "series")))
        .sort((a, b) => lastActivity(b).localeCompare(lastActivity(a))),
    [items, page],
  );
}

/** Lo que va arriba en Inicio: lo último que estabas viendo o, si no hay nada a medias, lo último añadido sin ver. */
export function useHomeHero(): Item | null {
  const items = useStore((s) => s.items);
  return useMemo(() => {
    const latest = (list: Item[], key: (i: Item) => string) =>
      list.reduce<Item | null>((best, i) => (!best || key(i) > key(best) ? i : best), null);
    return (
      latest(items.filter(inProgress), lastActivity) ??
      latest(items.filter((i) => i.fileCount > 0 && i.watchCount === 0), (i) => i.addedAt) ??
      latest(items.filter((i) => i.fileCount > 0), (i) => i.addedAt)
    );
  }, [items]);
}

/** Filas "Porque viste…" en Inicio, cuántos títulos se prueban para llenarlas y lo mínimo que merece una fila. */
const BECAUSE_ROWS = 2;
const BECAUSE_TRIES = 6;
const BECAUSE_MIN = 5;

export interface Because {
  seed: Item;
  list: Recommendation[];
}

/** Lo último que se calculó: al volver a Inicio las filas salen en el sitio, sin esperar. */
let lastBecause: { key: string; rows: Because[] } = { key: "", rows: [] };

/**
 * Recomendaciones a partir de lo último que has visto (y no has puntuado bajo): una fila por título,
 * si se puede una serie y una película. Sin lo que ya has visto, tienes a medias o está en Pendientes.
 */
export function useBecause(): Because[] {
  const items = useStore((s) => s.items);
  const hasKey = useStore((s) => !!s.settings.tmdbKey);
  const seeds = useMemo(() => {
    if (!hasKey) return [];
    const liked = items
      .filter((i) => i.tmdbId && (i.watchCount > 0 || i.watchedEpisodes > 0) && (i.myRating ?? 5) >= 3)
      .sort((a, b) => lastActivity(b).localeCompare(lastActivity(a)));
    const other = liked.find((i) => i.kind !== liked[0].kind);
    return (other ? [liked[0], other, ...liked.slice(1).filter((i) => i !== other)] : liked).slice(0, BECAUSE_TRIES);
  }, [items, hasKey]);
  const key = seeds.map((i) => i.id).join();
  const [rows, setRows] = useState<Because[]>(() => (lastBecause.key === key ? lastBecause.rows : []));

  useEffect(() => {
    if (lastBecause.key === key) return setRows(lastBecause.rows);
    let current = true;
    void (async () => {
      const found: Because[] = [];
      const used = new Set<string>();
      for (const seed of seeds) {
        const all = await api.recommendations(seed.id).catch(() => null);
        if (!current) return;
        if (!all) continue;
        const known = new Map(useStore.getState().items.map((i) => [`${i.kind}-${i.tmdbId}`, i]));
        const list = all.filter((r) => {
          const id = `${r.kind}-${r.id}`;
          const own = known.get(id);
          return !used.has(id) && (!own || (own.fileCount > 0 && own.watchCount === 0 && own.watchedEpisodes === 0 && own.position == null));
        });
        if (list.length < BECAUSE_MIN) continue;
        list.forEach((r) => used.add(`${r.kind}-${r.id}`));
        // Lo que ya está en disco, primero: se puede ver ahora mismo.
        list.sort((a, b) => Number(b.itemId != null) - Number(a.itemId != null));
        found.push({ seed, list });
        if (found.length === BECAUSE_ROWS) break;
      }
      // Sin conexión no se recuerda: la próxima vez que se abra Inicio se vuelve a probar.
      if (found.length) lastBecause = { key, rows: found };
      setRows(found);
    })();
    return () => {
      current = false;
    };
  }, [key]);
  return rows;
}

/**
 * Busca ya la cabecera del episodio que toca, porque lo normal es darle a reproducir desde aquí: así
 * "Saltar cabecera" sale desde el principio. Espera un poco por si solo se está pasando de largo.
 */
export function usePrepareNext(item: Item | null, delay: number) {
  const file = item?.kind === "series" ? item.nextEpisode?.fileId : undefined;
  useEffect(() => {
    if (file == null) return;
    const timer = window.setTimeout(() => void api.prepareSegments(file).catch(() => {}), delay);
    return () => window.clearTimeout(timer);
  }, [file, delay]);
}

/** ¿Se enseña "Seguir viendo"? Solo en Películas y Series y sin buscar ni filtrar (ahí estorbaría). */
export function useShowContinue(): boolean {
  return useStore(
    (s) => (s.page === "library" || s.page === "series") && !s.query.trim() && activeFilterCount(s.filters) === 0,
  );
}

/** La sesión de reproducción en curso de esa película, si la hay. */
export function useNowPlaying(itemId: number): NowPlaying | undefined {
  return useStore((s) => s.playing.find((p) => p.itemId === itemId));
}

/** Películas de la pestaña actual, antes de filtrar (sirve para calcular las opciones de filtro). */
export function useViewItems(): Item[] {
  const { items, view } = useStore(useShallow((s) => ({ items: s.items, view: s.view })));
  return useMemo(() => items.filter((i) => inView(i, view)), [items, view]);
}

/** Recuerda el último resultado: varios componentes piden la misma lista y así se calcula una sola vez. */
function memoLast<A extends unknown[], R>(fn: (...args: A) => R): (...args: A) => R {
  let last: { args: A; result: R } | null = null;
  return (...args) => {
    if (!last || args.some((a, i) => a !== last!.args[i])) last = { args, result: fn(...args) };
    return last.result;
  };
}

const NONE: Item[] = [];
const searchResults = memoLast((items: Item[], query: string) => (query ? searchAll(items, query) : NONE));
const viewResults = memoLast((items: Item[], view: View, filters: Filters, query: string, sortKey: SortKey, sortDesc: boolean) => {
  const words = queryWords(query);
  return sortItems(items.filter((i) => inView(i, view) && matches(i, filters, words)), sortKey, sortDesc);
});

/** Lo que se ve en la rejilla: lista + filtros + búsqueda + orden. En Inicio, la búsqueda es en toda la biblioteca. */
export function useVisibleItems(): Item[] {
  return useStore((s) =>
    s.page === "home"
      ? searchResults(s.items, s.query.trim())
      : viewResults(s.items, s.view, s.filters, s.query.trim(), s.sortKey, s.sortDesc),
  );
}

export function useViewCounts(): Record<View, number> {
  const items = useStore((s) => s.items);
  return useMemo(() => {
    const counts: Record<View, number> = { library: 0, series: 0, pending: 0, watched: 0 };
    for (const i of items) for (const v of VIEWS) if (inView(i, v)) counts[v]++;
    return counts;
  }, [items]);
}

export function useElementWidth(ref: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);
  return width;
}

/** ¿Se cumple esa consulta CSS? (p. ej. una ventana estrecha). */
export function useMediaQuery(query: string): boolean {
  return useSyncExternalStore(
    (changed) => {
      const media = window.matchMedia(query);
      media.addEventListener("change", changed);
      return () => media.removeEventListener("change", changed);
    },
    () => window.matchMedia(query).matches,
  );
}

/** Valor que solo cambia cuando lleva `delay` ms estable (evita cambios bruscos al mover el ratón). */
export function useDebounced<T>(value: T, delay: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setV(value), delay);
    return () => window.clearTimeout(id);
  }, [value, delay]);
  return v;
}

/**
 * La rueda del ratón desplaza en horizontal una fila que no cabe (el reparto de la ficha). Al llegar
 * a un extremo, la rueda vuelve a mover la página. `deps`: cuándo puede aparecer o cambiar la fila.
 */
export function useWheelScrollX(ref: RefObject<HTMLElement | null>, deps: unknown[]) {
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.deltaY || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
      const max = el.scrollWidth - el.clientWidth;
      if (max <= 0 || (e.deltaY < 0 && el.scrollLeft <= 0) || (e.deltaY > 0 && el.scrollLeft >= max - 1)) return;
      e.preventDefault();
      el.scrollLeft += e.deltaY * 1.5;
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, deps);
}
