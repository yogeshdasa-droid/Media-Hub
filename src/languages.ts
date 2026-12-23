/** Idiomas que se ofrecen para el audio y los subtítulos del reproductor. */
export const PLAYER_LANGS = ["es", "en", "fr", "de", "it", "pt", "ca", "ja", "ko", "zh", "ru"];

/** Idiomas que se ofrecen para la información de TMDb. */
export const META_LANGUAGES = ["es-ES", "es-MX", "en-US", "en-GB", "fr-FR", "de-DE", "it-IT", "pt-PT", "pt-BR", "ja-JP", "ko-KR"];

/** Idiomas preferidos del reproductor la primera vez: los de la interfaz, con subtítulos solo si hacen falta. */
export function defaultPlayerLanguages(uiLanguage: string): Record<string, string> {
  const lang = PLAYER_LANGS.includes(uiLanguage) ? uiLanguage : "";
  return { audioLang: lang, subLang: lang || "none", subsOnlyIfNeeded: "true" };
}

export function defaultMetadataLanguage(uiLanguage: string): string {
  return META_LANGUAGES.find((l) => l.startsWith(uiLanguage)) ?? "en-US";
}
