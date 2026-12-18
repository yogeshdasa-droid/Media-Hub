import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { api, cachedTmdbImage, type Item, type Provider, type WatchProviders as WP } from "../api";
import { useStore } from "../store";

/** País para "Dónde verlo": el ajuste, o el de Windows/la interfaz (es-ES → ES), o España. */
export function watchRegion(settings: Record<string, string>): string {
  if (settings.watchRegion) return settings.watchRegion;
  const fromLocale = navigator.language.split("-")[1];
  return fromLocale && fromLocale.length === 2 ? fromLocale.toUpperCase() : "ES";
}

/** Plataformas donde se puede ver (datos de JustWatch a través de TMDb). */
export function WatchProviders({ item }: { item: Item }) {
  const { t } = useTranslation();
  const settings = useStore((s) => s.settings);
  const region = watchRegion(settings);
  const [data, setData] = useState<WP | null | undefined>(undefined);

  useEffect(() => {
    if (!item.tmdbId || !settings.tmdbKey) return;
    let alive = true;
    setData(undefined);
    api
      .watchProviders(item.id, region)
      .then((d) => alive && setData(d))
      .catch(() => alive && setData(null));
    return () => {
      alive = false;
    };
  }, [item.id, item.tmdbId, region]);

  if (!data) return null;
  const groups: [string, Provider[]][] = [
    ["flatrate", data.flatrate],
    ["free", data.free],
    ["rent", data.rent],
    ["buy", data.buy],
  ];
  if (groups.every(([, list]) => list.length === 0)) return null;

  return (
    <section className="detail-section providers">
      <h3>
        {t("providers.title")} <small>({region})</small>
      </h3>
      <div className="provider-groups">
        {groups
          .filter(([, list]) => list.length > 0)
          .map(([kind, list]) => (
            <div key={kind} className="provider-group">
              <small>{t(`providers.${kind}`)}</small>
              <div className="provider-logos">
                {list.map((p) => (
                  <button
                    key={p.name}
                    className="provider"
                    title={p.name}
                    onClick={() => data.link && void openUrl(data.link)}
                  >
                    {p.logo ? <img src={cachedTmdbImage(p.logo, "w92")!} alt={p.name} loading="lazy" /> : <span>{p.name}</span>}
                  </button>
                ))}
              </div>
            </div>
          ))}
      </div>
      <p className="hint small">{t("providers.attribution")}</p>
    </section>
  );
}
