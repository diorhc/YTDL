import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import en from "./locales/en.json";
import {
  LANGUAGE_CODES,
  SYSTEM_LANGUAGE,
  isRtl,
  resolveLanguageSetting,
} from "./lib/languages";

/**
 * English ships in the main bundle (it is also the fallback); every other
 * language is a separate chunk loaded the first time it is needed.
 */
const loaders = import.meta.glob<{ default: Record<string, unknown> }>([
  "./locales/*.json",
  "!./locales/en.json",
]);

async function ensureLoaded(code: string): Promise<void> {
  if (code === "en" || i18n.hasResourceBundle(code, "translation")) return;
  const load = loaders[`./locales/${code}.json`];
  if (!load) return;
  const mod = await load();
  i18n.addResourceBundle(code, "translation", mod.default, true, true);
}

/** Labels the Rust side shows outside the WebView (tray menu, OS notifications). */
const SHELL_KEYS = [
  "shell.show",
  "shell.pauseAll",
  "shell.resumeAll",
  "shell.quit",
  "shell.downloadComplete",
  "shell.downloadFailed",
  "shell.newVideosTitle",
  "shell.newVideosBody",
] as const;

function syncShellStrings() {
  if (!("__TAURI_INTERNALS__" in window)) return;
  const strings: Record<string, string> = {};
  for (const key of SHELL_KEYS) {
    // Keep {{count}} as a placeholder for Rust to fill in.
    strings[key] = i18n.t(key, { count: "{{count}}" as unknown as number });
  }
  invoke("set_shell_strings", { strings }).catch(() => {});
}

let currentSetting: string = SYSTEM_LANGUAGE;

/**
 * Apply a language setting: "system" follows the OS (and keeps following it
 * if the OS language changes while the app runs), anything else is a code.
 */
export async function applyLanguage(setting: string | undefined) {
  currentSetting = setting || SYSTEM_LANGUAGE;
  const code = resolveLanguageSetting(currentSetting);
  await ensureLoaded(code);
  if (i18n.language !== code) await i18n.changeLanguage(code);
  document.documentElement.lang = code;
  document.documentElement.dir = isRtl(code) ? "rtl" : "ltr";
  syncShellStrings();
}

/** The current language setting ("system" or a language code). */
export function getLanguageSetting() {
  return currentSetting;
}

window.addEventListener("languagechange", () => {
  if (currentSetting === SYSTEM_LANGUAGE) void applyLanguage(SYSTEM_LANGUAGE);
});

void i18n.use(initReactI18next).init({
  resources: { en: { translation: en } },
  lng: "en",
  fallbackLng: "en",
  supportedLngs: LANGUAGE_CODES,
  partialBundledLanguages: true,
  interpolation: {
    escapeValue: false,
  },
});

/** Called once before the first render so the UI never flashes English. */
export const i18nReady = applyLanguage(SYSTEM_LANGUAGE);

export default i18n;
