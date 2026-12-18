import { ChartColumn, Loader2, X } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { api, type WatchStats } from "../api";
import { useStore } from "../store";
import { formatNumber } from "../util";

const hours = (min: number) => Math.round(min / 6) / 10;

/** Estadísticas de lo visto: totales, rachas, horas por mes y las series más vistas. */
export function StatsDialog() {
  const { t, i18n } = useTranslation();
  const { openDialog, select } = useStore.getState();
  const close = () => openDialog(null);
  const [stats, setStats] = useState<WatchStats | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [table, setTable] = useState(false);

  useEffect(() => {
    api.watchStats().then(setStats, (e) => setError(String(e)));
  }, []);

  const monthName = (m: string, long = false) =>
    new Intl.DateTimeFormat(i18n.language, long ? { month: "long", year: "numeric" } : { month: "short" }).format(
      new Date(`${m}-01T00:00`),
    );

  const max = stats ? Math.max(1, ...stats.months.map((m) => m.minutes)) : 1;
  const topMax = stats ? Math.max(1, ...stats.topSeries.map((s) => s.episodes)) : 1;
  const totalMinutes = stats ? stats.seriesMinutes + stats.movieMinutes : 0;

  const tiles = stats
    ? [
        { label: t("stats.hours"), value: formatNumber(hours(totalMinutes)), sub: t("stats.days", { n: formatNumber(Math.round(totalMinutes / 144) / 10) }) },
        { label: t("stats.episodes"), value: formatNumber(stats.episodes, 0), sub: t("stats.hoursOf", { n: formatNumber(hours(stats.seriesMinutes)) }) },
        { label: t("stats.movies"), value: formatNumber(stats.movies, 0), sub: t("stats.hoursOf", { n: formatNumber(hours(stats.movieMinutes)) }) },
        { label: t("stats.completed"), value: formatNumber(stats.seriesCompleted, 0), sub: t("stats.started", { n: stats.seriesStarted }) },
        { label: t("stats.streak"), value: t("stats.daysCount", { count: stats.streakCurrent }), sub: t("stats.best", { count: stats.streakBest }) },
      ]
    : [];

  return (
    <motion.div className="modal-backdrop" onClick={close} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
      <motion.div
        className="modal stats-dialog"
        onClick={(e) => e.stopPropagation()}
        initial={{ opacity: 0, y: 20 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, y: 12 }}
      >
        <header className="modal-header">
          <h2>
            <ChartColumn size={18} /> {t("stats.title")}
          </h2>
          <button className="icon-btn" onClick={close} title={t("common.close")}>
            <X size={18} />
          </button>
        </header>
        <div className="modal-body">
          {error && <p className="hint error">{error}</p>}
          {!stats && !error && <Loader2 size={20} className="spin" />}
          {stats && (
            <>
              <div className="stat-tiles">
                {tiles.map((tile) => (
                  <div key={tile.label} className="stat-tile">
                    <small>{tile.label}</small>
                    <strong>{tile.value}</strong>
                    <span>{tile.sub}</span>
                  </div>
                ))}
              </div>

              <section className="stats-section">
                <div className="stats-section-head">
                  <h3>{t("stats.perMonth")}</h3>
                  <button className="link-btn" onClick={() => setTable(!table)}>
                    {table ? t("stats.showChart") : t("stats.showTable")}
                  </button>
                </div>
                {table ? (
                  <table className="stats-table">
                    <thead>
                      <tr>
                        <th>{t("stats.month")}</th>
                        <th>{t("stats.hours")}</th>
                        <th>{t("stats.episodes")}</th>
                        <th>{t("stats.movies")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {stats.months.map((m) => (
                        <tr key={m.month}>
                          <td>{monthName(m.month, true)}</td>
                          <td>{formatNumber(hours(m.minutes))}</td>
                          <td>{m.episodes}</td>
                          <td>{m.movies}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                ) : (
                  <div className="month-chart" onMouseLeave={() => setHover(null)}>
                    {stats.months.map((m, i) => (
                      <div key={m.month} className="month-col" onMouseEnter={() => setHover(i)}>
                        <div className="month-bar-area">
                          {hover === i && (
                            <div className="month-tip">
                              <strong>{monthName(m.month, true)}</strong>
                              <span>{t("stats.hoursShort", { n: formatNumber(hours(m.minutes)) })}</span>
                              <span>
                                {t("stats.epCount", { count: m.episodes })} · {t("stats.movieCount", { count: m.movies })}
                              </span>
                            </div>
                          )}
                          <div className={hover === i ? "month-bar hover" : "month-bar"} style={{ height: `${(m.minutes / max) * 100}%` }} />
                        </div>
                        <small>{monthName(m.month)}</small>
                      </div>
                    ))}
                  </div>
                )}
              </section>

              {stats.topSeries.length > 0 && (
                <section className="stats-section">
                  <h3>{t("stats.topSeries")}</h3>
                  <ul className="top-series">
                    {stats.topSeries.map((s) => (
                      <li key={s.itemId}>
                        <button
                          className="top-name"
                          onClick={() => {
                            close();
                            select(s.itemId);
                          }}
                        >
                          {s.title}
                        </button>
                        <span className="top-track">
                          <span style={{ width: `${(s.episodes / topMax) * 100}%` }} />
                        </span>
                        <small>
                          {t("stats.epCount", { count: s.episodes })} · {t("stats.hoursShort", { n: formatNumber(hours(s.minutes)) })}
                        </small>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              <p className="hint small">{t("stats.hint")}</p>
            </>
          )}
        </div>
      </motion.div>
    </motion.div>
  );
}
