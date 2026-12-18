import { BookmarkCheck, BookmarkPlus, Loader2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { errorText } from "../actions";
import { api, cachedTmdbImage, type Item, type Recommendation } from "../api";
import { useWheelScrollX } from "../hooks";
import { useStore } from "../store";

/** "Si te gustó…": recomendaciones de TMDb. Las que ya tienes abren su ficha; las demás se añaden a Pendientes. */
export function Recommendations({ item }: { item: Item }) {
  const { t } = useTranslation();
  const hasKey = useStore((s) => !!s.settings.tmdbKey);
  const [list, setList] = useState<Recommendation[] | null>(null);
  const [busy, setBusy] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const rowRef = useRef<HTMLDivElement>(null);
  useWheelScrollX(rowRef, [list]);

  const load = () => api.recommendations(item.id).then(setList, () => setList([]));
  useEffect(() => {
    if (!item.tmdbId || !hasKey) return;
    setList(null);
    void load();
  }, [item.id, item.tmdbId]);

  if (!list || list.length === 0) return null;

  const add = async (r: Recommendation) => {
    setBusy(r.id);
    setError(null);
    try {
      await api.addItem(r.id, "pending", r.kind);
      await useStore.getState().refreshItems();
      await load();
    } catch (e) {
      setError(errorText(String(e)));
    } finally {
      setBusy(null);
    }
  };

  return (
    <section className="detail-section recs">
      <h3>{t("recs.title")}</h3>
      {error && <p className="hint error">{error}</p>}
      <div className="rec-row" ref={rowRef}>
        {list.map((r) => {
          const poster = cachedTmdbImage(r.posterPath, "w185");
          return (
            <div key={r.id} className="rec-card" title={r.overview || r.title}>
              <button
                className="rec-poster"
                onClick={() => (r.itemId ? useStore.getState().select(r.itemId) : void add(r))}
                disabled={busy != null}
              >
                {poster ? <img src={poster} alt="" loading="lazy" /> : <span>{r.title}</span>}
                <span className={r.itemId ? "rec-badge have" : "rec-badge"}>
                  {busy === r.id ? (
                    <Loader2 size={14} className="spin" />
                  ) : r.itemId ? (
                    <BookmarkCheck size={14} />
                  ) : (
                    <BookmarkPlus size={14} />
                  )}
                </span>
              </button>
              <strong>{r.title}</strong>
              <small>
                {r.year ?? ""}
                {r.itemId ? ` · ${r.watchlist ? t("recs.pending") : t("recs.inLibrary")}` : ""}
              </small>
            </div>
          );
        })}
      </div>
      <p className="hint small">{t("recs.hint")}</p>
    </section>
  );
}
