import { openUrl } from "@tauri-apps/plugin-opener";
import {
  ArrowLeft,
  Search,
  AlertTriangle,
  Check,
  CheckCheck,
  ExternalLink,
  Link2,
  ListVideo,
  Loader2,
  Mic,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Trash2,
  Tv,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { askChoice, errorText } from "../actions";
import { api, episodeCode, fileUrl, type Channel, type ChannelList, type Episode, type Item, type Podcast, type PodcastEpisode } from "../api";
import {
  episodeTitle,
  formatClock,
  formatLength,
  nextEpisode,
  podcastTitle,
  seriesEpisodeOf,
  thumb,
  usePodcasts,
} from "../podcasts";
import { useStore } from "../store";
import { formatDate } from "../util";

/** Sección Podcasts: los podcasts que acompañan a tus series y películas. */
export function Podcasts() {
  const { t } = useTranslation();
  const list = usePodcasts((s) => s.list);
  const channels = usePodcasts((s) => s.channels);
  const selectedId = usePodcasts((s) => s.selectedId);
  const channelId = usePodcasts((s) => s.channelId);
  const items = useStore((s) => s.items);
  const [refreshing, setRefreshing] = useState(false);
  const [adding, setAdding] = useState(false);
  const [info, setInfo] = useState<string | null>(null);
  const selected = list.find((p) => p.id === selectedId) ?? null;
  const channel = channels.find((c) => c.id === channelId) ?? null;
  const loose = list.filter((p) => p.channelId == null);
  const itemOf = (p: Podcast) => (p.itemId == null ? null : (items.find((i) => i.id === p.itemId) ?? null));

  const refresh = async () => {
    setRefreshing(true);
    setInfo(null);
    try {
      const n = await api.refreshPodcasts(true);
      await usePodcasts.getState().load();
      setInfo(n ? t("podcasts.newFound", { count: n }) : t("podcasts.upToDate"));
    } catch (e) {
      setInfo(errorText(String(e)));
    } finally {
      setRefreshing(false);
    }
  };

  if (!list.length && !channels.length) {
    return (
      <div className="podcasts-empty">
        <motion.div className="pod-welcome" initial={{ opacity: 0, y: 16 }} animate={{ opacity: 1, y: 0 }}>
          <div className="pod-welcome-icon">
            <Mic size={34} />
          </div>
          <h2>{t("podcasts.emptyTitle")}</h2>
          <p>{t("podcasts.emptyText")}</p>
          <AddPodcast autoFocus />
          <p className="hint small">{t("podcasts.emptyHint")}</p>
        </motion.div>
      </div>
    );
  }

  return (
    <div className="podcasts">
      <aside className="pod-side">
        <div className="pod-side-head">
          <h2>
            <Mic size={18} /> {t("podcasts.title")}
          </h2>
          <button className="icon-btn small" onClick={() => void refresh()} disabled={refreshing} title={t("podcasts.refreshAll")}>
            <RefreshCw size={15} className={refreshing ? "spin" : undefined} />
          </button>
          <button className={adding ? "icon-btn small active" : "icon-btn small"} onClick={() => setAdding(!adding)} title={t("podcasts.add")}>
            <Plus size={17} />
          </button>
        </div>
        <AnimatePresence initial={false}>
          {adding && (
            <motion.div
              className="pod-side-add"
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: "auto", opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
            >
              <AddPodcast autoFocus compact onDone={() => setAdding(false)} />
            </motion.div>
          )}
        </AnimatePresence>
        {info && <p className="hint small pod-side-info">{info}</p>}
        <div className="pod-list">
          {channels.length > 0 && (
            <>
              <h3 className="pod-list-head">{t("podcasts.channels")}</h3>
              <ul>
                {channels.map((c) => (
                  <ChannelCard key={c.id} channel={c} active={c.id === channelId} podcasts={list} />
                ))}
              </ul>
              {loose.length > 0 && <h3 className="pod-list-head">{t("podcasts.title")}</h3>}
            </>
          )}
          <ul>
            {loose.map((p) => (
              <PodcastCard key={p.id} podcast={p} item={itemOf(p)} active={p.id === selectedId} />
            ))}
          </ul>
        </div>
      </aside>
      <section className="pod-main">
        <AnimatePresence mode="wait">
          {selected ? (
            <PodcastView key={selected.id} podcast={selected} item={itemOf(selected)} items={items} channel={channel} />
          ) : channel ? (
            <ChannelView key={`c${channel.id}`} channel={channel} podcasts={list} />
          ) : null}
        </AnimatePresence>
      </section>
    </div>
  );
}

const isChannelUrl = (url: string) => /(^\s*@[\w.-]+)|youtube\.com\/(@|channel\/|c\/|user\/)/i.test(url);

function AddPodcast({ autoFocus, compact, onDone }: { autoFocus?: boolean; compact?: boolean; onDone?: () => void }) {
  const { t } = useTranslation();
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const add = async () => {
    if (!url.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      if (/[?&]list=/.test(url) || !isChannelUrl(url)) {
        const id = await api.addPodcast(url.trim());
        await usePodcasts.getState().load();
        usePodcasts.getState().select(id);
      } else {
        const id = await api.addChannel(url.trim());
        await usePodcasts.getState().load();
        usePodcasts.getState().selectChannel(id);
      }
      setUrl("");
      onDone?.();
    } catch (e) {
      setError(errorText(String(e)));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className={compact ? "pod-add compact" : "pod-add"}>
      <div className="pod-add-row">
        <ListVideo size={17} />
        <input
          autoFocus={autoFocus}
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") void add();
            if (e.key === "Escape") onDone?.();
          }}
          placeholder={t("podcasts.placeholder")}
          spellCheck={false}
        />
        <button className="btn primary small" onClick={() => void add()} disabled={busy || !url.trim()}>
          {busy ? <Loader2 size={15} className="spin" /> : <Plus size={15} />}
          {t("podcasts.addShort")}
        </button>
      </div>
      {error && <p className="hint error">{error}</p>}
    </div>
  );
}

