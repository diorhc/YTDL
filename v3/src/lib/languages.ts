/**
 * UI languages and system-language detection.
 *
 * `code` matches the file name in src/locales (BCP 47, region only where the
 * written language differs: pt-BR, zh-CN, zh-TW). `name` is the language's
 * own name so people can find theirs regardless of the current UI language.
 */
export interface UiLanguage {
  code: string;
  name: string;
  rtl?: boolean;
}

export const LANGUAGES: UiLanguage[] = [
  { code: "en", name: "English" },
  { code: "ar", name: "العربية", rtl: true },
  { code: "cs", name: "Čeština" },
  { code: "de", name: "Deutsch" },
  { code: "es", name: "Español" },
  { code: "fa", name: "فارسی", rtl: true },
  { code: "fr", name: "Français" },
  { code: "hi", name: "हिन्दी" },
  { code: "id", name: "Bahasa Indonesia" },
  { code: "it", name: "Italiano" },
  { code: "ja", name: "日本語" },
  { code: "ko", name: "한국어" },
  { code: "nl", name: "Nederlands" },
  { code: "pl", name: "Polski" },
  { code: "pt-BR", name: "Português (Brasil)" },
  { code: "ru", name: "Русский" },
  { code: "th", name: "ไทย" },
  { code: "tr", name: "Türkçe" },
  { code: "uk", name: "Українська" },
  { code: "vi", name: "Tiếng Việt" },
  { code: "zh-CN", name: "简体中文" },
  { code: "zh-TW", name: "繁體中文" },
];

export const LANGUAGE_CODES = LANGUAGES.map((l) => l.code);

/** Setting value meaning "follow the operating system". */
export const SYSTEM_LANGUAGE = "system";

const TRADITIONAL_CHINESE = ["zh-tw", "zh-hk", "zh-mo", "zh-hant"];

/** Map one BCP 47 tag (e.g. "pt-PT", "zh-Hant-HK", "en-US") to a UI language. */
export function matchLanguage(tag: string): string | null {
  const lower = tag.toLowerCase().replace(/_/g, "-");
  const exact = LANGUAGE_CODES.find((c) => c.toLowerCase() === lower);
  if (exact) return exact;

  const base = lower.split("-")[0];
  if (base === "zh") {
    return TRADITIONAL_CHINESE.some((p) => lower.startsWith(p))
      ? "zh-TW"
      : "zh-CN";
  }
  if (base === "pt") return "pt-BR";
  // Belarusian speakers usually read Russian more easily than English.
  if (base === "be") return "ru";
  return LANGUAGE_CODES.find((c) => c.toLowerCase() === base) ?? null;
}

/** First supported language from the OS preference list, else English. */
export function resolveSystemLanguage(
  preferred: readonly string[] = typeof navigator !== "undefined"
    ? navigator.languages?.length
      ? navigator.languages
      : [navigator.language]
    : [],
): string {
  for (const tag of preferred) {
    const match = tag && matchLanguage(tag);
    if (match) return match;
  }
  return "en";
}

/** Turn a stored setting ("system", "ru", legacy values…) into a UI language. */
export function resolveLanguageSetting(setting: string | undefined): string {
  if (!setting || setting === SYSTEM_LANGUAGE) return resolveSystemLanguage();
  return matchLanguage(setting) ?? resolveSystemLanguage();
}

export function isRtl(code: string): boolean {
  return LANGUAGES.some((l) => l.code === code && l.rtl);
}

/** Languages to translate transcripts into: code, English name for the model. */
export const TRANSLATE_TARGETS: { code: string; english: string }[] = [
  ["en", "English"], ["ar", "Arabic"], ["cs", "Czech"], ["de", "German"],
  ["es", "Spanish"], ["fa", "Persian"], ["fr", "French"], ["hi", "Hindi"],
  ["id", "Indonesian"], ["it", "Italian"], ["ja", "Japanese"], ["ko", "Korean"],
  ["nl", "Dutch"], ["pl", "Polish"], ["pt-BR", "Brazilian Portuguese"],
  ["ru", "Russian"], ["th", "Thai"], ["tr", "Turkish"], ["uk", "Ukrainian"],
  ["vi", "Vietnamese"], ["zh-CN", "Simplified Chinese"], ["zh-TW", "Traditional Chinese"],
].map(([code, english]) => ({ code, english }));
