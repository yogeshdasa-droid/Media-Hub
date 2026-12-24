import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, Maximize2, PanelRight, PictureInPicture2, SkipForward, X } from "lucide-react";
import { motion } from "motion/react";
import { Component, useEffect, useLayoutEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { api } from "../api";
import { modalOpen } from "../modal";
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
  const view = usePodcasts((s) => s.view);
  const mini = view !== "full";
  const podcast = usePodcasts((s) => s.list.find((p) => p.id === playing.podcastId) ?? null);
  const item = useStore((s) => (podcast?.itemId == null ? null : (s.items.find((i) => i.id === podcast.itemId) ?? null)));
  const frame = useRef<HTMLIFrameElement>(null);
  // Guarda ya por dónde vas (al cerrar, sin esperar a la animación).
  const saveNow = useRef<() => void>(() => {});
  const { stop, setView, load, play } = usePodcasts.getState();
  const setMini = (small: boolean) => setView(small ? usePodcasts.getState().smallView : "full");
  const float = useFloating(view === "float");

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
      if (e.key !== "Escape" || usePodcasts.getState().view !== "full" || modalOpen()) return;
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
      className={`pod-player-wrap ${view}${mini ? " mini" : ""}${float.busy ? " busy" : ""}`}
      style={view === "float" ? { left: float.rect.x, top: float.rect.y, width: float.rect.w } : undefined}
      onClick={() => !mini && setMini(true)}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
    >
      <motion.div
        layout
        layoutDependency={view}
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
        {view === "float" && (
          <>
            <div className="pod-drag-top" onPointerDown={float.startMove} onDoubleClick={float.snap} title={t("podcasts.drag")} />
            {(["tl", "tr", "bl", "br"] as const).map((c) => (
              <div key={c} className={`pod-resize ${c}`} onPointerDown={(e) => float.startResize(e, c)} title={t("podcasts.resize")} />
            ))}
          </>
        )}
        <div className="pod-bar" onPointerDown={view === "float" ? float.startMove : undefined} onDoubleClick={view === "float" ? float.snap : undefined}>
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
            {view !== "float" && (
              <button className="icon-btn small" onClick={() => setView("float")} title={t("podcasts.viewFloat")}>
                <PictureInPicture2 size={15} />
              </button>
            )}
            {view !== "side" && (
              <button className="icon-btn small" onClick={() => setView("side")} title={t("podcasts.viewSide")}>
                <PanelRight size={15} />
              </button>
            )}
            {mini && (
              <button className="icon-btn small" onClick={() => setView("full")} title={t("podcasts.expand")}>
                <Maximize2 size={15} />
              </button>
            )}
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

interface Rect {
  x: number;
  y: number;
  w: number;
}

const RECT_KEY = "podcastPlayerRect";
const MIN_W = 260;
const MARGIN = 12;
/** Alto aproximado de la ventana flotante para un ancho (vídeo 16:9 + barra). */
const heightFor = (w: number) => (w * 9) / 16 + 54;

function clampRect(r: Rect): Rect {
  const W = window.innerWidth;
  const H = window.innerHeight;
  const w = Math.round(Math.max(MIN_W, Math.min(r.w, W - MARGIN * 2, ((H - 60) - 54) * (16 / 9))));
  const h = heightFor(w);
  return {
    w,
    x: Math.round(Math.max(MARGIN, Math.min(r.x, W - w - MARGIN))),
    y: Math.round(Math.max(MARGIN, Math.min(r.y, H - h - MARGIN))),
  };
}

function loadRect(): Rect {
  try {
    const r = JSON.parse(localStorage.getItem(RECT_KEY) ?? "");
    if (typeof r?.x === "number" && typeof r?.y === "number" && typeof r?.w === "number") return clampRect(r);
  } catch {
    /* sin guardar todavía */
  }
  const w = 420;
  return clampRect({ w, x: window.innerWidth - w - 20, y: window.innerHeight - heightFor(w) - 20 });
}

/**
 * Ventana flotante: se arrastra por la barra (o el borde de arriba), se cambia de tamaño con la esquina,
 * doble clic la pega a la esquina más cercana. Se acuerda de dónde la dejaste.
 */
function useFloating(active: boolean) {
  const [rect, setRect] = useState<Rect>(loadRect);
  // Mientras arrastras, el iframe no debe tragarse el ratón.
  const [busy, setBusy] = useState(false);
  const rectRef = useRef(rect);
  rectRef.current = rect;

  const commit = (r: Rect) => {
    const c = clampRect(r);
    setRect(c);
    localStorage.setItem(RECT_KEY, JSON.stringify(c));
  };

  useLayoutEffect(() => {
    if (!active) return;
    const onResize = () => setRect((r) => clampRect(r));
    onResize();
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, [active]);

  // Se arrastra también desde el título (es un botón): solo cuenta como arrastre al mover unos píxeles,
  // y entonces el clic que viene detrás se anula. Los botones de acciones nunca arrastran.
  const track = (e: ReactPointerEvent, apply: (dx: number, dy: number, start: Rect) => Rect) => {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest(".pod-bar-actions button")) return;
    const el = e.currentTarget as HTMLElement;
    const id = e.pointerId;
    const start = rectRef.current;
    const sx = e.clientX;
    const sy = e.clientY;
    let last = start;
    let dragging = false;
    const begin = () => {
      dragging = true;
      try {
        el.setPointerCapture(id);
      } catch {
        /* el puntero ya se soltó */
      }
      setBusy(true);
    };
    // La esquina de cambiar tamaño no es un clic: arrastra desde el primer momento.
    if (!(e.target as HTMLElement).closest("button")) {
      e.preventDefault();
      begin();
    }
    const move = (ev: PointerEvent) => {
      if (ev.pointerId !== id) return;
      if (!dragging) {
        if (Math.hypot(ev.clientX - sx, ev.clientY - sy) < 5) return;
        begin();
      }
      last = clampRect(apply(ev.clientX - sx, ev.clientY - sy, start));
      setRect(last);
    };
    const up = (ev: PointerEvent) => {
      if (ev.pointerId !== id) return;
      window.removeEventListener("pointermove", move, true);
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("pointercancel", up, true);
      if (!dragging) return;
      setBusy(false);
      commit(last);
      const swallow = (c: MouseEvent) => {
        c.stopPropagation();
        c.preventDefault();
      };
      window.addEventListener("click", swallow, { capture: true, once: true });
      window.setTimeout(() => window.removeEventListener("click", swallow, true), 0);
    };
    window.addEventListener("pointermove", move, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", up, true);
  };

  return {
    rect,
    busy,
    startMove: (e: ReactPointerEvent) => track(e, (dx, dy, s) => ({ ...s, x: s.x + dx, y: s.y + dy })),
    // Desde cualquier esquina; la esquina contraria se queda quieta. Vale mover en horizontal o en vertical.
    startResize: (e: ReactPointerEvent, corner: "tl" | "tr" | "bl" | "br") =>
      track(e, (dx, dy, s) => {
        const left = corner[1] === "l";
        const top = corner[0] === "t";
        const byX = left ? -dx : dx;
        const byY = ((top ? -dy : dy) * 16) / 9;
        const w = Math.max(MIN_W, s.w + (Math.abs(byX) >= Math.abs(byY) ? byX : byY));
        const right = s.x + s.w;
        const bottom = s.y + heightFor(s.w);
        return { w, x: left ? right - w : s.x, y: top ? bottom - heightFor(w) : s.y };
      }),
    snap: (e: ReactMouseEvent) => {
      if ((e.target as HTMLElement).closest("button")) return;
      const r = rectRef.current;
      const h = heightFor(r.w);
      const left = r.x + r.w / 2 < window.innerWidth / 2;
      const top = r.y + h / 2 < window.innerHeight / 2;
      commit({
        w: r.w,
        x: left ? 20 : window.innerWidth - r.w - 20,
        y: top ? 50 : window.innerHeight - h - 20,
      });
    },
  };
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