function Cover({ podcast, className }: { podcast: Podcast; className: string }) {
  const fallback = podcast.episodes[0] ? thumb(podcast.episodes[0].videoId, "hq") : null;
  const [src, setSrc] = useState(podcast.cover ?? fallback);
  useEffect(() => setSrc(podcast.cover ?? fallback), [podcast.cover, fallback]);
  return src ? (
    <img className={className} src={src} alt="" loading="lazy" onError={() => src !== fallback && setSrc(fallback)} />
  ) : (
    <span className={`${className} placeholder`}>
      <Mic size={20} />
    </span>
  );
}

function PodcastCard({ podcast, item, active }: { podcast: Podcast; item: Item | null; active: boolean }) {
  const { t } = useTranslation();
  const watched = podcast.episodes.filter((e) => e.watchedAt).length;
  const fresh = podcast.episodes.filter((e) => e.isNew && !e.watchedAt).length;
  const total = podcast.episodes.length;
  const playing = usePodcasts((s) => s.playing?.podcastId === podcast.id);
  return (
    <li>
      <button className={active ? "pod-card active" : "pod-card"} onClick={() => usePodcasts.getState().select(podcast.id)}>
        <Cover podcast={podcast} className="pod-card-cover" />
        <span className="pod-card-text">
          <strong>{podcastTitle(podcast)}</strong>
          <small>{item ? item.title : (podcast.author ?? "YouTube")}</small>
          <span className="pod-card-progress">
            <span style={{ width: `${total ? (watched / total) * 100 : 0}%` }} />
          </span>
        </span>
        <span className="pod-card-side">
          {playing ? <Equalizer /> : fresh > 0 ? <span className="pod-new">{fresh}</span> : <small>{t("podcasts.count", { watched, total })}</small>}
        </span>
      </button>
    </li>
  );
}

function Equalizer() {
  return (
    <span className="pod-eq" aria-hidden>
      <i />
      <i />
      <i />
    </span>
  );
}

