import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { Check, CheckCheck, FolderOpen, Languages, ListVideo, Loader2, Play, Search, Tv, TvMinimalPlay, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { play } from "../actions";
import { api, cachedTmdbImage, episodeCode, parseDbDate, type Episode, type Item } from "../api";
import { useNowPlaying } from "../hooks";
import { useStore } from "../store";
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

  const [onlyMissing, setOnlyMissing] = useState(false);
  const [linking, setLinking] = useState(false);
  const [playlistUrl, setPlaylistUrl] = useState("");
  const [linkBusy, setLinkBusy] = useState(false);
  const [linkInfo, setLinkInfo] = useState<string | null>(null);
  const { setTrailer, openDialog } = useStore.getState();

  const seasonAll = episodes.filter((e) => e.season === season);
  const isMissing = (e: Episode) => e.fileId == null && (!e.airDate || e.airDate <= today());
  const missingHere = seasonAll.filter(isMissing).length;
  const list = onlyMissing && missingHere > 0 ? seasonAll.filter(isMissing) : seasonAll;
  const hasLinks = seasonAll.some((e) => e.youtube);

  const link = async () => {
    setLinkBusy(true);
    setLinkInfo(null);
    try {
      const n = await api.linkPlaylist(item.id, season, playlistUrl);
      setLinkInfo(t("series.linked", { count: n }));
      setLinking(false);
      setPlaylistUrl("");
    } catch (e) {
      onError(e);
    } finally {
      setLinkBusy(false);
    }
  };
  const ytSearch = (e: Episode) =>
    void openUrl(
      `https://www.youtube.com/results?search_query=${encodeURIComponent(`${item.originalTitle ?? item.title} ${episodeCode(e.season, e.episode)} ${e.title ?? ""}`.trim())}`,
    );

  const onDisk = list.filter((e) => e.fileId != null);
  const now = today();
  const aired = (e: Episode) => !e.airDate || e.airDate <= now;
  const seasonWatched = seasonAll.length > 0 && seasonAll.every((e) => e.watchedAt || (e.fileId == null && !aired(e)));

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
        <div className="seasons-actions">
          {missingHere > 0 && (
            <button className={onlyMissing ? "btn small active" : "btn small"} onClick={() => setOnlyMissing(!onlyMissing)}>
              {t("series.missingCount", { count: missingHere })}
            </button>
          )}
          {hasLinks ? (
            <button
              className="btn small"
              onClick={() => run(() => api.unlinkPlaylist(item.id, season))}
              title={t("series.unlinkPlaylist")}
            >
              <X size={16} />
              YouTube
            </button>
          ) : (
            <button className="btn small" onClick={() => setLinking(!linking)} title={t("series.linkPlaylistHint")}>
              <ListVideo size={16} />
              {t("series.linkPlaylist")}
            </button>
          )}
          <button className="btn small" onClick={() => run(() => api.setSeasonWatched(item.id, season, !seasonWatched))}>
            <CheckCheck size={16} />
            {seasonWatched ? t("series.unmarkSeason") : t("series.markSeason")}
          </button>
        </div>
      </div>
      {linking && (
        <div className="input-row playlist-row">
          <input
            autoFocus
            value={playlistUrl}
            onChange={(e) => setPlaylistUrl(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && playlistUrl.trim()) void link();
              if (e.key === "Escape") setLinking(false);
            }}
            placeholder="https://www.youtube.com/playlist?list=…"
            spellCheck={false}
          />
          <button className="btn" onClick={() => void link()} disabled={linkBusy || !playlistUrl.trim()}>
            {linkBusy ? <Loader2 size={16} className="spin" /> : <ListVideo size={16} />}
            {t("series.link")}
          </button>
        </div>
      )}
      {linkInfo && <p className="hint ok">{linkInfo}</p>}

      <ul className="episode-list">
        {list.map((e) => {
          const isNext = next != null && next.season === e.season && next.episode === e.episode;
          const watched = !!e.watchedAt;
          const playable = e.fileId != null;
          const yt = !playable ? e.youtube : null;
          const still = cachedTmdbImage(e.stillUrl, "w300");
          const progress = isNext && item.position != null && item.duration ? item.position / item.duration : 0;
          const missing = playable ? null : yt ? t("series.onYoutube") : aired(e) ? t("series.notOnDisk") : t("series.notAired");
          const date = parseDbDate(e.airDate);
          return (
            <li
              key={`${e.season}-${e.episode}`}
              ref={isNext ? nextRef : undefined}
              className={["episode", watched && "watched", isNext && "next", !playable && "missing"].filter(Boolean).join(" ")}
            >
              <button
                className="episode-still"
                disabled={!playable && !yt}
                onClick={() => (e.fileId != null ? void play(item.id, { fileId: e.fileId }) : yt && setTrailer(yt))}
                title={playable ? (live ? t("menu.goToPlayer") : t("series.playEpisode")) : yt ? t("series.playYoutube") : (missing ?? undefined)}
              >
                {still ? <img src={still} alt="" loading="lazy" decoding="async" /> : <Tv size={26} strokeWidth={1.3} />}
                {yt && (
                  <span className="episode-play yt">
                    <TvMinimalPlay size={18} />
                  </span>
                )}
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
                {!playable && !yt && aired(e) && (
                  <button className="icon-btn small" onClick={() => ytSearch(e)} title={t("series.searchYoutube")}>
                    <Search size={16} />
                  </button>
                )}
                {e.fileId != null && (
                  <button
                    className="icon-btn small"
                    onClick={() =>
                      openDialog({
                        kind: "subtitles",
                        fileId: e.fileId!,
                        title: `${item.title} · ${episodeCode(e.season, e.episode)}${e.title ? ` · ${e.title}` : ""}`,
                      })
                    }
                    title={t("subs.title")}
                  >
                    <Languages size={16} />
                  </button>
                )}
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
      {onDisk.length === 0 && list.length > 0 && !hasLinks && <p className="hint">{t("series.notOnDisk")}</p>}
    </section>
  );
}
