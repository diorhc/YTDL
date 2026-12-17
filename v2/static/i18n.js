// YTDL v2 translations. No framework: window.YTDLi18n loads static/locales/<code>.json
// (English is the fallback for anything missing) and translates the page.
"use strict";

(() => {
  // Same languages as v3. `name` is the language's own name, so people find theirs.
  const LANGUAGES = [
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
  const CODES = LANGUAGES.map((l) => l.code);
  const SYSTEM = "system";
  const STORAGE_KEY = "language";

  /** One BCP 47 tag ("pt-PT", "zh-Hant-HK", "en-US") → a UI language, or null. */
  function match(tag) {
    const lower = String(tag || "").toLowerCase().replace(/_/g, "-");
    const exact = CODES.find((c) => c.toLowerCase() === lower);
    if (exact) return exact;
    const base = lower.split("-")[0];
    if (base === "zh") return /^zh-(tw|hk|mo|hant)/.test(lower) ? "zh-TW" : "zh-CN";
    if (base === "pt") return "pt-BR";
    if (base === "be") return "ru"; // Belarusian speakers usually read Russian more easily than English
    return CODES.find((c) => c.toLowerCase() === base) || null;
  }

  function systemLanguage() {
    const tags = navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language];
    for (const tag of tags) {
      const code = match(tag);
      if (code) return code;
    }
    return "en";
  }

  function savedSetting() {
    try {
      const value = localStorage.getItem(STORAGE_KEY);
      return value === SYSTEM || CODES.includes(value) ? value : SYSTEM;
    } catch {
      return SYSTEM;
    }
  }

  const base = (document.currentScript && document.currentScript.src) || location.href;
  const bundles = { en: {} };
  let setting = savedSetting();
  let code = setting === SYSTEM ? systemLanguage() : setting;
  let plural = new Intl.PluralRules(code);

  async function load(lang) {
    if (bundles[lang] && Object.keys(bundles[lang]).length) return;
    try {
      const response = await fetch(new URL(`locales/${lang}.json`, base), { cache: "no-cache" });
      if (response.ok) bundles[lang] = await response.json();
    } catch {
      /* missing language: English stands in */
    }
  }

  function lookup(dict, key) {
    let node = dict;
    for (const part of key.split(".")) {
      if (!node || typeof node !== "object") return undefined;
      node = node[part];
    }
    return typeof node === "string" ? node : undefined;
  }

  function find(key, count) {
    const dicts = [bundles[code], bundles.en];
    if (count !== undefined) {
      const form = plural.select(Number(count));
      for (const d of dicts) {
        const hit = d && (lookup(d, `${key}_${form}`) || lookup(d, `${key}_other`));
        if (hit !== undefined) return hit;
      }
    }
    for (const d of dicts) {
      const hit = d && lookup(d, key);
      if (hit !== undefined) return hit;
    }
    return undefined;
  }

  /** t("row.left", {time: "1:02"}): the text for a key, with {{name}} filled in. */
  function t(key, vars) {
    const text = find(key, vars && vars.count);
    if (text === undefined) return key;
    if (!vars) return text;
    return text.replace(/\{\{\s*(\w+)\s*\}\}/g, (m, name) => (name in vars ? String(vars[name]) : m));
  }

  /**
   * A fixed English message from the server, in the page's language when the
   * locale has it. Messages with a value inside go through `serverPatterns`.
   */
  function server(text) {
    if (typeof text !== "string" || !text) return text;
    const dicts = [bundles[code]];
    for (const d of dicts) {
      const table = d && d.server;
      if (table && typeof table[text] === "string") return table[text];
    }
    const renamed = /^File name changed to '(.*)'\.$/.exec(text);
    if (renamed) return t("serverPatterns.renamed", { name: renamed[1] });
    const limit = /^At most (\d+) videos at once$/.exec(text);
    if (limit) return t("serverPatterns.atMost", { count: Number(limit[1]) });
    return text;
  }

  /** Fills elements marked data-i18n="key" and data-i18n-attr="aria-label:key;placeholder:key". */
  function apply(root = document) {
    for (const el of root.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
    for (const el of root.querySelectorAll("[data-i18n-attr]")) {
      for (const pair of el.dataset.i18nAttr.split(";")) {
        const [attr, key] = pair.split(":").map((s) => s.trim());
        if (attr && key) el.setAttribute(attr, t(key));
      }
    }
    const lang = LANGUAGES.find((l) => l.code === code);
    document.documentElement.lang = code;
    document.documentElement.dir = lang && lang.rtl ? "rtl" : "ltr";
    document.title = t("app.title");
  }

  const listeners = new Set();

  async function setLanguage(value) {
    setting = value === SYSTEM || CODES.includes(value) ? value : SYSTEM;
    try {
      localStorage.setItem(STORAGE_KEY, setting);
    } catch {
      /* not remembered in private mode */
    }
    code = setting === SYSTEM ? systemLanguage() : setting;
    plural = new Intl.PluralRules(code);
    await load(code);
    apply();
    for (const fn of listeners) fn(code);
  }

  window.addEventListener("languagechange", () => {
    if (setting === SYSTEM) setLanguage(SYSTEM);
  });

  const ready = Promise.all([load("en"), code === "en" ? null : load(code)]).then(() => {
    apply();
    document.documentElement.classList.remove("i18n-wait");
  });

  window.YTDLi18n = {
    LANGUAGES,
    SYSTEM,
    ready,
    t,
    server,
    apply,
    setLanguage,
    systemLanguage,
    onChange: (fn) => listeners.add(fn),
    get code() {
      return code;
    },
    get setting() {
      return setting;
    },
  };
})();