function PodcastView({ podcast, item, items, channel }: { podcast: Podcast; item: Item | null; items: Item[]; channel: Channel | null }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [moreText, setMoreText] = useState(false);
  const [linking, setLinking] = useState(false);
  const [seriesEpisodes, setSeriesEpisodes] = useState<Episode[] | null>(null);
  const playing = usePodcasts((s) => s.playing);
  const { play, load } = usePodcasts.getState();

  // Para avisar de spoilers: qué episodios de la serie has visto ya.
  useEffect(() => {
    setSeriesEpisodes(null);
    if (item?.kind !== "series") return;
    let alive = true;
    api.getItem(item.id).then((d) => alive && setSeriesEpisodes(d.episodes), console.error);
    return () => {
      alive = false;
    };
  }, [item?.id, item?.kind]);

  const run = async (key: string, action: () => Promise<unknown>) => {
    setBusy(key);
    setError(null);
    try {
      await action();
      await load();
    } catch (e) {
      setError(errorText(String(e)));
    } finally {
      setBusy(null);
    }
  };

  const total = podcast.episodes.reduce((n, e) => n + (e.duration ?? 0), 0);
  const watched = podcast.episodes.filter((e) => e.watchedAt).length;
  const allWatched = podcast.episodes.length > 0 && watched === podcast.episodes.length;
  const next = nextEpisode(podcast);
  const backdrop = item ? fileUrl(item.backdrop) : null;
  const linkable = useMemo(
    () => [...items].filter((i) => i.kind === "series" || i.fileCount > 0 || i.watchCount > 0).sort((a, b) => a.title.localeCompare(b.title)),
    [items],
  );

  const remove = async () => {
    const ok = await askChoice({
      title: t("podcasts.removeTitle"),
      message: t("podcasts.removeText", { title: podcastTitle(podcast) }),
      options: [
        { value: "no", label: t("common.cancel") },
        { value: "yes", label: t("podcasts.remove"), kind: "danger" },
      ],
    });
    if (ok !== "yes") return;
    if (usePodcasts.getState().playing?.podcastId === podcast.id) usePodcasts.getState().stop();
    await run("remove", () => api.removePodcast(podcast.id));
  };

  const nextLabel = !next
    ? t("podcasts.playAgain")
    : next.progress > 0
      ? t("podcasts.continue", { n: next.position + 1 })
      : watched > 0
        ? t("podcasts.playEp", { n: next.position + 1 })
        : t("podcasts.start");

  return (
    <motion.div className="pod-view" initial={{ opacity: 0, y: 10 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -6 }} transition={{ duration: 0.22 }}>
      {channel && (
        <button className="pod-back" onClick={() => usePodcasts.getState().selectChannel(channel.id)}>
          <ArrowLeft size={16} />
          {channel.avatar && <img src={channel.avatar} alt="" />}
          {t("podcasts.backTo", { name: channel.title })}
        </button>
      )}
      <header className={channel ? "pod-hero with-back" : "pod-hero"}>
        <div className="pod-hero-bg">
          {backdrop ? <img src={backdrop} alt="" /> : podcast.cover ? <img className="blur" src={podcast.cover} alt="" /> : null}
        </div>
        <Cover podcast={podcast} className="pod-hero-cover" />
        <div className="pod-hero-text">
          <span className="pod-eyebrow">
            <Mic size={13} /> {t("podcasts.eyebrow")}
            {podcast.author ? ` · ${podcast.author}` : ""}
          </span>
          <h1>{podcastTitle(podcast)}</h1>
          <div className="pod-meta">
            <span>{t("podcasts.episodes", { count: podcast.episodes.length })}</span>
            {total > 0 && <span>{formatLength(total)}</span>}
            <span>{t("podcasts.count", { watched, total: podcast.episodes.length })}</span>
          </div>
          {!channel && (
          <div className="pod-companion">
            {item ? (
              <>
                {fileUrl(item.poster) && <img src={fileUrl(item.poster)!} alt="" />}
                <span>
                  <small>{t(item.kind === "series" ? "podcasts.companionSeries" : "podcasts.companionMovie")}</small>
                  <strong>{item.title}</strong>
                </span>
                <button className="btn small" onClick={() => useStore.getState().select(item.id)}>
                  <Tv size={15} />
                  {t(item.kind === "series" ? "podcasts.seeSeries" : "podcasts.seeMovie")}
                </button>
              </>
            ) : (
              <span className="pod-companion-none">{t("podcasts.notLinked")}</span>
            )}
            <button className={linking ? "icon-btn small active" : "icon-btn small"} onClick={() => setLinking(!linking)} title={t("podcasts.changeLink")}>
              <Link2 size={15} />
            </button>
            {linking && (
              <select
                autoFocus
                value={podcast.itemId ?? ""}
                onChange={(e) => {
                  setLinking(false);
                  void run("link", () => api.setPodcastItem(podcast.id, e.target.value ? Number(e.target.value) : null));
                }}
              >
                <option value="">{t("podcasts.noLink")}</option>
                {linkable.map((i) => (
                  <option key={i.id} value={i.id}>
                    {i.title}
                    {i.year ? ` (${i.year})` : ""}
                  </option>
                ))}
              </select>
            )}
          </div>
          )}
          <div className="pod-actions">
            <button
              className="btn primary"
              onClick={() => {
                const e = next ?? podcast.episodes[0];
                if (e) play(podcast.id, e);
              }}
            >
              {next ? <Play size={17} fill="currentColor" strokeWidth={0} /> : <RotateCcw size={17} />}
              {nextLabel}
            </button>
            <button className="btn" onClick={() => void run("refresh", () => api.refreshPodcasts(true))} disabled={busy === "refresh"}>
              <RefreshCw size={16} className={busy === "refresh" ? "spin" : undefined} />
              {t("podcasts.refresh")}
            </button>
            <button className={allWatched ? "btn toggled" : "btn"} onClick={() => void run("all", () => api.podcastWatched(podcast.id, null, !allWatched))}>
              <CheckCheck size={16} />
              {t(allWatched ? "podcasts.allWatched" : "podcasts.markAll")}
            </button>
            <button className="icon-btn" onClick={() => void openUrl(`https://www.youtube.com/playlist?list=${podcast.listId}`)} title={t("podcasts.openYoutube")}>
              <ExternalLink size={17} />
            </button>
            <button className="icon-btn danger" onClick={() => void remove()} title={t("podcasts.remove")}>
              <Trash2 size={17} />
            </button>
          </div>
        </div>
      </header>

      {error && <p className="hint error">{error}</p>}
      {podcast.description && (
        <p className={moreText ? "pod-description open" : "pod-description"} onClick={() => setMoreText(!moreText)}>
          {podcast.description}
        </p>
      )}

      <ol className="pod-episodes">
        {podcast.episodes.map((e) => (
          <EpisodeRow
            key={e.videoId}
            podcast={podcast}
            episode={e}
            item={item}
            seriesEpisodes={seriesEpisodes}
            current={playing?.videoId === e.videoId}
            onToggle={() => void run(`w${e.videoId}`, () => api.podcastWatched(podcast.id, e.videoId, !e.watchedAt))}
          />
        ))}
      </ol>
    </motion.div>
  );
}

