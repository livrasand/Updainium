import { writable } from "svelte/store";

export type Locale = string;

const STORAGE_KEY = "updainium.locale";

interface LocaleMeta {
  code?: string;
  nativeName?: string;
  englishName?: string;
}

interface LocaleEntry {
  value: Locale;
  label: string;
  englishName: string;
}

type LocaleModule = { default?: Record<string, unknown> } | Record<string, unknown>;

let discoveredModules: Record<string, LocaleModule> = {};
try {
  discoveredModules = import.meta.glob("../locales/*.json", { eager: true }) as Record<string, LocaleModule>;
} catch {
  discoveredModules = {};
}

if (Object.keys(discoveredModules).length === 0 && typeof process !== "undefined") {
  try {
    const getBuiltinModule = (process as { getBuiltinModule?: (name: string) => unknown }).getBuiltinModule;
    if (typeof getBuiltinModule === "function") {
      const fs = getBuiltinModule("node:fs") as typeof import("node:fs");
      const path = getBuiltinModule("node:path") as typeof import("node:path");
      const url = getBuiltinModule("node:url") as typeof import("node:url");
      const dir = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), "../locales");
      for (const file of fs.readdirSync(dir)) {
        if (!file.endsWith(".json")) continue;
        const fullPath = path.join(dir, file);
        const code = file.replace(/\.json$/, "");
        discoveredModules[`../locales/${file}`] = { default: JSON.parse(fs.readFileSync(fullPath, "utf-8")) };
      }
    }
  } catch {
  }
}

function normalizeDictionary(moduleValue: LocaleModule): Record<string, unknown> {
  if (moduleValue && typeof moduleValue === "object" && "default" in (moduleValue as Record<string, unknown>)) {
    return ((moduleValue as { default?: Record<string, unknown> }).default ?? {}) as Record<string, unknown>;
  }
  return (moduleValue ?? {}) as Record<string, unknown>;
}

function readMeta(dictionary: Record<string, unknown>, fallbackCode: string): LocaleMeta {
  const meta = dictionary._locale;
  if (meta && typeof meta === "object") {
    return meta as LocaleMeta;
  }
  return { code: fallbackCode, nativeName: fallbackCode, englishName: fallbackCode };
}

function buildLocaleData(): {
  dictionaries: Record<Locale, Record<string, unknown>>;
  locales: LocaleEntry[];
  codes: string[];
} {
  const dictionaries: Record<Locale, Record<string, unknown>> = {};
  const locales: LocaleEntry[] = [];

  const moduleEntries = Object.entries(discoveredModules);
  for (const [path, moduleValue] of moduleEntries) {
    const code = path.match(/\/([^/]+)\.json$/)?.[1];
    if (!code) continue;
    const dictionary = normalizeDictionary(moduleValue);
    dictionaries[code] = dictionary;
    const meta = readMeta(dictionary, code);
    locales.push({
      value: code,
      label: meta.nativeName || meta.code || code,
      englishName: meta.englishName || meta.code || code,
    });
  }

  locales.sort((a, b) => a.value.localeCompare(b.value));
  return { dictionaries, locales, codes: locales.map((item) => item.value) };
}

const { dictionaries, locales: discoveredLocales, codes: localeCodes } = buildLocaleData();

export const locales: { value: Locale; label: string }[] = discoveredLocales.map((item) => ({
  value: item.value,
  label: item.label,
}));

function getInitialLocale(): Locale {
  if (typeof localStorage === "undefined") return localeCodes[0] ?? "en";
  const saved = localStorage.getItem(STORAGE_KEY);
  if (saved && localeCodes.includes(saved)) return saved;
  if (typeof navigator !== "undefined") {
    const browser = navigator.language.slice(0, 2).toLowerCase();
    if (localeCodes.includes(browser)) return browser;
  }
  return localeCodes[0] ?? "en";
}

export const locale = writable<Locale>(getInitialLocale());

export async function initI18n(): Promise<void> {
  return;
}

function lookup(dict: Record<string, unknown>, key: string): string | undefined {
  const parts = key.split(".");
  let current: unknown = dict;
  for (const part of parts) {
    if (current && typeof current === "object" && part in (current as Record<string, unknown>)) {
      current = (current as Record<string, unknown>)[part];
    } else {
      return undefined;
    }
  }
  return typeof current === "string" ? current : undefined;
}

export function t(key: string, params?: Record<string, unknown> | Locale): string {
  let currentLocale: Locale | undefined;
  let variables: Record<string, unknown> | undefined;
  if (typeof params === "string") {
    currentLocale = params;
  } else if (params && typeof params === "object") {
    variables = params as Record<string, unknown>;
  }
  const active = currentLocale ?? getLocale();
  const dict = dictionaries[active] ?? dictionaries[localeCodes[0] ?? "en"];
  let value = lookup(dict, key) ?? lookup(dictionaries[localeCodes[0] ?? "en"], key) ?? key;
  if (variables) {
    value = value.replace(/\{(\w+)\}/g, (match, name) => {
      const replacement = variables?.[name];
      return replacement == null ? match : String(replacement);
    });
  }
  return value;
}

export function getLocale(): Locale {
  let value: Locale = localeCodes[0] ?? "en";
  locale.subscribe((v) => (value = v))();
  return value;
}

locale.subscribe((value) => {
  if (typeof localStorage !== "undefined") {
    localStorage.setItem(STORAGE_KEY, value);
  }
});
