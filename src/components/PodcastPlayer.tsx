import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, Maximize2, Minimize2, SkipForward, X } from "lucide-react";
import { motion } from "motion/react";
import { Component, useEffect, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { api } from "../api";
import { useStore } from "../store";
import { episodeTitle, podcastTitle, usePodcasts, type PodcastPlay } from "../podcasts";

/**
 * Reproductor de los podcasts (YouTube dentro de la app). Apunta por dónde vas para continuar, marca el
 * episodio como visto al acabar y pasa al siguiente. Se puede hacer pequeño para seguir escuchando
 * mientras navegas por la biblioteca.
 */
export function PodcastPlayer({ playing }: { playing: PodcastPlay }) {
  const { t } = useTranslation();
  // `playing` llega como prop (no del store): al cerrar, el store ya está a null pero el componente sigue
  // montado durante la animación de salida con el último episodio.
  const mini = usePodcasts((s) => s.mini);
  const podcast = usePodcasts((s) => s.list.find((p) => p.id === playing.podcastId) ?? null);
  const item = useStore((s) => (podcast?.itemId == null ? null : (s.items.find((i) => i.id === podcast.itemId) ?? null)));
  const frame = useRef<HTMLIFrameElement>(null);
  // Guarda ya por dónde vas (al cerrar, sin esperar a la animación).
  const saveNow = useRef<() => void>(() => {});
  const { stop, setMini, load, play } = usePodcasts.getState();

  const index = podcast?.episodes.findIndex((e) => e.videoId === playing.videoId) ?? -1;
  const episode = index >= 0 ? podcast!.episodes[index] : null;
  const next = podcast && index >= 0 ? (podcast.episodes[index + 1] ?? null) : null;

  // El reproductor de YouTube cuenta por dónde va con postMessage (la misma API que usa su librería).
  useEffect(() => {
    const { podcastId, videoId } = playing;
    let current = playing.start;
    let duration = 0;
    let lastSave = Date.now();
    let heard = false;
    let ended = false;
    const save = (seconds: number) =>
      void api.podcastProgress(podcastId, videoId, Math.round(seconds), duration > 0 ? Math.round(duration) : null).then(load, console.error);
    const finish = () => {
      if (ended) return;
      ended = true;
      void api
        .podcastProgress(podcastId, videoId, Math.round(duration || current), duration > 0 ? Math.round(duration) : null)
        .then(load)
        .then(() => {
          const s = usePodcasts.getState();
          if (s.playing?.videoId !== videoId) return;
          const p = s.list.find((x) => x.id === podcastId);
          const i = p?.episodes.findIndex((e) => e.videoId === videoId) ?? -1;
          const after = p && i >= 0 ? p.episodes[i + 1] : undefined;
          if (after) s.play(podcastId, after);
        }, console.error);
    };
    const onMessage = (e: MessageEvent) => {
      if (e.source !== frame.current?.contentWindow) return;
      let data: { event?: string; info?: unknown };
      try {
        data = typeof e.data === "string" ? JSON.parse(e.data) : e.data;
      } catch {
        return;
      }
      heard = true;
      const info = data.info as { currentTime?: number; duration?: number; playerState?: number } | number | undefined;
      if (data.event === "onStateChange" && info === 0) return finish();
      if (data.event !== "infoDelivery" || typeof info !== "object" || !info) return;
      if (typeof info.duration === "number" && info.duration > 0) duration = info.duration;
      if (typeof info.currentTime === "number") current = info.currentTime;
      if (info.playerState === 0) return finish();
      if (Date.now() - lastSave > 5_000 && current > 5) {
        lastSave = Date.now();
        save(current);
      }
    };
    window.addEventListener("message", onMessage);
    let saved = -1;
    saveNow.current = () => {
      if (!ended && current > 5 && Math.round(current) !== saved) {
        saved = Math.round(current);
        save(current);
      }
    };
    window.addEventListener("beforeunload", saveNow.current);
    // Hasta que el reproductor conteste, se le pide que informe.
    const ping = window.setInterval(() => {
      if (heard) return window.clearInterval(ping);
      frame.current?.contentWindow?.postMessage(JSON.stringify({ event: "listening", id: 1, channel: "widget" }), "*");
    }, 800);
    return () => {
      window.removeEventListener("message", onMessage);
      window.removeEventListener("beforeunload", saveNow.current);
      window.clearInterval(ping);
      saveNow.current();
    };
  }, [playing]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || usePodcasts.getState().mini) return;
      e.stopImmediatePropagation();
      setMini(true);
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () => window.removeEventListener("keydown", onKey, { capture: true });
  }, []);

  const origin = encodeURIComponent(window.location.origin);
  const src = `https://www.youtube-nocookie.com/embed/${playing.videoId}?autoplay=1&rel=0&modestbranding=1&playsinline=1&enablejsapi=1&origin=${origin}&start=${Math.floor(playing.start)}`;
  const title = episode && podcast ? episodeTitle(episode, podcast, item) : "";

  return (
    <motion.div
      className={mini ? "pod-player-wrap mini" : "pod-player-wrap"}
      onClick={() => !mini && setMini(true)}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
    >
      <motion.div
        layout
        className="pod-player"
        onClick={(e) => e.stopPropagation()}
        transition={{ type: "spring", stiffness: 380, damping: 36 }}
      >
        <iframe
          key={playing.videoId}
          ref={frame}
          src={src}
          title={title || t("podcasts.title")}
          allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
          allowFullScreen
          referrerPolicy="strict-origin-when-cross-origin"
        />
        <div className="pod-bar">
          {podcast?.cover && <img className="pod-bar-cover" src={podcast.cover} alt="" />}
          <button
            className="pod-bar-text"
            onClick={() => {
              usePodcasts.getState().show(playing.podcastId);
              useStore.getState().select(null);
              useStore.getState().openSettings(false);
            }}
            title={t("podcasts.goTo")}
          >
            <strong>{title}</strong>
            <small>{podcast ? podcastTitle(podcast) : ""}</small>
          </button>
          <div className="pod-bar-actions">
            {next && (
              <button className="icon-btn small" onClick={() => podcast && play(podcast.id, next)} title={t("podcasts.next")}>
                <SkipForward size={16} />
              </button>
            )}
            {!mini && (
              <button className="icon-btn small" onClick={() => void openUrl(`https://www.youtube.com/watch?v=${playing.videoId}`)} title={t("trailer.openYoutube")}>
                <ExternalLink size={15} />
              </button>
            )}
            <button className="icon-btn small" onClick={() => setMini(!mini)} title={t(mini ? "podcasts.expand" : "podcasts.minimize")}>
              {mini ? <Maximize2 size={15} /> : <Minimize2 size={15} />}
            </button>
            <button
              className="icon-btn small"
              onClick={() => {
                saveNow.current();
                stop();
              }}
              title={t("common.close")}
            >
              <X size={16} />
            </button>
          </div>
        </div>
        {episode?.duration ? <ProgressLine videoId={playing.videoId} /> : null}
      </motion.div>
    </motion.div>
  );
}

/** Línea de progreso guardado (se actualiza cada vez que se apunta). */
function ProgressLine({ videoId }: { videoId: string }) {
  const ep = usePodcasts((s) => {
    for (const p of s.list) for (const e of p.episodes) if (e.videoId === videoId) return e;
    return null;
  });
  if (!ep?.duration) return null;
  const pct = ep.watchedAt && !ep.progress ? 100 : Math.min(100, (ep.progress / ep.duration) * 100);
  return (
    <div className="pod-bar-progress">
      <span style={{ width: `${pct}%` }} />
    </div>
  );
}

/** Si el reproductor falla, se cierra él solo en vez de tumbar la app. */
export class PodcastPlayerBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: unknown) {
    console.error("[podcast player]", error);
    usePodcasts.getState().stop();
  }

  componentDidUpdate() {
    if (this.state.failed && !usePodcasts.getState().playing) this.setState({ failed: false });
  }

  render() {
    return this.state.failed ? null : this.props.children;
  }
}