function EpisodeRow({
  podcast,
  episode: e,
  item,
  seriesEpisodes,
  current,
  onToggle,
}: {
  podcast: Podcast;
  episode: PodcastEpisode;
  item: Item | null;
  seriesEpisodes: Episode[] | null;
  current: boolean;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const pct = e.watchedAt ? 100 : e.duration ? Math.min(100, (e.progress / e.duration) * 100) : 0;
  const link = item?.kind === "series" ? seriesEpisodeOf(e, podcast) : null;
  const seriesEp = link && seriesEpisodes?.find((x) => x.season === link.season && x.episode === link.episode);
  const spoiler = seriesEp && !seriesEp.watchedAt && !e.watchedAt;
  const left = e.duration && e.progress > 0 && !e.watchedAt ? e.duration - e.progress : null;
  const date = e.published ? new Date(e.published) : null;

  return (
    <motion.li layout="position" className={["pod-ep", e.watchedAt ? "seen" : "", current ? "current" : ""].join(" ")}>
      <button className="pod-ep-thumb" onClick={() => usePodcasts.getState().play(podcast.id, e)} title={t("podcasts.play")}>
        <img src={thumb(e.videoId)} alt="" loading="lazy" />
        <span className="pod-ep-play">{current ? <Equalizer /> : <Play size={22} fill="currentColor" strokeWidth={0} />}</span>
        {e.duration ? <span className="pod-ep-length">{formatClock(e.duration)}</span> : null}
        {pct > 0 && (
          <span className="pod-ep-bar">
            <span style={{ width: `${pct}%` }} />
          </span>
        )}
      </button>
      <span className="pod-ep-num">{String(e.position + 1).padStart(2, "0")}</span>
      <div className="pod-ep-body">
        <strong onClick={() => usePodcasts.getState().play(podcast.id, e)}>{episodeTitle(e, podcast, item)}</strong>
        <div className="pod-ep-meta">
          {e.isNew && !e.watchedAt && <span className="pod-new-tag">{t("podcasts.new")}</span>}
          {date && <span>{formatDate(date, { day: "numeric", month: "short", year: "numeric" })}</span>}
          {left != null && <span className="pod-left">{t("podcasts.left", { time: formatLength(left) })}</span>}
          {link && seriesEp && (
            <span className={spoiler ? "pod-link spoiler" : "pod-link"} title={spoiler ? t("podcasts.spoilerHint") : t("podcasts.aboutEpisode")}>
              {spoiler ? <AlertTriangle size={12} /> : <Check size={12} />}
              {episodeCode(link.season, link.episode)}
              {spoiler ? ` · ${t("podcasts.spoiler")}` : ""}
            </span>
          )}
        </div>
        {e.description && (
          <p className={open ? "pod-ep-desc open" : "pod-ep-desc"} onClick={() => setOpen(!open)}>
            {e.description}
          </p>
        )}
      </div>
      <button className={e.watchedAt ? "pod-ep-check on" : "pod-ep-check"} onClick={onToggle} title={t(e.watchedAt ? "podcasts.unmark" : "podcasts.mark")}>
        <Check size={16} />
      </button>
    </motion.li>
  );
}

function ChannelCard({ channel, active, podcasts }: { channel: Channel; active: boolean; podcasts: Podcast[] }) {
  const { t } = useTranslation();
  const mine = podcasts.filter((p) => p.channelId === channel.id);
  const fresh = mine.reduce((n, p) => n + p.episodes.filter((e) => e.isNew && !e.watchedAt).length, 0);
  const playing = usePodcasts((s) => s.playing != null && mine.some((p) => p.id === s.playing!.podcastId));
  return (
    <li>
      <button className={active ? "pod-card channel active" : "pod-card channel"} onClick={() => usePodcasts.getState().selectChannel(channel.id)}>
        {channel.avatar ? (
          <img className="pod-card-cover round" src={channel.avatar} alt="" loading="lazy" />
        ) : (
          <span className="pod-card-cover round placeholder">
            <ListVideo size={20} />
          </span>
        )}
        <span className="pod-card-text">
          <strong>{channel.title}</strong>
          <small>{t("podcasts.lists", { count: channel.lists.length })}</small>
        </span>
        <span className="pod-card-side">{playing ? <Equalizer /> : fresh > 0 ? <span className="pod-new">{fresh}</span> : null}</span>
      </button>
    </li>
  );
}

/** Un canal: todas sus listas en cuadrícula; al pulsar una, se abre como podcast. */
function ChannelView({ channel, podcasts }: { channel: Channel; podcasts: Podcast[] }) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [opening, setOpening] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [moreText, setMoreText] = useState(false);
  const byId = useMemo(() => new Map(podcasts.map((p) => [p.id, p])), [podcasts]);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return q ? channel.lists.filter((l) => l.title.toLowerCase().includes(q)) : channel.lists;
  }, [channel.lists, query]);
  const totalVideos = channel.lists.reduce((n, l) => n + (l.videos ?? 0), 0);

  const open = async (l: ChannelList) => {
    setError(null);
    setOpening(l.listId);
    try {
      const id = l.podcastId ?? (await api.openChannelList(channel.id, l.listId));
      await usePodcasts.getState().load();
      usePodcasts.getState().select(id);
    } catch (e) {
      setError(errorText(String(e)));
    } finally {
      setOpening(null);
    }
  };

  const refresh = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.refreshChannel(channel.id);
      await usePodcasts.getState().load();
    } catch (e) {
      setError(errorText(String(e)));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    const ok = await askChoice({
      title: t("podcasts.removeChannelTitle"),
      message: t("podcasts.removeChannelText", { title: channel.title }),
      options: [
        { value: "no", label: t("common.cancel") },
        { value: "yes", label: t("podcasts.removeChannel"), kind: "danger" },
      ],
    });
    if (ok !== "yes") return;
    const playing = usePodcasts.getState().playing;
    if (playing && byId.get(playing.podcastId)?.channelId === channel.id) usePodcasts.getState().stop();
    await api.removeChannel(channel.id);
    usePodcasts.getState().selectChannel(null);
    await usePodcasts.getState().load();
  };

  return (
    <motion.div className="pod-view" initial={{ opacity: 0, y: 10 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -6 }} transition={{ duration: 0.22 }}>
      <header className="pod-hero channel">
        <div className="pod-hero-bg">{channel.avatar && <img className="blur" src={channel.avatar} alt="" />}</div>
        {channel.avatar ? (
          <img className="pod-hero-cover round" src={channel.avatar} alt="" />
        ) : (
          <span className="pod-hero-cover round placeholder">
            <ListVideo size={40} />
          </span>
        )}
        <div className="pod-hero-text">
          <span className="pod-eyebrow">
            <ListVideo size={13} /> {t("podcasts.channel")}
          </span>
          <h1>{channel.title}</h1>
          <div className="pod-meta">
            <span>{t("podcasts.lists", { count: channel.lists.length })}</span>
            {totalVideos > 0 && <span>{t("podcasts.videos", { count: totalVideos })}</span>}
          </div>
          <div className="pod-actions">
            <label className="pod-search">
              <Search size={15} />
              <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("podcasts.searchLists")} spellCheck={false} />
            </label>
            <button className="btn" onClick={() => void refresh()} disabled={busy}>
              <RefreshCw size={16} className={busy ? "spin" : undefined} />
              {t("podcasts.refreshLists")}
            </button>
            <button className="icon-btn" onClick={() => void openUrl(`https://www.youtube.com/${channel.path}/playlists`)} title={t("podcasts.openChannel")}>
              <ExternalLink size={17} />
            </button>
            <button className="icon-btn danger" onClick={() => void remove()} title={t("podcasts.removeChannel")}>
              <Trash2 size={17} />
            </button>
          </div>
        </div>
      </header>
      {error && <p className="hint error">{error}</p>}
      {channel.description && (
        <p className={moreText ? "pod-description open" : "pod-description"} onClick={() => setMoreText(!moreText)}>
          {channel.description}
        </p>
      )}
      <div className="pod-grid">
        {shown.map((l, i) => {
          const p = l.podcastId != null ? byId.get(l.podcastId) : undefined;
          const watched = p ? p.episodes.filter((e) => e.watchedAt).length : 0;
          const total = p?.episodes.length ?? l.videos ?? 0;
          const fresh = p ? p.episodes.filter((e) => e.isNew && !e.watchedAt).length : 0;
          return (
            <motion.button
              key={l.listId}
              className="pod-tile"
              onClick={() => void open(l)}
              disabled={opening != null}
              initial={{ opacity: 0, y: 12 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ delay: Math.min(i, 20) * 0.02 }}
            >
              <span className="pod-tile-thumb">
                <span className="pod-tile-stack" />
                {l.thumb ? <img src={l.thumb} alt="" loading="lazy" /> : <span className="placeholder"><ListVideo size={26} /></span>}
                <span className="pod-tile-count">
                  <ListVideo size={13} />
                  {l.videos ?? "?"}
                </span>
                <span className="pod-tile-play">
                  {opening === l.listId ? <Loader2 size={26} className="spin" /> : <Play size={26} fill="currentColor" strokeWidth={0} />}
                </span>
                {p && total > 0 && (
                  <span className="pod-ep-bar">
                    <span style={{ width: `${(watched / total) * 100}%` }} />
                  </span>
                )}
              </span>
              <span className="pod-tile-text">
                <strong>{l.title}</strong>
                <small>
                  {fresh > 0 && <span className="pod-new-tag">{t("podcasts.newCount", { count: fresh })}</span>}
                  {p ? t("podcasts.count", { watched, total }) : t("podcasts.videos", { count: l.videos ?? 0 })}
                </small>
              </span>
            </motion.button>
          );
        })}
      </div>
      {shown.length === 0 && <p className="hint">{t("podcasts.noLists")}</p>}
    </motion.div>
  );
}
