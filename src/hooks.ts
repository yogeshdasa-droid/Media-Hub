import { useEffect, useMemo, useState, type RefObject } from "react";
import { useShallow } from "zustand/react/shallow";
import type { Item, NowPlaying } from "./api";
import { activeFilterCount, inView, matches, sortItems, VIEWS, type View } from "./filters";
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

/** Lo que está a medias en disco (películas o series, según la pestaña), de lo último visto a lo primero. */
export function useContinueItems(): Item[] {
  const items = useStore((s) => s.items);
  const view = useStore((s) => s.view);
  return useMemo(
    () =>
      items
        .filter((i) =>
          view === "series"
            ? seriesInProgress(i)
            : i.kind === "movie" && i.position != null && i.duration && i.fileCount > 0,
        )
        .sort((a, b) => lastActivity(b).localeCompare(lastActivity(a))),
    [items, view],
  );
}

/** ¿Se enseña "Seguir viendo"? Solo en Películas y Series y sin buscar ni filtrar (ahí estorbaría). */
export function useShowContinue(): boolean {
  return useStore(
    (s) => (s.view === "library" || s.view === "series") && !s.query.trim() && activeFilterCount(s.filters) === 0,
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

/** Lo que se ve en la rejilla: pestaña + filtros + búsqueda + orden. */
export function useVisibleItems(): Item[] {
  const viewItems = useViewItems();
  const { filters, query, sortKey, sortDesc } = useStore(
    useShallow((s) => ({ filters: s.filters, query: s.query.trim(), sortKey: s.sortKey, sortDesc: s.sortDesc })),
  );
  return useMemo(
    () => sortItems(viewItems.filter((i) => matches(i, filters, query)), sortKey, sortDesc),
    [viewItems, filters, query, sortKey, sortDesc],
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
