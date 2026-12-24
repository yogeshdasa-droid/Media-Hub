import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Download, Plus, SearchX } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { askFinished, checkForUpdates, confirmQuit, importPaths, syncTray } from "./actions";
import { api, onConfirmQuit, onLibraryChanged, onNotice, onPlayback, onScanProgress, onTransfers } from "./api";
import { ActiveFilters } from "./components/ActiveFilters";
import { Backdrop } from "./components/Backdrop";
import { ChoiceDialog } from "./components/ChoiceDialog";
import { ContextMenu } from "./components/ContextMenu";
import { ContinueRow } from "./components/ContinueRow";
import { Detail } from "./components/Detail";
import { FilterPanel } from "./components/FilterPanel";
import { Grid } from "./components/Grid";
import { HistoryList } from "./components/History";
import { ImportDialog } from "./components/ImportDialog";
import { PersonDialog } from "./components/PersonDialog";
import { SearchDialog } from "./components/SearchDialog";
import { SubtitlesDialog } from "./components/SubtitlesDialog";
import { CalendarPage } from "./components/CalendarPage";
import { Home } from "./components/Home";
import { Sidebar } from "./components/Sidebar";
import { StatsPage } from "./components/StatsPage";
import { Settings } from "./components/Settings";
import { TitleBar } from "./components/TitleBar";
import { Toasts } from "./components/Toasts";
import { Toolbar } from "./components/Toolbar";
import { Trailer } from "./components/Trailer";
import { Welcome } from "./components/Welcome";
import { Podcasts } from "./components/Podcasts";
import { PodcastPlayer, PodcastPlayerBoundary } from "./components/PodcastPlayer";
import { usePodcasts } from "./podcasts";
import { activeFilterCount, isView } from "./filters";
import { useContinueItems, useHomeHero, useMediaQuery, useShowContinue, useVisibleItems } from "./hooks";
import { useStore } from "./store";
import { useTheme } from "./theme";

