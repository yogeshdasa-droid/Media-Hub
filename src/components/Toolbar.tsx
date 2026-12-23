import {
  ArrowDownWideNarrow,
  ArrowUpNarrowWide,
  Download,
  Plus,
  RefreshCw,
  Search,
  Shuffle,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { forwardRef } from "react";
import { useTranslation } from "react-i18next";
import { useShallow } from "zustand/react/shallow";
import { openDetail, pickAndImport, play } from "../actions";
import { api } from "../api";
import {
  activeFilterCount,
  defaultDesc,
  SORT_KEYS,
  type SortKey,
} from "../filters";
import { useVisibleItems } from "../hooks";
import { GRID_MAX, GRID_MIN, useStore } from "../store";

/** Barra de arriba: buscar y, en las listas, ordenar, filtrar y añadir. Se navega con la barra lateral. */
export const Toolbar = forwardRef<HTMLInputElement>(
  function Toolbar(_, searchRef) {
    const { t } = useTranslation();
    const s = useStore(
      useShallow((s) => ({
        page: s.page,
        query: s.query,
        sortKey: s.sortKey,
        sortDesc: s.sortDesc,
        gridSize: s.gridSize,
        filtersOpen: s.filtersOpen,
        filterCount: activeFilterCount(s.filters),
        scanning: s.scan != null,
        hasLibraries: s.libraries.length > 0,
      })),
    );
    const actions = useStore.getState();
    const visible = useVisibleItems();
    const items = useStore((s) => s.items);
    // En Inicio, sin buscar nada, al azar entre todo lo que hay en disco.
    const home = s.page === "home";
    const pool = home && !s.query.trim() ? items.filter((i) => i.fileCount > 0) : visible;

    // Al azar entre lo que se ve: si está en disco se reproduce directamente; si no, se abre su ficha.
    const random = () => {
      if (!pool.length) return;
      const item = pool[Math.floor(Math.random() * pool.length)];
      if (item.fileCount > 0) void play(item.id);
      else openDetail(item.id);
    };

    return (
      <div className="toolbar">
        <label className="search">
          <Search size={16} />
          <input
            ref={searchRef}
            value={s.query}
            placeholder={t(home ? "home.search" : "toolbar.search")}
            onChange={(e) => actions.setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") actions.setQuery("");
              // Flecha abajo o Intro: al primer resultado, para seguir con el teclado.
              else if (e.key === "ArrowDown" || e.key === "Enter") {
                const first = document.querySelector<HTMLElement>(
                  '.grid-scroll [data-index="0"]',
                );
                if (first) {
                  e.preventDefault();
                  first.focus();
                }
              }
            }}
            spellCheck={false}
          />
          {s.query && (
            <button
              className="search-clear"
              onClick={() => actions.setQuery("")}
              title={t("toolbar.clearSearch")}
            >
              <X size={14} />
            </button>
          )}
        </label>

        <div className="toolbar-spacer" />

        {!home && (
          <>
            <div className="sort">
              <select
                value={s.sortKey}
                onChange={(e) => {
                  const key = e.target.value as SortKey;
                  actions.setSort(key, defaultDesc(key));
                }}
                title={t("toolbar.sortBy")}
              >
                {SORT_KEYS.map((k) => (
                  <option key={k} value={k}>
                    {t(`sort.${k}`)}
                  </option>
                ))}
              </select>
              <button
                className="icon-btn"
                onClick={() => actions.setSort(s.sortKey, !s.sortDesc)}
                title={t(
                  s.sortDesc ? "toolbar.descending" : "toolbar.ascending",
                )}
              >
                {s.sortDesc ? (
                  <ArrowDownWideNarrow size={18} />
                ) : (
                  <ArrowUpNarrowWide size={18} />
                )}
              </button>
            </div>

            <label className="size-slider" title={t("toolbar.posterSize")}>
              <span className="size-dot small" />
              <input
                type="range"
                min={GRID_MIN}
                max={GRID_MAX}
                value={s.gridSize}
                onChange={(e) => actions.setGridSize(Number(e.target.value))}
                style={{
                  ["--fill" as string]: `${((s.gridSize - GRID_MIN) / (GRID_MAX - GRID_MIN)) * 100}%`,
                }}
              />
              <span className="size-dot big" />
            </label>
          </>
        )}

        <div className="toolbar-group">
          {home || s.page === "series" ? null : s.page === "library" ? (
            <button
              className="icon-btn"
              onClick={() => void pickAndImport()}
              disabled={!s.hasLibraries}
              title={t("toolbar.import")}
            >
              <Download size={18} />
            </button>
          ) : (
            <button
              className="icon-btn"
              onClick={() =>
                actions.openDialog({
                  kind: "search",
                  mode: s.page === "pending" ? "pending" : "watched",
                  query: s.query,
                })
              }
              title={t(`toolbar.add_${s.page}`)}
            >
              <Plus size={20} />
            </button>
          )}
          {!home && (
            <button
              className={s.filtersOpen ? "icon-btn active" : "icon-btn"}
              onClick={actions.toggleFilters}
              title={t("toolbar.filters")}
            >
              <SlidersHorizontal size={18} />
              {s.filterCount > 0 && (
                <span className="badge">{s.filterCount}</span>
              )}
            </button>
          )}
          <button
            className="icon-btn"
            onClick={random}
            disabled={!pool.length}
            title={t(home ? "home.random" : s.page === "series" ? "series.random" : "toolbar.random")}
          >
            <Shuffle size={18} />
          </button>
          <button
            className="icon-btn"
            onClick={() => void api.startScan()}
            disabled={s.scanning || !s.hasLibraries}
            title={t("toolbar.rescan")}
          >
            <RefreshCw
              size={18}
              className={s.scanning ? "spin" : undefined}
            />
          </button>
        </div>
      </div>
    );
  },
);
