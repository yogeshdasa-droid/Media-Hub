import { Info, Pause, Play } from "lucide-react";
import { useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { movieMenu, openMenu, play, playLabel } from "../actions";
import { api, episodeCode, fileUrl, parseDbDate, type Item } from "../api";
import type { Page } from "../filters";
import { useBecause, useContinueItems, useHomeHero, useNowPlaying, usePrepareNext, type Because } from "../hooks";
import { episodeTitle, nextEpisode, podcastTitle, thumb, usePodcasts } from "../podcasts";
import { useStore } from "../store";
import { airsIn, daysUntil, formatDate, formatNumber, formatRemaining, formatRuntime, hueOf } from "../util";
import { ContinueCard, useContinueWidth } from "./ContinueRow";
import { PosterCard, useCardDisplay } from "./PosterCard";
import { RecCard } from "./Recommendations";
import { ScrollRow } from "./ScrollRow";

/** Cuántas tarjetas por fila: Inicio es para elegir rápido; el resto está en su página. */
const ROW_MAX = 18;

/** Lo primero que se ve: por lo que vas, a lo grande y a un clic de seguir. */
function Hero({ item }: { item: Item }) {
  const { t } = useTranslation();
  const live = useNowPlaying(item.id);
  const next = item.kind === "series" ? item.nextEpisode : null;
  const position = live?.position ?? item.position;
  const duration = live?.duration ?? item.duration;
  const started = position != null && !!duration;
  const inProgress = started || (item.kind === "series" && item.watchedEpisodes > 0);
  const progress = started ? Math.min(1, position / duration) : item.episodeCount ? item.watchedEpisodes / item.episodeCount : 0;
  const image = fileUrl(item.backdrop ?? item.frame);
  const meta = [
    item.year,
    item.kind === "series" ? item.seasonCount && t("series.seasons", { count: item.seasonCount }) : formatRuntime(item.runtime),
    item.genres.slice(0, 2).join(", "),
    item.imdbRating != null && `IMDb ${formatNumber(item.imdbRating)}`,
  ].filter(Boolean);
  return (
    <section className="hero" aria-label={item.title} onContextMenu={(e) => openMenu(e, movieMenu(item))}>
      {image ? <img key={image} src={image} alt="" /> : <div className="poster-fallback" style={{ ["--hue" as string]: hueOf(item.title) }} />}
      <div className="hero-shade" />
      <div className="hero-text">
        <span className="hero-eyebrow">{live ? t("continue.playingNow") : t(inProgress ? "continue.title" : "home.newest")}</span>
        <h1>{item.title}</h1>
        {next && (
          <p className="hero-episode">
            {episodeCode(next.season, next.episode)}
            {next.title && ` · ${next.title}`}
          </p>
        )}
        <p className="hero-meta">{meta.join(" · ")}</p>
        {inProgress && (
          <div className="hero-progress">
            <span className="detail-progress-bar">
              <span style={{ width: `${progress * 100}%` }} />
            </span>
            <small>
              {started
                ? t("continue.remaining", { time: formatRemaining(position, duration) })
                : t("series.progress", { watched: item.watchedEpisodes, total: item.episodeCount })}
            </small>
          </div>
        )}
        <div className="hero-actions">
          <button className="btn primary" onClick={() => (live?.window ? void api.focusPlayer(item.id) : void play(item.id))}>
            {live?.paused ? <Pause size={18} fill="currentColor" strokeWidth={0} /> : <Play size={18} fill="currentColor" strokeWidth={0} />}
            {live ? t("menu.goToPlayer") : playLabel(item)}
          </button>
          <button className="btn" onClick={() => useStore.getState().select(item.id)}>
            <Info size={18} />
            {t("home.details")}
          </button>
        </div>
      </div>
    </section>
  );
}

/** Tarjeta apaisada: una imagen con título, una línea debajo y, si hace falta, una etiqueta. */
function WideCard(p: { image: string | null; title: string; subtitle: string; badge?: string; soon?: boolean; progress?: number; onClick: () => void }) {
  return (
    <div className="continue-card">
      <button className="continue-open" onClick={p.onClick}>
        {p.image ? (
          <img src={p.image} alt="" loading="lazy" decoding="async" className="loaded" />
        ) : (
          <div className="poster-fallback" style={{ ["--hue" as string]: hueOf(p.title) }} />
        )}
        <span className="continue-shade" />
        {p.badge && <span className={p.soon ? "wide-badge soon" : "wide-badge"}>{p.badge}</span>}
        <span className="continue-text">
          <strong>{p.title}</strong>
          <small>{p.subtitle}</small>
        </span>
        {!!p.progress && (
          <span className="progress">
            <span style={{ width: `${Math.min(1, p.progress) * 100}%` }} />
          </span>
        )}
      </button>
    </div>
  );
}

function SeeAll({ page, children }: { page: Page; children: ReactNode }) {
  return (
    <button className="link-btn" onClick={() => useStore.getState().setPage(page)}>
      {children}
    </button>
  );
}

/** Ancho de las tarjetas con póster: algo menor que en la rejilla. */
const usePosterWidth = () => useStore((s) => Math.round(Math.max(120, Math.min(210, s.gridSize * 0.9))));

function PosterRow({ title, items, page }: { title: string; items: Item[]; page?: Page }) {
  const { t } = useTranslation();
  const chosen = useCardDisplay();
  // Tarjetas más estrechas que en la rejilla: sin duración ni temporadas, para que quepa el título.
  const display = useMemo(() => ({ ...chosen, runtime: false, seasons: false }), [chosen]);
  const width = usePosterWidth();
  if (!items.length) return null;
  return (
    <ScrollRow
      title={title}
      cardWidth={width}
      action={page && <SeeAll page={page}>{t("home.seeAll")}</SeeAll>}
    >
      {items.map((i) => (
        <PosterCard key={i.id} item={i} display={display} />
      ))}
    </ScrollRow>
  );
}

/** "Porque viste…": recomendaciones de TMDb a partir de algo que has visto hace poco. */
function BecauseRow({ row }: { row: Because | undefined }) {
  const { t } = useTranslation();
  const width = usePosterWidth();
  if (!row) return null;
  return (
    <ScrollRow title={t("home.because", { title: row.seed.title })} cardWidth={width}>
      {row.list.slice(0, ROW_MAX).map((r) => (
        <RecCard key={r.id} rec={r} />
      ))}
    </ScrollRow>
  );
}

function PodcastRow() {
  const { t } = useTranslation();
  const items = useStore((s) => s.items);
  const list = usePodcasts((s) => s.list);
  const width = useContinueWidth();
  const cards = useMemo(() => {
    const itemOf = new Map(items.map((i) => [i.id, i]));
    return list
      .flatMap((podcast) => {
        const episode = nextEpisode(podcast);
        if (!episode) return [];
        // Primero lo empezado, luego los que tienen episodios nuevos y luego el resto.
        const order = episode.progress > 0 ? 0 : podcast.episodes.some((e) => e.isNew && !e.watchedAt) ? 1 : 2;
        return [{ podcast, episode, order, item: podcast.itemId == null ? null : (itemOf.get(podcast.itemId) ?? null) }];
      })
      .sort((a, b) => a.order - b.order)
      .slice(0, ROW_MAX);
  }, [items, list]);
  if (!cards.length) return null;
  return (
    <ScrollRow title={t("home.podcasts")} cardWidth={width} action={<SeeAll page="podcasts">{t("home.seeAll")}</SeeAll>}>
      {cards.map(({ podcast, episode, item }) => (
        <WideCard
          key={podcast.id}
          image={thumb(episode.videoId, "hq")}
          title={episodeTitle(episode, podcast, item)}
          subtitle={podcastTitle(podcast)}
          badge={episode.isNew ? t("podcasts.new") : undefined}
          soon
          progress={episode.duration ? episode.progress / episode.duration : 0}
          onClick={() => usePodcasts.getState().play(podcast.id, episode)}
        />
      ))}
    </ScrollRow>
  );
}

/** Página de inicio: por dónde vas, lo nuevo y lo que viene, de películas, series y podcasts a la vez. */
export function Home() {
  const { t } = useTranslation();
  const items = useStore((s) => s.items);
  const hero = useHomeHero();
  const continueItems = useContinueItems();
  const width = useContinueWidth();
  const because = useBecause();
  // Con calma: al arrancar, lo primero es pintar.
  usePrepareNext(hero, 3000);

  const rows = useMemo(() => {
    const onDisk = items.filter((i) => i.fileCount > 0);
    const top = (list: Item[], key: (i: Item) => number | string | null) =>
      [...list]
        .sort((a, b) => {
          const [x, y] = [key(a) ?? "", key(b) ?? ""];
          return x === y ? 0 : x > y ? -1 : 1;
        })
        .slice(0, ROW_MAX);
    const rating = (i: Item) => i.imdbRating ?? i.tmdbRating ?? 0;
    return {
      recent: top(onDisk, (i) => i.addedAt),
      upcoming: items.filter((i) => i.nextAir).sort((a, b) => a.nextAir!.airDate.localeCompare(b.nextAir!.airDate)).slice(0, ROW_MAX),
      newShows: top(onDisk.filter((i) => i.kind === "series" && i.watchedEpisodes === 0 && i.position == null), rating),
      unwatched: top(onDisk.filter((i) => i.kind === "movie" && i.watchCount === 0 && i.position == null), rating),
      pending: top(items.filter((i) => i.watchlist && i.fileCount === 0), (i) => i.addedAt),
    };
  }, [items]);

  // La primera ya está arriba, a lo grande.
  const rest = continueItems.filter((i) => i !== hero);

  return (
    <div className="home">
      {hero ? <Hero item={hero} /> : <p className="empty">{t("home.empty")}</p>}
      {rest.length > 0 && (
        <ScrollRow title={t("continue.title")} cardWidth={width}>
          {rest.map((i) => (
            <ContinueCard key={i.id} item={i} />
          ))}
        </ScrollRow>
      )}
      <PosterRow title={t("home.recent")} items={rows.recent} />
      {rows.upcoming.length > 0 && (
        <ScrollRow title={t("calendar.upcoming")} cardWidth={width} action={<SeeAll page="calendar">{t("home.seeCalendar")}</SeeAll>}>
          {rows.upcoming.map((i) => {
            const air = i.nextAir!;
            const days = daysUntil(air.airDate);
            return (
              <WideCard
                key={i.id}
                image={fileUrl(i.backdrop) ?? fileUrl(i.poster)}
                title={i.title}
                subtitle={`${episodeCode(air.season, air.episode)}${air.title ? ` · ${air.title}` : ""}`}
                badge={days <= 30 ? airsIn(days) : formatDate(parseDbDate(air.airDate))}
                soon={days <= 7}
                onClick={() => useStore.getState().select(i.id)}
              />
            );
          })}
        </ScrollRow>
      )}
      <BecauseRow row={because[0]} />
      <PosterRow title={t("home.newShows")} items={rows.newShows} page="series" />
      <PosterRow title={t("home.unwatched")} items={rows.unwatched} page="library" />
      <BecauseRow row={because[1]} />
      <PodcastRow />
      <PosterRow title={t("nav.pending")} items={rows.pending} page="pending" />
    </div>
  );
}