export default function App() {
  const { t, i18n } = useTranslation();
  const searchRef = useRef<HTMLInputElement>(null);
  const [dragging, setDragging] = useState(false);
  const page = useStore((s) => s.page);
  const filtersOpen = useStore((s) => s.filtersOpen);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const dialog = useStore((s) => s.dialog);
  const trailer = useStore((s) => s.trailer);
  const choice = useStore((s) => s.choice);
  const menu = useStore((s) => s.menu);
  const hasLibraries = useStore((s) => s.libraries.length > 0);
  const theme = useStore((s) => s.settings.theme);
  const query = useStore((s) => s.query);
  const filtered = useStore((s) => activeFilterCount(s.filters) > 0);
  const selected = useStore((s) => (s.selectedId == null ? null : (s.items.find((i) => i.id === s.selectedId) ?? null)));
  const visible = useVisibleItems();
  const continueItems = useContinueItems();
  const showContinue = useShowContinue() && continueItems.length > 0;
  const historyMode = useStore((s) => s.page === "watched" && s.watchedMode === "history");
  const searchingAll = page === "home" && query.trim() !== "";
  const hero = useHomeHero();
  const narrow = useMediaQuery("(max-width: 1180px)");
  const navCollapsed = useStore((s) => s.settings.navCollapsed === "true") || narrow;
  const podcastPlaying = usePodcasts((s) => s.playing);
  const podcastSide = usePodcasts((s) => s.playing != null && s.view === "side");
  useTheme(theme);
  // El menú del icono de notificación, en el idioma de la interfaz.
  useEffect(syncTray, [i18n.language]);

  useEffect(() => {
    const { refreshItems, refreshLibraries, setScan, setTransfers, setPlaying, pushNotice } = useStore.getState();
    let timer = 0;
    const subs = [
      onScanProgress((p) => {
        setScan(p);
        if (p.phase === "done") void refreshLibraries();
      }),
      onLibraryChanged(() => {
        window.clearTimeout(timer);
        timer = window.setTimeout(() => void refreshItems(), 150);
      }),
      onTransfers(setTransfers),
      onPlayback(setPlaying),
      onConfirmQuit(() => void confirmQuit()),
      onNotice((n) => (n.kind === "askFinished" && n.itemId ? void askFinished(n.itemId, n.title) : pushNotice(n))),
      // Arrastrar vídeos a la ventana los importa, como el botón Importar.
      getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type === "enter" || e.payload.type === "over") setDragging(true);
        else if (e.payload.type === "leave") setDragging(false);
        else if (e.payload.type === "drop") {
          setDragging(false);
          void importPaths(e.payload.paths);
        }
      }),
    ];
    void api.listTransfers().then(setTransfers);
    // Podcasts: se cargan y, al rato, se buscan episodios nuevos (como mucho cada 6 horas).
    const podcasts = usePodcasts.getState();
    const refreshPodcasts = () =>
      void api
        .refreshPodcasts(false)
        .then(() => usePodcasts.getState().load())
        .catch(console.error);
    // Uno recién añadido sin episodios todavía se lee enseguida; el resto, al rato.
    void podcasts
      .load()
      .then(() => {
        const { list, channels } = usePodcasts.getState();
        if (list.some((p) => !p.episodes.length) || channels.some((c) => !c.lists.length)) refreshPodcasts();
      })
      .catch(console.error);
    const podcastTimer = window.setTimeout(refreshPodcasts, 8000);
    void api.nowPlaying().then(setPlaying);
    // Se enseña la ventana (arranca oculta para evitar el destello blanco), salvo al iniciar minimizado.
    void api.mainReady();
    // Al abrir, se reescanea en segundo plano para recoger archivos nuevos o borrados.
    if (useStore.getState().libraries.length) void api.startScan();
    // Versión nueva en GitHub (salvo que se haya desactivado en Ajustes), sin estorbar al arrancar.
    const updateTimer = window.setTimeout(() => {
      if (useStore.getState().settings.autoUpdate !== "false") void checkForUpdates(false);
    }, 4000);
    // OpenSubtitles borra las claves que pasan 60 días sin descargar nada: a los 50, se avisa.
    const subsTimer = window.setTimeout(() => {
      const { settings, pushNotice } = useStore.getState();
      const last = settings.subtitlesLastDownload;
      if (!settings.opensubtitlesKey || !last) return;
      const days = (Date.now() - new Date(`${last}T00:00`).getTime()) / 86_400_000;
      if (days >= 50) pushNotice({ kind: "subtitleReminder", title: String(Math.floor(days)), itemId: null, detail: null });
    }, 6000);

    const onKey = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
      if ((e.ctrlKey && e.key.toLowerCase() === "f") || (e.key === "/" && !typing)) {
        e.preventDefault();
        // Las páginas sin buscador llevan al de Inicio, que busca en toda la biblioteca.
        const s = useStore.getState();
        if (!searchRef.current) s.setPage("home");
        requestAnimationFrame(() => {
          searchRef.current?.focus();
          searchRef.current?.select();
        });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      subs.forEach((s) => void s.then((f) => f()));
      window.removeEventListener("keydown", onKey);
      window.clearTimeout(updateTimer);
      window.clearTimeout(subsTimer);
      window.clearTimeout(podcastTimer);
    };
  }, []);

  const showWelcome = !hasLibraries && (page === "library" || page === "series" || page === "home");
  const list = isView(page) || searchingAll;
  // Sin resultados por lo que se ha escrito o filtrado, no porque la lista esté vacía.
  const narrowed = query.trim() !== "" || filtered;
  const addToList = () =>
    useStore.getState().openDialog({ kind: "search", mode: page === "watched" ? "watched" : "pending", query });

  return (
    <div className={["app", podcastSide && "pod-side-open", navCollapsed && "nav-collapsed"].filter(Boolean).join(" ")}>
      <Backdrop items={page === "home" && !searchingAll ? (hero ? [hero] : []) : page === "calendar" || page === "stats" ? [] : visible} />
      <TitleBar />
      <div className="shell">
        <Sidebar collapsed={navCollapsed} narrow={narrow} />
        <div className="workspace">
          {(isView(page) || page === "home") && !showWelcome && <Toolbar ref={searchRef} />}
          <div className="body">
            <AnimatePresence initial={false}>{filtersOpen && !showWelcome && isView(page) && <FilterPanel key="filters" />}</AnimatePresence>
            <main className="content">
              {showWelcome ? (
                <Welcome />
              ) : list ? (
                <>
                  <ActiveFilters count={visible.length} />
                  {historyMode && visible.length > 0 ? (
                    <HistoryList items={visible} />
                  ) : visible.length > 0 ? (
                    <Grid items={visible} header={showContinue ? <ContinueRow items={continueItems} /> : null} />
                  ) : (
                    <div className="empty">
                      <SearchX size={40} strokeWidth={1.5} />
                      <p>{t(narrowed ? "grid.noMatch" : `grid.empty_${page}`)}</p>
                      {(page === "pending" || page === "watched") && (
                        <button className="btn primary" onClick={addToList}>
                          <Plus size={18} />
                          {t(`toolbar.add_${page}`)}
                        </button>
                      )}
                    </div>
                  )}
                </>
              ) : page === "podcasts" ? (
                <Podcasts />
              ) : page === "calendar" ? (
                <CalendarPage />
              ) : page === "stats" ? (
                <StatsPage />
              ) : (
                <Home />
              )}
            </main>
          </div>
        </div>
      </div>
      {selected && <Detail item={selected} />}
      <AnimatePresence>
        {settingsOpen && <Settings key="settings" />}
        {dialog?.kind === "search" && <SearchDialog key="search" {...dialog} />}
        {dialog?.kind === "subtitles" && <SubtitlesDialog key="subtitles" fileId={dialog.fileId} title={dialog.title} />}
        {dialog?.kind === "import" && <ImportDialog key="import" paths={dialog.paths} />}
        {dialog?.kind === "person" && <PersonDialog key={`person${dialog.personId}`} personId={dialog.personId} />}
        {trailer && <Trailer key="trailer" videoKey={trailer} />}
        {choice && <ChoiceDialog key="choice" choice={choice} />}
        {menu && <ContextMenu key={`menu${menu.x},${menu.y}`} menu={menu} />}
      </AnimatePresence>
      <PodcastPlayerBoundary>
        <AnimatePresence>{podcastPlaying && <PodcastPlayer key="podcast-player" playing={podcastPlaying} />}</AnimatePresence>
      </PodcastPlayerBoundary>
      <AnimatePresence>
        {dragging && hasLibraries && (
          <motion.div className="drop-overlay" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
            <div className="drop-box">
              <Download size={36} />
              <strong>{t("import.drop")}</strong>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
      <Toasts />
    </div>
  );
}
