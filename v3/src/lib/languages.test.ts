import { describe, expect, it } from "vitest";
import en from "@/locales/en.json";
import {
  LANGUAGE_CODES,
  isRtl,
  matchLanguage,
  resolveLanguageSetting,
  resolveSystemLanguage,
} from "./languages";

describe("matchLanguage", () => {
  it.each([
    ["en-US", "en"],
    ["de-AT", "de"],
    ["ru", "ru"],
    ["pt-PT", "pt-BR"],
    ["pt_BR", "pt-BR"],
    ["zh-CN", "zh-CN"],
    ["zh-SG", "zh-CN"],
    ["zh-Hans", "zh-CN"],
    ["zh-TW", "zh-TW"],
    ["zh-HK", "zh-TW"],
    ["zh-Hant-HK", "zh-TW"],
    ["be-BY", "ru"],
    ["FA-ir", "fa"],
  ])("%s → %s", (tag, expected) => {
    expect(matchLanguage(tag)).toBe(expected);
  });

  it("returns null for languages without a translation", () => {
    expect(matchLanguage("sw-KE")).toBeNull();
  });
});

describe("resolveSystemLanguage", () => {
  it("takes the first supported language from the preference list", () => {
    expect(resolveSystemLanguage(["sw", "uk-UA", "en"])).toBe("uk");
  });

  it("falls back to English", () => {
    expect(resolveSystemLanguage(["sw", "am"])).toBe("en");
    expect(resolveSystemLanguage([])).toBe("en");
  });
});

describe("resolveLanguageSetting", () => {
  it("passes explicit codes through", () => {
    expect(resolveLanguageSetting("ja")).toBe("ja");
  });

  it("treats system and unknown values as 'follow the OS'", () => {
    const system = resolveSystemLanguage();
    expect(resolveLanguageSetting("system")).toBe(system);
    expect(resolveLanguageSetting(undefined)).toBe(system);
  });
});

describe("isRtl", () => {
  it("flags Arabic and Persian only", () => {
    expect(LANGUAGE_CODES.filter(isRtl).sort()).toEqual(["ar", "fa"]);
  });
});

// Every language in the picker must ship a complete translation file with
// the same keys and placeholders as English.
type Tree = { [key: string]: string | Tree };

function flatten(tree: Tree, prefix = ""): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(tree)) {
    const path = prefix ? `${prefix}.${key}` : key;
    if (typeof value === "string") out[path] = value;
    else Object.assign(out, flatten(value, path));
  }
  return out;
}

const placeholders = (s: string) =>
  (s.match(/\{\{\s*\w+\s*\}\}/g) ?? []).map((p) => p.replace(/\s/g, "")).sort();

const locales = import.meta.glob<{ default: Tree }>("../locales/*.json", {
  eager: true,
});

describe("locale files", () => {
  const base = flatten(en as Tree);

  it("exist for every listed language", () => {
    const files = Object.keys(locales)
      .map((p) => p.replace(/^.*\/(.+)\.json$/, "$1"))
      .sort();
    expect(files).toEqual([...LANGUAGE_CODES].sort());
  });

  it.each(LANGUAGE_CODES.filter((c) => c !== "en"))(
    "%s has the same keys and placeholders as English",
    (code) => {
      const strings = flatten(locales[`../locales/${code}.json`].default);
      expect(Object.keys(strings).sort()).toEqual(Object.keys(base).sort());
      for (const [key, value] of Object.entries(base)) {
        expect(placeholders(strings[key]), `${code}: ${key}`).toEqual(
          placeholders(value),
        );
      }
    },
  );
});
