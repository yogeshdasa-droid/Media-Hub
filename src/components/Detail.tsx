import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  Mic,
  ArrowRightLeft,
  Bookmark,
  BookmarkCheck,
  Captions,
  Check,
  Clapperboard,
  Copy,
  FolderOpen,
  Languages,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  SearchCheck,
  Star,
  Trash2,
  TriangleAlert,
  Unlink,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { deleteFile, deleteMovie, errorText, playLabel, transferFile, unmarkWatched } from "../actions";
import { api, cachedTmdbImage, episodeCode, fileUrl, parseDbDate, type Item, type ItemDetail } from "../api";
import { useNowPlaying, useWheelScrollX, usePrepareNext } from "../hooks";
import { useStore } from "../store";
import { podcastTitle, usePodcasts } from "../podcasts";
import {
  displayName,
  formatClock,
  formatDate,
  formatNumber,
  formatRemaining,
  formatRuntime,
  formatSize,
  heroTransition,
} from "../util";
import { ItemHistory } from "./History";
import { PosterImage } from "./PosterCard";
import { SeriesEpisodes } from "./SeriesEpisodes";
import { WatchProviders } from "./WatchProviders";
import { Recommendations } from "./Recommendations";
import { Stars } from "./Stars";

/** Un icono por cada tipo de subtítulo externo (SRT, ASS…); al pasar el ratón, sus nombres. */
function SubBadges({ paths }: { paths: string[] }) {
  const { t } = useTranslation();
  const byType = new Map<string, string[]>();
  for (const p of paths) {
    const name = p.split(/[\\/]/).pop() ?? p;
    const ext = (name.split(".").pop() ?? "").toUpperCase();
    byType.set(ext, [...(byType.get(ext) ?? []), name]);
  }
  if (!byType.size) return null;
  return (
    <span className="sub-badges" aria-label={t("detail.externalSubs")}>
      {[...byType].map(([ext, names]) => (
        <span key={ext} className="sub-badge" title={names.join("\n")}>
          <Captions size={13} />
          {ext}
          {names.length > 1 && <small>×{names.length}</small>}
        </span>
      ))}
    </span>
  );
}

