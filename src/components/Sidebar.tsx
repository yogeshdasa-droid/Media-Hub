import { Bookmark, CalendarDays, ChartColumn, Eye, Film, House, Mic, PanelLeftClose, PanelLeftOpen, Settings, Tv } from "lucide-react";
import { motion } from "motion/react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { PAGES, type Page } from "../filters";
import { useViewCounts } from "../hooks";
import { newCount, usePodcasts } from "../podcasts";
import { useStore } from "../store";

const ICONS: Record<Page, React.ComponentType<{ size?: number }>> = {
  home: House,
  series: Tv,
  library: Film,
  podcasts: Mic,
  pending: Bookmark,
  watched: Eye,
  calendar: CalendarDays,
  stats: ChartColumn,
};

/** Páginas que empiezan un grupo nuevo (con una línea encima). */
const GROUP_STARTS: Page[] = ["pending", "calendar"];

/** Películas y Series solo si hay carpetas de ese tipo (o algo en ellas); sin carpetas, las dos. */
function usePages(counts: ReturnType<typeof useViewCounts>): Page[] {
  const page = useStore((s) => s.page);
  const libraries = useStore((s) => s.libraries);
  const has = (kind: "library" | "series") =>
    page === kind || !libraries.length || counts[kind] > 0 || libraries.some((l) => (l.kind === "series") === (kind === "series"));
  return PAGES.filter((p) => (p === "library" || p === "series" ? has(p) : true));
}

/**
 * Navegación principal. `collapsed`: solo los iconos (a mano, o porque la ventana es estrecha).
 * Ctrl+1, Ctrl+2… abren las páginas por orden.
 */
export function Sidebar({ collapsed, narrow }: { collapsed: boolean; narrow: boolean }) {
  const { t } = useTranslation();
  const page = useStore((s) => s.page);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const counts = useViewCounts();
  const pages = usePages(counts);
  // Lo que se ve en la lista: podcasts sueltos + canales (las listas de un canal van dentro de él).
  const podcastCount = usePodcasts((p) => p.list.filter((x) => x.channelId == null).length + p.channels.length);
  const podcastNew = usePodcasts((p) => newCount(p.list));

  const open = (p: Page) => {
    const s = useStore.getState();
    // Inicio con algo escrito enseña los resultados: al pulsarlo se vuelve al Inicio de verdad.
    if (p === "home") s.setQuery("");
    s.setPage(p);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || !/^[1-9]$/.test(e.key)) return;
      const s = useStore.getState();
      const target = pages[Number(e.key) - 1];
      if (!target || s.dialog || s.settingsOpen || s.trailer || s.choice) return;
      e.preventDefault();
      open(target);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const count = (p: Page) => (p === "podcasts" ? podcastCount : p === "home" || p === "calendar" || p === "stats" ? null : counts[p]);

  return (
    <nav className={collapsed ? "sidebar collapsed" : "sidebar"} aria-label={t("nav.label")}>
      <div className="nav-list">
        {pages.map((p, i) => {
          const Icon = ICONS[p];
          const active = page === p;
          const fresh = p === "podcasts" && podcastNew > 0;
          const n = fresh ? podcastNew : count(p);
          const label = t(`nav.${p}`);
          return (
            <button
              key={p}
              className={["nav-item", active && "active", GROUP_STARTS.includes(p) && "group-start"].filter(Boolean).join(" ")}
              aria-current={active ? "page" : undefined}
              aria-label={label}
              title={collapsed ? `${label} (Ctrl+${i + 1})` : `Ctrl+${i + 1}`}
              onClick={() => open(p)}
            >
              {active && <motion.span layoutId="nav-pill" className="nav-pill" transition={{ type: "spring", stiffness: 500, damping: 40 }} />}
              <Icon size={19} />
              <span className="nav-label">{label}</span>
              {n != null && n > 0 && <span className={fresh ? "nav-count new" : "nav-count"}>{n}</span>}
            </button>
          );
        })}
      </div>
      <div className="nav-foot">
        <button
          className={settingsOpen ? "nav-item active" : "nav-item"}
          aria-label={t("toolbar.settings")}
          title={collapsed ? t("toolbar.settings") : undefined}
          onClick={() => useStore.getState().openSettings(true)}
        >
          <Settings size={19} />
          <span className="nav-label">{t("toolbar.settings")}</span>
        </button>
        {/* En una ventana estrecha siempre va recogida: no hay nada que elegir. */}
        {!narrow && (
          <button
            className="nav-item subtle"
            aria-label={t(collapsed ? "nav.expand" : "nav.collapse")}
            title={collapsed ? t("nav.expand") : undefined}
            onClick={() => useStore.getState().setSetting("navCollapsed", String(!collapsed))}
          >
            {collapsed ? <PanelLeftOpen size={18} /> : <PanelLeftClose size={18} />}
            <span className="nav-label">{t("nav.collapse")}</span>
          </button>
        )}
      </div>
    </nav>
  );
}
