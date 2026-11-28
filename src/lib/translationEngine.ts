const PROD_ENDPOINT = "https://firefox.settings.services.mozilla.com";
const COLLECTION = "translations-models-v2";
const CDN_ROOT = "https://firefox-settings-attachments.cdn.mozilla.net";
const SUPPORTED_MAJOR = 3;

// --- IndexedDB cache for model files ---

const DB_NAME = "updainium-translation-models";
const DB_VERSION = 2;
const STORE_NAME = "files";

function openDB(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME);
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function getCachedFile(key: string): Promise<Uint8Array | null> {
  try {
    const db = await openDB();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readonly");
      const store = tx.objectStore(STORE_NAME);
      const req = store.get(key);
      req.onsuccess = () => resolve(req.result ?? null);
      req.onerror = () => reject(req.error);
    });
  } catch {
    return null;
  }
}

async function setCachedFile(key: string, data: Uint8Array): Promise<void> {
  try {
    const db = await openDB();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readwrite");
      const store = tx.objectStore(STORE_NAME);
      const req = store.put(data, key);
      req.onsuccess = () => resolve();
      req.onerror = () => reject(req.error);
    });
  } catch {}
}

// --- Remote Settings ---

export async function fetchRecords(): Promise<string> {
  const url = `${PROD_ENDPOINT}/v1/buckets/main/collections/${COLLECTION}/records`;
  const res = await fetch(url);
  if (!res.ok) throw new Error(`Failed to fetch records: ${res.status}`);
  return await res.text();
}

export function parseRecords(body: string): any[] {
  const data = JSON.parse(body);
  const records = data.data || data;
  const result: any[] = [];
  for (const r of records) {
    const location = r.attachment?.location ?? r.location;
    if (!r.name || !r.fileType || !r.sourceLanguage || !r.targetLanguage || !r.version || !location) continue;
    const versionKey = r.version.split(".").map((p: string) => parseInt(p, 10) || 0);
    if (versionKey[0] !== SUPPORTED_MAJOR) continue;
    result.push({
      name: r.name,
      fileType: r.fileType,
      sourceLanguage: r.sourceLanguage,
      targetLanguage: r.targetLanguage,
      version: r.version,
      architecture: r.architecture ?? null,
      decompressedHash: r.decompressedHash ?? r.attachment?.hash ?? null,
      location: location,
    });
  }
  return result;
}

export function resolveRoute(body: string, src: string, trg: string): { kind: string; src?: string; trg?: string; pivot?: string } {
  const records = parseRecords(body);
  // Check if direct model exists
  const hasDirect = records.some(r => r.fileType === "model" && r.sourceLanguage === src && r.targetLanguage === trg);
  if (hasDirect) {
    return { kind: "direct", src, trg };
  }
  // Check pivot through English
  const hasLeg1 = records.some(r => r.fileType === "model" && r.sourceLanguage === src && r.targetLanguage === "en");
  const hasLeg2 = records.some(r => r.fileType === "model" && r.sourceLanguage === "en" && r.targetLanguage === trg);
  if (hasLeg1 && hasLeg2 && src !== "en" && trg !== "en") {
    return { kind: "pivot", src, trg, pivot: "en" };
  }
  throw new Error(`No route found for ${src} -> ${trg}`);
}

function cdnUrl(location: string): string {
  return `${CDN_ROOT}/${location}`;
}

function versionKey(v: string): number[] {
  return v.split(".").map((p) => {
    const n = parseInt(p, 10);
    return isNaN(n) ? 0 : n;
  });
}

function compareVersionKey(a: number[], b: number[]): number {
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i++) {
    if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1;
  }
  return a.length - b.length;
}

function versionSupported(version: string): boolean {
  return versionKey(version)[0] === SUPPORTED_MAJOR;
}

function pick(records: any[], fileType: string, src: string, trg: string): any | undefined {
  let best: any;
  let bestKey: number[] | undefined;
  for (const r of records) {
    if (r.fileType !== fileType || r.sourceLanguage !== src || r.targetLanguage !== trg || !versionSupported(r.version)) continue;
    const key = versionKey(r.version);
    if (best === undefined || compareVersionKey(key, bestKey!) > 0) {
      best = r;
      bestKey = key;
    }
  }
  return best;
}

async function downloadAndDecompressModel(
  url: string,
  expectedHash: string | null,
): Promise<Uint8Array> {
  const { invoke } = await import("@tauri-apps/api/core");
  const bytes = await invoke<ArrayBuffer>("download_and_decompress_model", { url, expected_hash: expectedHash });
  return new Uint8Array(bytes);
}

async function downloadFile(url: string): Promise<Uint8Array> {
  const { invoke } = await import("@tauri-apps/api/core");
  const bytes = await invoke<ArrayBuffer>("download_and_decompress_model", { url, expected_hash: null });
  return new Uint8Array(bytes);
}

async function sha256Hex(data: Uint8Array): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", data as BufferSource);
  return Array.from(new Uint8Array(hash)).map(b => b.toString(16).padStart(2, "0")).join("");
}

