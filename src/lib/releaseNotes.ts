import { TranslationEngine, cleanTranslationText } from "./translationEngine";

export type ReleaseNotesTranslationCacheEntry = {
  sourceId: string;
  version: string;
  language: string;
  original: string;
  translated: string;
  createdAt: string;
};

export type TranslationResult = {
  translated: string;
  usedFallback: boolean;
  error?: string;
  progress?: string;
};

export interface ReleaseNotesTranslator {
  translate(text: string, targetLanguage: string): Promise<string>;
}

export const noOpReleaseNotesTranslator: ReleaseNotesTranslator = {
  async translate(text: string): Promise<string> {
    return text;
  },
};

// v2: earlier entries contain byte-fallback mojibake (emojis), so they are ignored.
const cachePrefix = "updainium.releaseNotes.translation.v2.";

function cacheKey(sourceId: string, version: string, language: string): string {
  return `${cachePrefix}${sourceId}:${version}:${language}`;
}

export function getCachedReleaseNotesTranslation(
  sourceId: string,
  version: string,
  language: string,
): ReleaseNotesTranslationCacheEntry | undefined {
  try {
    const raw = localStorage.getItem(cacheKey(sourceId, version, language));
    if (!raw) return undefined;
    const parsed = JSON.parse(raw) as ReleaseNotesTranslationCacheEntry;
    if (parsed.original && parsed.translated && parsed.language === language) return parsed;
  } catch {}
  return undefined;
}

export function clearReleaseNotesTranslationCache(): number {
  let removed = 0;
  try {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith(cachePrefix)) {
        localStorage.removeItem(key);
        removed++;
      }
    }
  } catch {}
  return removed;
}

export function setCachedReleaseNotesTranslation(entry: ReleaseNotesTranslationCacheEntry): void {
  try {
    localStorage.setItem(cacheKey(entry.sourceId, entry.version, entry.language), JSON.stringify(entry));
  } catch {}
}

// Track loaded engines by language pair (in-memory, per-session)
const engineCache = new Map<string, TranslationEngine>();

// Persist downloaded language pairs across sessions so isTranslationModelLoaded works after app restart
const DOWNLOADED_PAIRS_KEY = "updainium.translated.pairs";
function getDownloadedPairs(): Set<string> {
  try {
    const stored = localStorage.getItem(DOWNLOADED_PAIRS_KEY);
    return stored ? new Set(JSON.parse(stored)) : new Set();
  } catch {
    return new Set();
  }
}
function saveDownloadedPairs(pairs: Set<string>): void {
  try {
    localStorage.setItem(DOWNLOADED_PAIRS_KEY, JSON.stringify([...pairs]));
  } catch {}
}

export function isTranslationModelLoaded(sourceLanguage: string, targetLanguage: string): boolean {
  const key = `${sourceLanguage}-${targetLanguage}`;
  // Check both in-memory cache and persisted state
  return engineCache.has(key) || getDownloadedPairs().has(key);
}

export async function preloadTranslationModel(
  sourceLanguage: string,
  targetLanguage: string,
  onProgress?: (status: string) => void,
): Promise<void> {
  if (sourceLanguage === targetLanguage) return;

  const engineKey = `${sourceLanguage}-${targetLanguage}`;
  if (engineCache.has(engineKey)) return;

  try {
    const engine = new TranslationEngine();
    onProgress?.("Downloading translation model...");
    await engine.load(sourceLanguage, targetLanguage, (name, done, total) => {
      if (total) {
        const pct = Math.round((done / total) * 100);
        onProgress?.(`Downloading ${name}: ${pct}%`);
      } else {
        onProgress?.(`Downloading ${name}...`);
      }
    });
    engineCache.set(engineKey, engine);
    // Persist that this language pair has been downloaded
    const pairs = getDownloadedPairs();
    pairs.add(engineKey);
    saveDownloadedPairs(pairs);
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    onProgress?.(`Model download failed: ${detail}`);
    throw error;
  }
}

export async function translateReleaseNotes(
  text: string,
  targetLanguage: string,
  sourceId: string,
  version: string,
  sourceLanguage: string = "en",
  onProgress?: (status: string) => void,
): Promise<TranslationResult> {
  // Check cache first
  const cached = getCachedReleaseNotesTranslation(sourceId, version, targetLanguage);
  if (cached && cached.original === text) {
    return { translated: cleanTranslationText(cached.translated), usedFallback: cached.translated === text };
  }

  // Don't translate if source and target are the same
  if (sourceLanguage === targetLanguage) {
    return { translated: text, usedFallback: false };
  }

  try {
    const engineKey = `${sourceLanguage}-${targetLanguage}`;
    let engine = engineCache.get(engineKey);

    if (!engine) {
      engine = new TranslationEngine();
      onProgress?.("Downloading translation model...");
      await engine.load(sourceLanguage, targetLanguage, (name, done, total) => {
        if (total) {
          const pct = Math.round((done / total) * 100);
          onProgress?.(`Downloading ${name}: ${pct}%`);
        } else {
          onProgress?.(`Downloading ${name}...`);
        }
      });
      engineCache.set(engineKey, engine);
    }

    onProgress?.("Translating...");
    // Preserve markdown image references before translating,
    // then restore them after so the translated text keeps image links.
    const [cleanText, imagePlaceholders] = preserveImageReferences(text);
    const translated = cleanTranslationText(await engine.translate(cleanText));
    const finalTranslated = restoreImageReferences(translated, imagePlaceholders);

    const entry: ReleaseNotesTranslationCacheEntry = {
      sourceId,
      version,
      language: targetLanguage,
      original: text,
      translated: finalTranslated,
      createdAt: new Date().toISOString(),
    };
    setCachedReleaseNotesTranslation(entry);

    return { translated: finalTranslated, usedFallback: false };
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    onProgress?.(`Translation failed: ${detail}`);
    return { translated: text, usedFallback: true, error: detail };
  }
}

// Preserve markdown image references during translation.
// Bergamot WASM doesn't handle markdown image syntax like ![alt](url),
// so we temporarily replace them with placeholders, translate, then restore.
function preserveImageReferences(text: string): [string, string[]] {
  // Match markdown image syntax: ![alt text](url) or ![alt](url)
  const imageRegex = /!\[[^\]]*\]\([^)]*\)/g;
  const placeholders: string[] = [];
  const placeholderRegex = /!\[[^\]]*\]\([^)]*\)/g;

  let result = text;
  let match;
  while ((match = placeholderRegex.exec(text)) !== null) {
    const placeholder = `__IMG_PLACEHOLDER_${placeholders.length}__`;
    placeholders.push(match[0]);
    result = result.replace(match[0], placeholder);
  }

  return [result, placeholders];
}

function restoreImageReferences(translated: string, placeholders: string[]): string {
  let result = translated;
  for (let i = placeholders.length - 1; i >= 0; i--) {
    result = result.replace(`__IMG_PLACEHOLDER_${i}__`, placeholders[i]);
  }
  return result;
}

export function preferredReleaseNotesLanguage(): string {
  try {
    return (navigator.language || "en").split("-")[0] || "en";
  } catch {
    return "en";
  }
}


