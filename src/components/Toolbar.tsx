import {
  ArrowDownWideNarrow,
  Mic,
  ArrowUpNarrowWide,
  CalendarDays,
  ChartColumn,
  Download,
  Plus,
  RefreshCw,
  Search,
  Settings,
  Shuffle,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { motion } from "motion/react";
import { forwardRef, Fragment } from "react";
import { useTranslation } from "react-i18next";
import { useShallow } from "zustand/react/shallow";
import { openDetail, pickAndImport, play } from "../actions";
import { api } from "../api";
import {
  activeFilterCount,
  defaultDesc,
  SORT_KEYS,
  VIEWS,
  type SortKey,
} from "../filters";
import { useViewCounts, useVisibleItems } from "../hooks";
import { GRID_MAX, GRID_MIN, useStore } from "../store";
import { newCount, usePodcasts } from "../podcasts";

export const Toolbar = forwardRef<HTMLInputElement>(
  function Toolbar(_, searchRef) {
    const { t } = useTranslation();
    const s = useStore(
      useShallow((s) => ({
        view: s.view,
        query: s.query,
        sortKey: s.sortKey,
        sortDesc: s.sortDesc,
        gridSize: s.gridSize,
        filtersOpen: s.filtersOpen,
        filterCount: activeFilterCount(s.filters),
        scanning: s.scan != null,
        hasLibraries: s.libraries.length > 0,
        movieLibraries: s.libraries.some((l) => l.kind !== "series"),
        seriesLibraries: s.libraries.some((l) => l.kind === "series"),
      })),
    );
    const actions = useStore.getState();
    const counts = useViewCounts();
    // Películas y Series solo si hay carpetas de ese tipo (o algo en ellas); sin carpetas, Películas (bienvenida).
    const views = VIEWS.filter(
      (v) =>
        v === s.view ||
        (v === "library" &&
          (s.movieLibraries || counts.library > 0 || !s.hasLibraries)) ||
        (v === "series" && (s.seriesLibraries || counts.series > 0)) ||
        v === "pending" ||
        v === "watched",
    );
    const visible = useVisibleItems();
    const podcastsOpen = usePodcasts((p) => p.open);
    const podcastsAfter = views.includes("library")
      ? "library"
      : views.includes("series")
        ? "series"
        : views[0];
    // Lo que se ve en la lista: podcasts sueltos + canales (las listas de un canal van dentro de él).
    const podcastCount = usePodcasts((p) => p.list.filter((x) => x.channelId == null).length + p.channels.length);
    const podcastNew = usePodcasts((p) => newCount(p.list));

    // Al azar entre lo que se ve: si está en disco se reproduce directamente; si no, se abre su ficha.
    const random = () => {
      if (!visible.length) return;
      const item = visible[Math.floor(Math.random() * visible.length)];
      if (item.fileCount > 0) void play(item.id);
      else openDetail(item.id);
    };

    return (
      <div className="toolbar">
        <nav className="tabs" role="tablist">
          {views.map((v) => (
            <Fragment key={v}>
              <button
                role="tab"
                aria-selected={s.view === v && !podcastsOpen}
                className={s.view === v && !podcastsOpen ? "tab active" : "tab"}
                onClick={() => {
                  usePodcasts.getState().hide();
                  actions.setView(v);
                }}
              >
                {s.view === v && !podcastsOpen && (
                  <motion.span
                    layoutId="tab-pill"
                    className="tab-pill"
                    transition={{ type: "spring", stiffness: 500, damping: 38 }}
                  />
                )}
                <span className="tab-label">{t(`views.${v}`)}</span>
                <span className="tab-count">{counts[v]}</span>
              </button>
              {/* Podcasts, después de Series y Películas. */}
              {v === podcastsAfter && (
                <button
                  role="tab"
                  aria-selected={podcastsOpen}
                  className={podcastsOpen ? "tab active" : "tab"}
                  onClick={() => {
                    actions.select(null);
                    usePodcasts.getState().show();
                  }}
                  title={t("podcasts.tabHint")}
                >
                  {podcastsOpen && (
                    <motion.span
                      layoutId="tab-pill"
                      className="tab-pill"
                      transition={{
                        type: "spring",
                        stiffness: 500,
                        damping: 38,
                      }}
                    />
                  )}
                  <Mic size={14} className="tab-label" />
                  <span className="tab-label">{t("podcasts.title")}</span>
                  {podcastNew > 0 ? (
                    <span className="tab-count tab-new">{podcastNew}</span>
                  ) : (
                    <span className="tab-count">{podcastCount}</span>
                  )}
                </button>
              )}
            </Fragment>
          ))}
        </nav>

        {!podcastsOpen && (
          <label className="search">
            <Search size={16} />
            <input
              ref={searchRef}
              value={s.query}
              placeholder={t("toolbar.search")}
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
        )}

        <div className="toolbar-spacer" />

        {!podcastsOpen && (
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
          {podcastsOpen || s.view === "series" ? null : s.view === "library" ? (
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
                  mode: s.view === "pending" ? "pending" : "watched",
                  query: s.query,
                })
              }
              title={t(`toolbar.add_${s.view}`)}
            >
              <Plus size={20} />
            </button>
          )}
          {!podcastsOpen && (
            <>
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
              <button
                className="icon-btn"
                onClick={random}
                disabled={!visible.length}
                title={t(
                  s.view === "series" ? "series.random" : "toolbar.random",
                )}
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
            </>
          )}
          <button
            className="icon-btn"
            onClick={() => useStore.getState().openDialog({ kind: "calendar" })}
            title={t("calendar.title")}
          >
            <CalendarDays size={18} />
          </button>
          <button
            className="icon-btn"
            onClick={() => useStore.getState().openDialog({ kind: "stats" })}
            title={t("stats.title")}
          >
            <ChartColumn size={18} />
          </button>
          <button
            className="icon-btn"
            onClick={() => actions.openSettings(true)}
            title={t("toolbar.settings")}
          >
            <Settings size={18} />
          </button>
        </div>
      </div>
    );
  },
);