async function ensureFile(record: any, onProgress?: (done: number, total?: number) => void): Promise<Uint8Array> {
  const cacheKey = `${record.sourceLanguage}-${record.targetLanguage}/${record.name}`;
  const cached = await getCachedFile(cacheKey);
  if (cached) {
    // Verify hash if available
    if (record.decompressedHash) {
      const got = await sha256Hex(cached);
      if (got === record.decompressedHash) return cached;
    } else {
      return cached;
    }
  }

  // Download and decompress using Rust backend (zstd)
  const url = cdnUrl(record.location);
  const expected = record.decompressedHash ?? null;
  console.log(`Downloading+decompressing ${record.name}: expected hash ${expected}`);
  const bytes = await downloadAndDecompressModel(url, expected);
  console.log(`Downloaded+decompressed ${record.name}: ${bytes.length} bytes`);

  // Cache
  await setCachedFile(cacheKey, bytes);
  return bytes;
}

async function ensureModel(
  records: any[],
  src: string,
  trg: string,
  onProgress?: (name: string, done: number, total?: number) => void,
): Promise<{ model: Uint8Array; srcVocab: Uint8Array; trgVocab: Uint8Array; lex?: Uint8Array }> {
  const modelRecord = pick(records, "model", src, trg);
  if (!modelRecord) throw new Error(`no model for ${src}-${trg}`);

  const modelBytes = await ensureFile(modelRecord, (done, total) => onProgress?.(modelRecord.name, done, total));

  let srcVocab: Uint8Array;
  let trgVocab: Uint8Array;
  const shared = pick(records, "vocab", src, trg);
  if (shared) {
    const vocabBytes = await ensureFile(shared, (done, total) => onProgress?.(shared.name, done, total));
    srcVocab = vocabBytes;
    trgVocab = vocabBytes;
  } else {
    const sv = pick(records, "srcvocab", src, trg);
    if (!sv) throw new Error(`no vocab/srcvocab for ${src}-${trg}`);
    const tv = pick(records, "trgvocab", src, trg);
    if (!tv) throw new Error(`no trgvocab for ${src}-${trg}`);
    srcVocab = await ensureFile(sv, (done, total) => onProgress?.(sv.name, done, total));
    trgVocab = await ensureFile(tv, (done, total) => onProgress?.(tv.name, done, total));
  }

  const lexRecord = pick(records, "lex", src, trg);
  const lex = lexRecord ? await ensureFile(lexRecord, (done, total) => onProgress?.(lexRecord.name, done, total)) : undefined;

  return { model: modelBytes, srcVocab, trgVocab, lex };
}

// --- Translation worker (WASM runs off the UI thread) ---

let worker: Worker | null = null;
let nextRequestId = 1;
const pendingRequests = new Map<number, { resolve: (value: any) => void; reject: (error: Error) => void }>();

function getWorker(): Worker {
  if (!worker) {
    worker = new Worker(new URL("./translationWorker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (event: MessageEvent) => {
      const { id, ok, error, ...rest } = event.data;
      const pending = pendingRequests.get(id);
      if (!pending) return;
      pendingRequests.delete(id);
      if (ok) pending.resolve(rest);
      else pending.reject(new Error(error));
    };
    worker.onerror = (event: ErrorEvent) => {
      const error = new Error(event.message || "Translation worker crashed");
      for (const pending of pendingRequests.values()) pending.reject(error);
      pendingRequests.clear();
      worker?.terminate();
      worker = null;
    };
  }
  return worker;
}

function callWorker(message: Record<string, unknown>): Promise<any> {
  return new Promise((resolve, reject) => {
    const id = nextRequestId++;
    pendingRequests.set(id, { resolve, reject });
    getWorker().postMessage({ ...message, id });
  });
}

// --- Translator class ---

export class TranslationEngine {
  private key: string | null = null;
  private pivot: string | undefined;

  // Model download and caching stay on the main thread (they need Tauri invoke);
  // the WASM translator is built and run inside the worker.
  async load(src: string, trg: string, onProgress?: (name: string, done: number, total?: number) => void): Promise<void> {
    const body = await fetchRecords();
    const route = resolveRoute(body, src, trg);
    const records = parseRecords(body);
    const legs: [string, string][] =
      route.kind === "pivot" ? [[route.src!, route.pivot!], [route.pivot!, route.trg!]] : [[route.src!, route.trg!]];
    const models: { model: Uint8Array; srcVocab: Uint8Array; trgVocab: Uint8Array }[] = [];
    for (const [legSrc, legTrg] of legs) {
      models.push(await ensureModel(records, legSrc, legTrg, onProgress));
    }
    const key = `${src}-${trg}`;
    await callWorker({ type: "load", key, legs: models });
    this.key = key;
    this.pivot = route.kind === "pivot" ? route.pivot : undefined;
  }

  async translate(text: string): Promise<string> {
    if (!this.key) throw new Error("Translator not loaded");
    const { text: translated } = await callWorker({ type: "translate", key: this.key, text });
    return translated;
  }

  getPivot(): string | undefined {
    return this.pivot;
  }
}

/**
 * Limpia secuencias de byte-fallback que el modelo emite cuando no conoce un
 * carácter (ej. emojis). Cada `<0xHH>` es un byte UTF-8, así que las secuencias
 * consecutivas se decodifican juntas: `<0xF0><0x9F><0x96><0xA4>` → 🖤.
 * Decodificar cada byte por separado produciría mojibake (ð¤).
 */
export function cleanTranslationText(text: string): string {
  return text.replace(/(?:<0x[0-9a-fA-F]{2}>)+/g, (run) => {
    const bytes = Array.from(run.matchAll(/<0x([0-9a-fA-F]{2})>/g), (m) => parseInt(m[1], 16));
    return new TextDecoder("utf-8").decode(new Uint8Array(bytes));
  });
}