export function Detail({ item }: { item: Item }) {
  const { t } = useTranslation();
  const [detail, setDetail] = useState<ItemDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const { openDialog, setTrailer } = useStore.getState();
  const allPodcasts = usePodcasts((s) => s.list);
  const podcasts = useMemo(() => allPodcasts.filter((p) => p.itemId === item.id), [allPodcasts, item.id]);

  // Se recarga con cada aviso de cambios (p. ej. tras actualizar la información o vincular una lista).
  const revision = useStore((s) => s.revision);
  useEffect(() => {
    let alive = true;
    api.getItem(item.id).then((d) => alive && setDetail(d), console.error);
    return () => {
      alive = false;
    };
  }, [item.id, revision]);

  // Cada ficha se abre por arriba, también al pasar de una a otra (desde las recomendaciones).
  const scrollRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
  }, [item.id]);

  usePrepareNext(item, 600);

  const close = () => {
    const card = document.querySelector<HTMLElement>(`[data-poster-id="${item.id}"]`);
    heroTransition(card, () => useStore.getState().select(null), true);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") return close();
      // P reproduce (o continúa), como en la rejilla.
      const s = useStore.getState();
      const typing = (e.target as HTMLElement).closest("input, textarea, select");
      if (e.key.toLowerCase() === "p" && !typing && !e.ctrlKey && !e.altKey && !s.dialog && !s.choice && !s.trailer) {
        if (item.fileCount > 0 && !live) play();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const run = async (action: () => Promise<unknown>) => {
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(errorText(String(e)));
    }
  };

  const refresh = async () => {
    setRefreshing(true);
    await run(() => api.refreshItem(item.id));
    setRefreshing(false);
  };

  const series = item.kind === "series";
  const identify = () =>
    openDialog({
      kind: "search",
      mode: "identify",
      itemId: item.id,
      mediaKind: item.kind,
      query: item.title,
      year: item.matched === 0 ? item.year : null,
    });

  const directors = detail?.people.filter((p) => p.role === "director") ?? [];
  const cast = detail?.people.filter((p) => p.role === "cast") ?? [];
  const castRef = useRef<HTMLDivElement>(null);
  useWheelScrollX(castRef, [cast.length > 0]);
  const backdrop = fileUrl(item.backdrop ?? item.frame);
  const released = parseDbDate(item.releaseDate);
  // Una serie está "vista" cuando lo está todo lo que tienes en disco.
  const watched = series ? item.episodeCount > 0 && item.watchedEpisodes >= item.episodeCount : item.watchCount > 0;
  const files = detail ? (series ? detail.files.filter((f) => f.episode == null) : detail.files) : [];
  const live = useNowPlaying(item.id);
  const position = live?.tracked ? live.position : item.position;
  const duration = live?.tracked ? live.duration : item.duration;
  const resumable = !live && item.position != null && item.duration != null;
  const play = (opts: { fileId?: number; fromStart?: boolean } = {}) => void run(() => api.playItem(item.id, opts));

  return (
    <div className="detail" role="dialog" aria-label={item.title}>
      <div className="detail-backdrop">
        {backdrop && <img key={backdrop} src={backdrop} alt="" />}
        <div className="detail-shade" />
      </div>
      <button className="detail-close icon-btn" onClick={close} title={t("common.close")}>
        <X size={20} />
      </button>

      <div className="detail-scroll" ref={scrollRef}>
        {item.matched === 0 && (
          <div className="detail-banner">
            <TriangleAlert size={18} />
            <span>{t(series ? "series.unmatched" : "detail.unmatched")}</span>
            <button className="btn small primary" onClick={identify}>
              {t("detail.identify")}
            </button>
          </div>
        )}

        <div className="detail-main">
          <div className="detail-poster">
            <PosterImage item={item} eager />
          </div>

          <div className="detail-info">
            <h1>{item.title}</h1>
            {item.originalTitle && item.originalTitle !== item.title && <div className="detail-original">{item.originalTitle}</div>}

            <div className="detail-meta">
              {item.year && <span>{item.year}</span>}
              {series && item.seasonCount != null && <span>{t("series.seasons", { count: item.seasonCount })}</span>}
              {item.runtime && <span>{formatRuntime(item.runtime)}</span>}
              {item.certification && <span className="cert">{item.certification}</span>}
              {item.genres.length > 0 && <span>{item.genres.join(", ")}</span>}
            </div>

            <div className="detail-ratings">
              {item.imdbRating != null && (
                <button
                  className="rating imdb"
                  onClick={() => item.imdbId && void openUrl(`https://www.imdb.com/title/${item.imdbId}/`)}
                  title="IMDb"
                >
                  <span className="rating-source">IMDb</span>
                  <Star size={14} fill="currentColor" strokeWidth={0} />
                  <strong>{formatNumber(item.imdbRating)}</strong>
                  {item.imdbVotes != null && <small>{new Intl.NumberFormat(undefined, { notation: "compact" }).format(item.imdbVotes)}</small>}
                </button>
              )}
              {item.tmdbRating != null && (
                <button className="rating tmdb" onClick={() => item.tmdbId && void openUrl(`https://www.themoviedb.org/${series ? "tv" : "movie"}/${item.tmdbId}`)} title="TMDb">
                  <span className="rating-source">TMDb</span>
                  <strong>{formatNumber(item.tmdbRating)}</strong>
                </button>
              )}
              {item.myRating != null && (
                <span className="rating mine">
                  <span className="rating-source">{t("rating.mine")}</span>
                  <Stars value={item.myRating} size={15} />
                </span>
              )}
            </div>

            {detail?.tagline && <p className="detail-tagline">{detail.tagline}</p>}
            {detail?.overview && <p className="detail-overview">{detail.overview}</p>}

            <div className="detail-actions">
              {item.fileCount > 0 && live && (
                <button
                  className="btn primary"
                  disabled={!live.window}
                  onClick={() => void api.focusPlayer(item.id)}
                  title={live.window ? t("playback.focus") : undefined}
                >
                  {live.paused ? <Pause size={18} fill="currentColor" strokeWidth={0} /> : <Play size={18} fill="currentColor" strokeWidth={0} />}
                  {t(live.paused ? "detail.pausedIn" : "detail.playingIn", { player: live.player })}
                </button>
              )}
              {item.fileCount > 0 && !live && (
                <button className="btn primary" onClick={() => play()}>
                  <Play size={18} fill="currentColor" strokeWidth={0} />
                  {playLabel(item)}
                </button>
              )}
              {item.fileCount > 0 && resumable && !series && (
                <button className="btn" onClick={() => play({ fromStart: true })}>
                  <RotateCcw size={18} />
                  {t("detail.fromStart")}
                </button>
              )}
              {detail?.trailerKey && (
                <button className="btn" onClick={() => setTrailer(detail.trailerKey)}>
                  <Clapperboard size={18} />
                  {t("detail.trailer")}
                </button>
              )}
              {podcasts.map((p) => (
                <button
                  key={p.id}
                  className="btn podcast-btn"
                  onClick={() => usePodcasts.getState().show(p.id)}
                  title={podcastTitle(p)}
                >
                  <Mic size={18} />
                  {t("podcasts.official")}
                  {p.episodes.some((e) => e.isNew && !e.watchedAt) && <span className="dot" />}
                </button>
              ))}
              <button
                className={watched ? "btn toggled" : "btn"}
                onClick={() => void run(() => (watched ? unmarkWatched(item.id, item.watchCount) : api.setWatched(item.id, true)))}
              >
                <Check size={18} />
                {series ? (watched ? t("series.allWatched") : t("series.markAll")) : watched ? t("detail.watched") : t("detail.markWatched")}
              </button>
              <button className={item.watchlist ? "btn toggled" : "btn"} onClick={() => void run(() => api.setWatchlist(item.id, !item.watchlist))}>
                {item.watchlist ? <BookmarkCheck size={18} /> : <Bookmark size={18} />}
                {item.watchlist ? t("detail.inPending") : t("detail.addPending")}
              </button>
              <div className="detail-secondary">
                <button className="icon-btn" onClick={identify} title={t("detail.fixMatch")}>
                  <SearchCheck size={19} />
                </button>
                {item.tmdbId && (
                  <button className="icon-btn" onClick={() => void refresh()} disabled={refreshing} title={t("detail.refresh")}>
                    <RefreshCw size={18} className={refreshing ? "spin" : undefined} />
                  </button>
                )}
                {item.fileCount > 0 && (
                  <button
                    className="icon-btn danger"
                    onClick={() => void run(async () => (await deleteMovie(item)) && close())}
                    title={t(series ? "series.deleteSeries" : "detail.deleteMovieHint")}
                  >
                    <Trash2 size={18} />
                  </button>
                )}
              </div>
            </div>
            {error && <div className="detail-error">{error}</div>}

            {series && item.episodeCount > 0 && (
              <div className="detail-progress">
                <span className="detail-progress-bar">
                  <span style={{ width: `${Math.min(1, item.watchedEpisodes / item.episodeCount) * 100}%` }} />
                </span>
                <span className="detail-progress-text">
                  {t("series.progress", { watched: item.watchedEpisodes, total: item.episodeCount })}
                  {item.episodeCount > item.watchedEpisodes &&
                    ` · ${t("series.episodesLeft", { count: item.episodeCount - item.watchedEpisodes })}`}
                </span>
              </div>
            )}

            {item.fileCount > 0 && position != null && duration && (!series || live || item.nextEpisode) ? (
              <div className="detail-progress">
                <span className="detail-progress-bar">
                  <span style={{ width: `${Math.min(1, position / duration) * 100}%` }} />
                </span>
                <span className="detail-progress-text">
                  {t("detail.progress", { position: formatClock(position), duration: formatClock(duration) })}
                  {" · "}
                  {live?.watched ? t("playback.watched") : t("detail.remaining", { time: formatRemaining(position, duration) })}
                </span>
                {resumable && (
                  <button className="icon-btn small" onClick={() => void run(() => api.clearProgress(item.id))} title={t("detail.forget")}>
                    <X size={14} />
                  </button>
                )}
              </div>
            ) : null}

            <dl className={series ? "detail-facts two" : "detail-facts"}>
              {directors.length > 0 && (
                <>
                  <dt>{t(series ? "series.creator" : "detail.director", { count: directors.length })}</dt>
                  <dd>
                    {directors.map((d, i) => (
                      <span key={d.id}>
                        {i > 0 && ", "}
                        <button className="link-btn inline person-link" onClick={() => openDialog({ kind: "person", personId: d.id })}>
                          {d.name}
                        </button>
                      </span>
                    ))}
                  </dd>
                </>
              )}
              {released && (
                <>
                  <dt>{t(series ? "series.firstAired" : "detail.released")}</dt>
                  <dd>{formatDate(released, { dateStyle: "long" })}</dd>
                </>
              )}
              {series && item.status && (
                <>
                  <dt>{t("series.status")}</dt>
                  <dd>{t(`series.status_${item.status}`, { defaultValue: item.status })}</dd>
                </>
              )}
              {series && item.nextAir && (
                <>
                  <dt>{t("series.nextAir")}</dt>
                  <dd>
                    {episodeCode(item.nextAir.season, item.nextAir.episode)} · {formatDate(parseDbDate(item.nextAir.airDate))}
                  </dd>
                </>
              )}
              {item.countries.length > 0 && (
                <>
                  <dt>{t("detail.countries")}</dt>
                  <dd>{item.countries.map((c) => displayName(c, "region")).join(", ")}</dd>
                </>
              )}
              {item.languages.length > 0 && (
                <>
                  <dt>{t("detail.languages")}</dt>
                  <dd>{item.languages.map((c) => displayName(c, "language")).join(", ")}</dd>
                </>
              )}
              {item.lastWatched && !series && (
                <>
                  <dt>{t("detail.lastWatched")}</dt>
                  <dd>
                    {formatDate(parseDbDate(item.lastWatched))}
                    {item.watchCount > 1 && ` · ${t("detail.timesWatched", { count: item.watchCount })}`}
                  </dd>
                </>
              )}
            </dl>
          </div>
        </div>

        {/* Los episodios, lo primero: es a lo que se entra en una serie. */}
        {series && detail && <SeriesEpisodes item={item} episodes={detail.episodes} onError={(e) => setError(errorText(String(e)))} />}

        {cast.length > 0 && (
          <section className="detail-section">
            <h3>{t("detail.cast")}</h3>
            <div className="cast-row" ref={castRef}>
              {cast.map((p) => (
                <button key={p.id} className="cast-card" onClick={() => openDialog({ kind: "person", personId: p.id })}>
                  <div className="cast-photo">
                    {p.profileUrl ? <img src={cachedTmdbImage(p.profileUrl)!} alt="" loading="lazy" /> : <span>{p.name[0]}</span>}
                  </div>
                  <strong>{p.name}</strong>
                  {p.character && <small>{p.character}</small>}
                </button>
              ))}
            </div>
          </section>
        )}

        <WatchProviders item={item} />

        {detail && files.length > 0 && (
          <section className="detail-section">
            <h3>{t(series ? "series.extras" : "detail.files")}</h3>
            <ul className="file-list">
              {files.map((f) => (
                <li key={f.id}>
                  <button className="file-path" onClick={() => void revealItemInDir(f.path)} title={f.path}>
                    <span className="file-name">{f.path.split(/[\\/]/).pop()}</span>
                    <span className="file-dir">{f.path.replace(/[\\/][^\\/]*$/, "")}</span>
                  </button>
                  <SubBadges paths={f.subs} />
                  <span className="file-meta">{formatSize(f.size)}</span>
                  <div className="file-actions">
                    {(series || detail.files.length > 1) && (
                      <button className="icon-btn small" onClick={() => play({ fileId: f.id })} disabled={!!live} title={t("detail.playFile")}>
                        <Play size={15} />
                      </button>
                    )}
                    {detail.files.length > 1 && !series && (
                      <button
                        className="icon-btn small"
                        onClick={() =>
                          openDialog({
                            kind: "search",
                            mode: "identify",
                            itemId: item.id,
                            fileId: f.id,
                            query: (f.path.split(/[\\/]/).pop() ?? "").replace(/\.[^.]+$/, ""),
                          })
                        }
                        title={t("detail.otherMovie")}
                      >
                        <Unlink size={16} />
                      </button>
                    )}
                    <button className="icon-btn small" onClick={() => void revealItemInDir(f.path)} title={t("detail.showInFolder")}>
                      <FolderOpen size={16} />
                    </button>
                    <button
                      className="icon-btn small"
                      onClick={() => openDialog({ kind: "subtitles", fileId: f.id, title: f.path.split(/[\\/]/).pop() ?? item.title })}
                      title={t("subs.title")}
                    >
                      <Languages size={16} />
                    </button>
                    <button className="icon-btn small" onClick={() => void transferFile(f.id, f.path, "copy")} title={t("detail.copyTo")}>
                      <Copy size={16} />
                    </button>
                    <button className="icon-btn small" onClick={() => void transferFile(f.id, f.path, "move")} title={t("detail.moveTo")}>
                      <ArrowRightLeft size={16} />
                    </button>
                    <button className="icon-btn small danger" onClick={() => void run(() => deleteFile(f.id, f.path))} title={t("detail.delete")}>
                      <Trash2 size={16} />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          </section>
        )}

        {!series && <ItemHistory item={item} />}

        <Recommendations item={item} />
      </div>
    </div>
  );
}
