/// <reference lib="webworker" />
// Runs the fxtranslate WASM engine off the UI thread so translating never freezes the app.
import { init, Translator } from "./fxtranslateWasm.js";
import { cleanTranslationText } from "./translationEngine";

type ModelLeg = { model: Uint8Array; srcVocab: Uint8Array; trgVocab: Uint8Array };
type WorkerRequest =
  | { type: "load"; id: number; key: string; legs: ModelLeg[] }
  | { type: "translate"; id: number; key: string; text: string };

const pipelines = new Map<string, InstanceType<typeof Translator>[]>();
let wasmReady: Promise<unknown> | null = null;

function ensureWasm(): Promise<unknown> {
  wasmReady ??= init("/wasm/fxtranslate_wasm_bg.wasm");
  return wasmReady;
}

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const request = event.data;
  try {
    await ensureWasm();
    if (request.type === "load") {
      if (!pipelines.has(request.key)) {
        pipelines.set(
          request.key,
          request.legs.map((leg) => new Translator(leg.model, leg.srcVocab, leg.trgVocab)),
        );
      }
      self.postMessage({ id: request.id, ok: true });
      return;
    }
    const translators = pipelines.get(request.key);
    if (!translators) throw new Error(`Translator not loaded: ${request.key}`);
    let text = request.text;
    // Pivot pairs (e.g. es->de via en) run each leg in order.
    for (const translator of translators) text = translator.translate_long(text);
    self.postMessage({ id: request.id, ok: true, text: cleanTranslationText(text) });
  } catch (error) {
    self.postMessage({
      id: request.id,
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    });
  }
};
