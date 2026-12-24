import { Captions, Check, Download, Loader2, Search, X } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { errorText } from "../actions";
import { api, type SubResult } from "../api";
import { useModal } from "../modal";
import { useStore } from "../store";
import { formatNumber } from "../util";

/** Idioma de búsqueda: inglés (lo que quiere el usuario), salvo que se haya cambiado en el propio diálogo. */
export function defaultSubLanguages(settings: Record<string, string>, _uiLanguage?: string): string {
  return settings.subsSearchLanguages || "en";
}

/** Busca subtítulos en OpenSubtitles para un archivo y descarga el elegido junto al vídeo. */
export function SubtitlesDialog({ fileId, title }: { fileId: number; title: string }) {
  const { t } = useTranslation();
  const settings = useStore((s) => s.settings);
  const { openDialog, setSetting, openSettings } = useStore.getState();
  const close = () => openDialog(null);
  const box = useModal(close);
  const [languages, setLanguages] = useState(() => defaultSubLanguages(settings));
  const [results, setResults] = useState<SubResult[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [downloading, setDownloading] = useState<number | null>(null);
  const [done, setDone] = useState<Set<number>>(new Set());

  const search = async () => {
    setBusy(true);
    setError(null);
    try {
      setResults(await api.searchSubtitles(fileId, languages));
      if (languages.trim() && languages !== defaultSubLanguages(settings)) setSetting("subsSearchLanguages", languages.trim());
    } catch (e) {
      setError(String(e));
      setResults(null);
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    if (settings.opensubtitlesKey) void search();
  }, []);

  const download = async (r: SubResult) => {
    setDownloading(r.fileId);
    setError(null);
    try {
      await api.downloadSubtitle(fileId, r.fileId, r.language);
      setSetting("subtitlesLastDownload", new Date().toISOString().slice(0, 10));
      setDone((d) => new Set(d).add(r.fileId));
    } catch (e) {
      setError(String(e));
    } finally {
      setDownloading(null);
    }
  };

  return (
    <motion.div className="modal-backdrop" onClick={close} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
      <motion.div
        ref={box}
        className="modal subs-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={t("subs.title")}
        onClick={(e) => e.stopPropagation()}
        initial={{ opacity: 0, y: 20 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, y: 12 }}
      >
        <header className="modal-header">
          <h2>
            <Captions size={18} /> {t("subs.title")}
          </h2>
          <button className="icon-btn" onClick={close} title={t("common.close")}>
            <X size={18} />
          </button>
        </header>
        <div className="modal-body">
          <p className="hint subs-for">{title}</p>
          {!settings.opensubtitlesKey ? (
            <p className="hint">
              {t("subs.noKey")}{" "}
              <button
                className="link-btn inline"
                onClick={() => {
                  close();
                  openSettings(true);
                }}
              >
                {t("settings.title")}
              </button>
            </p>
          ) : (
            <>
              <div className="input-row">
                <input
                  value={languages}
                  onChange={(e) => setLanguages(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && void search()}
                  placeholder="en"
                  spellCheck={false}
                  title={t("subs.languagesHint")}
                />
                <button className="btn" onClick={() => void search()} disabled={busy}>
                  {busy ? <Loader2 size={16} className="spin" /> : <Search size={16} />}
                  {t("subs.search")}
                </button>
              </div>
              {error && <p className="hint error">{errorText(error)}</p>}
              {results && results.length === 0 && <p className="hint">{t("subs.none")}</p>}
              {results && results.length > 0 && (
                <ul className="subs-list">
                  {results.map((r) => (
                    <li key={r.fileId}>
                      <span className="subs-lang">{r.language.toUpperCase()}</span>
                      <span className="subs-name" title={r.name}>
                        {r.name}
                      </span>
                      {r.hashMatch && <span className="subs-tag match">{t("subs.exact")}</span>}
                      {r.hearingImpaired && <span className="subs-tag">{t("subs.hi")}</span>}
                      <small className="subs-count">{formatNumber(r.downloads, 0)}</small>
                      <button
                        className="icon-btn small"
                        onClick={() => void download(r)}
                        disabled={downloading != null || done.has(r.fileId)}
                        title={t("subs.download")}
                      >
                        {downloading === r.fileId ? (
                          <Loader2 size={16} className="spin" />
                        ) : done.has(r.fileId) ? (
                          <Check size={16} />
                        ) : (
                          <Download size={16} />
                        )}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              {done.size > 0 && <p className="hint ok">{t("subs.saved")}</p>}
              <p className="hint small">{t("subs.attribution")}</p>
            </>
          )}
        </div>
      </motion.div>
    </motion.div>
  );
}
