import { Link2, Loader2, RefreshCw, Unlink } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { api, onKlogSynced } from "../api";
import { useStore } from "../store";

/** Ajustes → K-Log: la dirección de la web y su clave; el resto lo hace src-tauri/src/klog.rs cada 30 s. */
export function KlogSettings() {
  const { t, i18n } = useTranslation();
  const settings = useStore((s) => s.settings);
  const setSetting = useStore((s) => s.setSetting);
  const [url, setUrl] = useState(settings.klogUrl ?? "");
  const [key, setKey] = useState(settings.klogKey ?? "");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const [status, setStatus] = useState<{ last?: string; error?: string }>({ last: settings.klogLastSync, error: settings.klogError });
  const connected = Boolean(settings.klogUrl && settings.klogKey);

  // -- Lo que hace la sincronización automática, al momento.
  useEffect(() => {
    const off = onKlogSynced(() => {
      void api.getSettings().then((s) => setStatus({ last: s.klogLastSync, error: s.klogError }));
    });
    return () => void off.then((f) => f());
  }, []);

  const message = (e: unknown) => {
    const s = String(e);
    if (s.includes("klog_bad_key")) return t("klog.badKey");
    if (s.includes("klog_not_klog") || s.includes("klog_http:404")) return t("klog.notKlog");
    if (s.includes("klog_busy")) return t("klog.busy");
    return `${t("klog.unreachable")} (${s})`;
  };

  const save = async (u: string, k: string) => {
    setSetting("klogUrl", u);
    setSetting("klogKey", k);
    await api.setSetting("klogUrl", u);
    await api.setSetting("klogKey", k);
  };

  const connect = async () => {
    const u = url.trim().replace(/\/+$/, "");
    const k = key.trim();
    setBusy(true);
    setResult(null);
    try {
      await api.klogTest(u, k);
      await save(u, k);
      const r = await api.klogSync();
      setResult({ ok: true, text: t("klog.synced", r) });
      setStatus({ last: new Date().toISOString(), error: undefined });
    } catch (e) {
      setResult({ ok: false, text: message(e) });
    }
    setBusy(false);
  };

  const disconnect = async () => {
    await save("", "");
    setResult(null);
  };

  return (
    <>
      <p className="hint">{t("klog.intro")}</p>
      <h4 className="settings-sub">{t("klog.url")}</h4>
      <div className="input-row">
        <div className="input-with-btn">
          <input value={url} placeholder="https://log.example.net" spellCheck={false} onChange={(e) => setUrl(e.target.value)} />
        </div>
      </div>
      <h4 className="settings-sub">{t("klog.key")}</h4>
      <div className="input-row">
        <div className="input-with-btn">
          <input type="password" value={key} spellCheck={false} autoComplete="off" onChange={(e) => setKey(e.target.value)} />
        </div>
      </div>
      <p className="hint">{t("klog.keyHint")}</p>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        <button className="btn" onClick={() => void connect()} disabled={busy || !url.trim() || !key.trim()}>
          {busy ? <Loader2 size={16} className="spin" /> : connected ? <RefreshCw size={16} /> : <Link2 size={16} />}
          {t(busy ? "klog.syncing" : connected ? "klog.syncNow" : "klog.connect")}
        </button>
        {connected && (
          <button className="btn" onClick={() => void disconnect()} disabled={busy}>
            <Unlink size={16} />
            {t("klog.disconnect")}
          </button>
        )}
      </div>
      {result && <p className={`hint ${result.ok ? "ok" : "error"}`}>{result.text}</p>}
      {!result && connected && status.error && <p className="hint error">{t("klog.error", { error: message(status.error) })}</p>}
      {connected && status.last && (
        <p className="hint">{t("klog.last", { when: new Date(status.last).toLocaleString(i18n.language) })}</p>
      )}
      <p className="hint">{t(connected ? "klog.auto" : "klog.backup")}</p>
    </>
  );
}
