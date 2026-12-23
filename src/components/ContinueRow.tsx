import { Play, X } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { movieMenu, openMenu, play } from "../actions";
import { api, episodeCode, fileUrl, type Item } from "../api";
import { useNowPlaying } from "../hooks";
import { useStore } from "../store";
import { formatRemaining, hueOf } from "../util";
import { ScrollRow } from "./ScrollRow";

export function ContinueCard({ item }: { item: Item }) {
  const { t } = useTranslation();
  const live = useNowPlaying(item.id);
  const [loaded, setLoaded] = useState(false);
  const position = live?.position ?? item.position;
  const duration = live?.duration ?? item.duration;
  const next = item.kind === "series" ? item.nextEpisode : null;
  // Una serie sin episodio a medias: la barra es lo visto de la serie.
  const progress =
    position && duration
      ? Math.min(1, position / duration)
      : next && item.episodeCount
        ? item.watchedEpisodes / item.episodeCount
        : 0;
  const subtitle = live
    ? t("continue.playingNow")
    : next
      ? `${episodeCode(next.season, next.episode)}${next.title ? ` · ${next.title}` : ""}` +
        (item.position != null ? ` · ${t("continue.remaining", { time: formatRemaining(position, duration) })}` : "")
      : t("continue.remaining", { time: formatRemaining(position, duration) });
  const image = fileUrl(item.backdrop ?? item.frame) ?? fileUrl(item.poster);
  return (
    <div className="continue-card" onContextMenu={(e) => openMenu(e, movieMenu(item))}>
      <button className="continue-open" onClick={() => useStore.getState().select(item.id)}>
        {image ? (
          <img src={image} alt="" loading="lazy" decoding="async" className={loaded ? "loaded" : undefined} onLoad={() => setLoaded(true)} />
        ) : (
          <div className="poster-fallback" style={{ ["--hue" as string]: hueOf(item.title) }} />
        )}
        <span className="continue-shade" />
        <span className="continue-text">
          <strong>{item.title}</strong>
          <small>{subtitle}</small>
        </span>
        <span className="progress">
          <span style={{ width: `${progress * 100}%` }} />
        </span>
      </button>
      {!live && (
        <button className="continue-play" onClick={() => void play(item.id)} title={t("detail.resume")}>
          <Play size={22} fill="currentColor" strokeWidth={0} />
        </button>
      )}
      {item.position != null && (
        <button className="continue-remove icon-btn small" onClick={() => void api.clearProgress(item.id)} title={t("continue.remove")}>
          <X size={14} />
        </button>
      )}
    </div>
  );
}

/** Ancho de las tarjetas apaisadas: crecen con el deslizador de tamaño, como los pósters. */
export const useContinueWidth = () => useStore((s) => Math.round(Math.max(220, Math.min(400, s.gridSize * 1.6))));

/** Fila "Seguir viendo": las películas a medias, con su progreso; se continúa con un clic. */
export function ContinueRow({ items }: { items: Item[] }) {
  const { t } = useTranslation();
  const width = useContinueWidth();
  return (
    <ScrollRow title={t("continue.title")} cardWidth={width}>
      {items.map((item) => (
        <ContinueCard key={item.id} item={item} />
      ))}
    </ScrollRow>
  );
}
