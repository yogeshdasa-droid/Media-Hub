import { BookmarkCheck, BookmarkPlus, Check, Loader2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { errorText } from "../actions";
import { api, cachedTmdbImage, type Item, type Recommendation } from "../api";
import { useWheelScrollX } from "../hooks";
import { useStore } from "../store";

/** Una recomendación de TMDb: si ya la tienes abre su ficha; si no, se añade a Pendientes. */
export function RecCard({ rec }: { rec: Recommendation }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  // De la biblioteca de ahora mismo: al añadirla (o quitarla) la tarjeta cambia sola.
  const own = useStore((s) => s.items.find((i) => i.kind === rec.kind && i.tmdbId === rec.id));
  const poster = cachedTmdbImage(rec.posterPath, "w342");

  const onClick = async () => {
    if (own) return useStore.getState().select(own.id);
    setBusy(true);
    try {
      await api.addItem(rec.id, "pending", rec.kind);
      await useStore.getState().refreshItems();
    } catch (e) {
      useStore.getState().pushNotice({ kind: "actionError", title: "", itemId: null, detail: errorText(String(e)) });
    } finally {
      setBusy(false);
    }
  };

  const state = own ? t(own.watchlist && own.fileCount === 0 ? "recs.pending" : "recs.inLibrary") : null;
  return (
    <div className="rec-card" title={rec.overview || rec.title}>
      <button
        className="rec-poster"
        onClick={() => void onClick()}
        disabled={busy}
        aria-label={`${rec.title}: ${own ? t("recs.open") : t("detail.addPending")}`}
      >
        {poster ? <img src={poster} alt="" loading="lazy" decoding="async" /> : <span>{rec.title}</span>}
        <span className={own ? "rec-badge have" : "rec-badge"}>
          {busy ? (
            <Loader2 size={14} className="spin" />
          ) : !own ? (
            <BookmarkPlus size={14} />
          ) : own.fileCount > 0 ? (
            <Check size={14} />
          ) : (
            <BookmarkCheck size={14} />
          )}
        </span>
        <span className="rec-action">{own ? t("recs.open") : t("detail.addPending")}</span>
      </button>
      <strong>{rec.title}</strong>
      <small>{[rec.year, state].filter(Boolean).join(" · ")}</small>
    </div>
  );
}

/** "Si te gustó…": recomendaciones de TMDb en la ficha. */
export function Recommendations({ item }: { item: Item }) {
  const { t } = useTranslation();
  const hasKey = useStore((s) => !!s.settings.tmdbKey);
  const [list, setList] = useState<Recommendation[] | null>(null);
  const rowRef = useRef<HTMLDivElement>(null);
  useWheelScrollX(rowRef, [list]);

  useEffect(() => {
    if (!item.tmdbId || !hasKey) return;
    let current = true;
    setList(null);
    api.recommendations(item.id).then(
      (l) => current && setList(l),
      () => current && setList([]),
    );
    return () => {
      current = false;
    };
  }, [item.id, item.tmdbId]);

  if (!list || list.length === 0) return null;
  return (
    <section className="detail-section recs">
      <h3>{t("recs.title")}</h3>
      <div className="rec-row" ref={rowRef}>
        {list.map((r) => (
          <RecCard key={r.id} rec={r} />
        ))}
      </div>
      <p className="hint small">{t("recs.hint")}</p>
    </section>
  );
}
