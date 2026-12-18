import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Check, CheckCheck, FolderOpen, Play, Tv } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { play } from "../actions";
import { api, cachedTmdbImage, episodeCode, parseDbDate, type Episode, type Item } from "../api";
import { useNowPlaying } from "../hooks";
import { formatDate, formatRuntime, formatSize } from "../util";

const today = () => new Date().toISOString().slice(0, 10);

/** Temporadas de una serie (pestañas) y sus episodios: los de TMDb y los que tienes en disco. */
export function SeriesEpisodes({ item, episodes, onError }: { item: Item; episodes: Episode[]; onError: (e: unknown) => void }) {
  const { t } = useTranslation();
  const live = useNowPlaying(item.id);
  const next = item.nextEpisode;

  // Temporadas en orden; los especiales (0) al final.
  const seasons = useMemo(() => {
    const set = [...new Set(episodes.map((e) => e.season))];
    return set.sort((a, b) => (a === 0 ? 1 : b === 0 ? -1 : a - b));
  }, [episodes]);

  // Al abrir: la temporada del episodio que toca; si no, la primera con algo en disco.
  const initial = next?.season ?? episodes.find((e) => e.fileId != null && e.season > 0)?.season ?? seasons[0] ?? 1;
  const [season, setSeason] = useState<number>(initial);
  useEffect(() => {
    if (!seasons.includes(season) && seasons.length) setSeason(seasons[0]);
  }, [seasons]);

  // El episodio que toca, a la vista.
  const nextRef = useRef<HTMLLIElement>(null);
  useEffect(() => {
    nextRef.current?.scrollIntoView({ block: "nearest" });
  }, []);

  const list = episodes.filter((e) => e.season === season);
  const onDisk = list.filter((e) => e.fileId != null);
  const seasonWatched = list.length > 0 && list.every((e) => e.watchedAt || (e.fileId == null && !aired(e)));
  const now = today();
  function aired(e: Episode) {
    return !e.airDate || e.airDate <= now;
  }

  const run = (action: () => Promise<unknown>) => void action().catch(onError);

  if (!episodes.length) return null;

  return (
    <section className="detail-section seasons">
      <div className="seasons-head">
        <div className="season-tabs" role="tablist">
          {seasons.map((s) => {
            const eps = episodes.filter((e) => e.season === s);
            const have = eps.filter((e) => e.fileId != null);
            const seen = have.filter((e) => e.watchedAt).length;
            return (
              <button
                key={s}
                role="tab"
                aria-selected={s === season}
                className={s === season ? "season-tab active" : "season-tab"}
                onClick={() => setSeason(s)}
              >
                {s === 0 ? t("series.specials") : t("series.season", { n: s })}
                {have.length > 0 && (
                  <small className={seen === have.length ? "done" : undefined}>
                    {seen}/{have.length}
                  </small>
                )}
              </button>
            );
          })}
        </div>
        <button className="btn small" onClick={() => run(() => api.setSeasonWatched(item.id, season, !seasonWatched))}>
          <CheckCheck size={16} />
          {seasonWatched ? t("series.unmarkSeason") : t("series.markSeason")}
        </button>
      </div>

      <ul className="episode-list">
        {list.map((e) => {
          const isNext = next != null && next.season === e.season && next.episode === e.episode;
          const watched = !!e.watchedAt;
          const playable = e.fileId != null;
          const still = cachedTmdbImage(e.stillUrl, "w300");
          const progress = isNext && item.position != null && item.duration ? item.position / item.duration : 0;
          const missing = playable ? null : aired(e) ? t("series.notOnDisk") : t("series.notAired");
          const date = parseDbDate(e.airDate);
          return (
            <li
              key={`${e.season}-${e.episode}`}
              ref={isNext ? nextRef : undefined}
              className={["episode", watched && "watched", isNext && "next", !playable && "missing"].filter(Boolean).join(" ")}
            >
              <button
                className="episode-still"
                disabled={!playable}
                onClick={() => e.fileId != null && void play(item.id, { fileId: e.fileId })}
                title={playable ? (live ? t("menu.goToPlayer") : t("series.playEpisode")) : (missing ?? undefined)}
              >
                {still ? <img src={still} alt="" loading="lazy" decoding="async" /> : <Tv size={26} strokeWidth={1.3} />}
                {playable && (
                  <span className="episode-play">
                    <Play size={18} fill="currentColor" strokeWidth={0} />
                  </span>
                )}
                {progress > 0.01 && (
                  <span className="progress">
                    <span style={{ width: `${Math.min(progress, 1) * 100}%` }} />
                  </span>
                )}
              </button>
              <div className="episode-info">
                <div className="episode-title">
                  <span className="episode-code">{episodeCode(e.season, e.episode)}</span>
                  <strong>{e.title ?? t("series.playEpisode")}</strong>
                  {isNext && <span className="episode-next">{t("series.next")}</span>}
                </div>
                <div className="episode-meta">
                  {date && <span>{formatDate(date)}</span>}
                  {e.runtime && <span>{formatRuntime(e.runtime)}</span>}
                  {e.size != null && <span>{formatSize(e.size)}</span>}
                  {missing && <span className="episode-missing">{missing}</span>}
                </div>
                {e.overview && <p className="episode-overview">{e.overview}</p>}
              </div>
              <div className="episode-actions">
                {e.path && (
                  <button className="icon-btn small" onClick={() => void revealItemInDir(e.path!)} title={t("detail.showInFolder")}>
                    <FolderOpen size={16} />
                  </button>
                )}
                {(playable || aired(e)) && (
                  <button
                    className={watched ? "episode-check on" : "episode-check"}
                    onClick={() => run(() => api.setEpisodeWatched(item.id, e.season, e.episode, !watched))}
                    title={watched ? t("series.unmarkEpisode") : t("series.markEpisode")}
                    aria-pressed={watched}
                  >
                    <Check size={15} strokeWidth={3} />
                  </button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {onDisk.length === 0 && list.length > 0 && <p className="hint">{t("series.notOnDisk")}</p>}
    </section>
  );
}
