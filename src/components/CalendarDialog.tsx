import { CalendarDays, Check, HardDrive, Loader2, X } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { api, episodeCode, fileUrl, parseDbDate, type CalendarEntry } from "../api";
import { useStore } from "../store";
import { formatDate } from "../util";

const localDay = (offset = 0) => {
  const d = new Date();
  d.setDate(d.getDate() + offset);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

/** Calendario de estrenos de tus series: lo emitido hace poco y lo que viene. */
export function CalendarDialog() {
  const { t } = useTranslation();
  const items = useStore((s) => s.items);
  const { openDialog, select } = useStore.getState();
  const close = () => openDialog(null);
  const [entries, setEntries] = useState<CalendarEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.calendar().then(setEntries, (e) => setError(String(e)));
  }, []);

  const posters = useMemo(() => new Map(items.map((i) => [i.id, fileUrl(i.poster)])), [items]);
  const today = localDay();
  const tomorrow = localDay(1);

  const groups = useMemo(() => {
    const map = new Map<string, CalendarEntry[]>();
    for (const e of entries ?? []) map.set(e.airDate, [...(map.get(e.airDate) ?? []), e]);
    return [...map.entries()];
  }, [entries]);
  const past = groups.filter(([d]) => d < today);
  const upcoming = groups.filter(([d]) => d >= today);

  const dayLabel = (d: string) => {
    if (d === today) return t("calendar.today");
    if (d === tomorrow) return t("calendar.tomorrow");
    if (d === localDay(-1)) return t("calendar.yesterday");
    return formatDate(parseDbDate(d), { weekday: "long", day: "numeric", month: "long" });
  };

  const open = (id: number) => {
    close();
    select(id);
  };

  const renderGroup = ([day, list]: [string, CalendarEntry[]]) => (
    <div key={day} className={day === today ? "cal-day today" : "cal-day"}>
      <h4>{dayLabel(day)}</h4>
      <ul>
        {list.map((e) => (
          <li key={`${e.itemId}-${e.season}-${e.episode}`}>
            <button className="cal-entry" onClick={() => open(e.itemId)}>
              {posters.get(e.itemId) ? <img src={posters.get(e.itemId)!} alt="" loading="lazy" /> : <span className="cal-poster" />}
              <span className="cal-text">
                <strong>{e.show}</strong>
                <small>
                  {episodeCode(e.season, e.episode)}
                  {e.title ? ` · ${e.title}` : ""}
                </small>
              </span>
              {e.watched ? (
                <span className="cal-tag seen" title={t("calendar.watched")}>
                  <Check size={14} /> {t("calendar.watched")}
                </span>
              ) : e.onDisk ? (
                <span className="cal-tag disk" title={t("calendar.onDisk")}>
                  <HardDrive size={14} /> {t("calendar.onDisk")}
                </span>
              ) : null}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );

  return (
    <motion.div className="modal-backdrop" onClick={close} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
      <motion.div
        className="modal calendar-dialog"
        onClick={(e) => e.stopPropagation()}
        initial={{ opacity: 0, y: 20 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, y: 12 }}
      >
        <header className="modal-header">
          <h2>
            <CalendarDays size={18} /> {t("calendar.title")}
          </h2>
          <button className="icon-btn" onClick={close} title={t("common.close")}>
            <X size={18} />
          </button>
        </header>
        <div className="modal-body">
          {error && <p className="hint error">{error}</p>}
          {!entries && !error && <Loader2 size={20} className="spin" />}
          {entries && entries.length === 0 && <p className="hint">{t("calendar.empty")}</p>}
          {upcoming.length > 0 && (
            <section>
              <h3>{t("calendar.upcoming")}</h3>
              {upcoming.map(renderGroup)}
            </section>
          )}
          {past.length > 0 && (
            <section className="cal-past">
              <h3>{t("calendar.recent")}</h3>
              {[...past].reverse().map(renderGroup)}
            </section>
          )}
          {entries && entries.length > 0 && <p className="hint small">{t("calendar.hint")}</p>}
        </div>
      </motion.div>
    </motion.div>
  );
}
