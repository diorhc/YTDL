/**
 * Offline translation with Bergamot (the engine behind Firefox
 * translations), running in a Web Worker. Model files come from the Rust
 * side (`translation_model_file`), which downloads them once, checks their
 * SHA-256 and keeps them in the app data folder.
 *
 * The worker files are copied from @browsermt/bergamot-translator into
 * public/bergamot by scripts/copy-bergamot.mjs (MPL-2.0).
 */
import { invoke } from "@tauri-apps/api/core";

export type OfflineModelFile = { name: string; expectedSha256Hash: string; size: number };
export type OfflineModel = {
  from: string;
  to: string;
  files: Record<string, OfflineModelFile>;
  config: Record<string, unknown>;
};
export type OfflineJob = { models: OfflineModel[]; lines: string[] };

type Pending = { resolve: (v: unknown) => void; reject: (e: Error) => void };

/** Lines per worker call: big enough to be fast, small enough for progress. */
const CHUNK = 24;

class BergamotWorker {
  private worker: Worker;
  private serial = 0;
  private pending = new Map<number, Pending>();
  private loaded = new Set<string>();
  ready: Promise<unknown>;

  constructor() {
    this.worker = new Worker(new URL("bergamot/translator-worker.js", document.baseURI));
    this.worker.addEventListener("message", ({ data }) => {
      const p = this.pending.get(data.id);
      if (!p) return;
      this.pending.delete(data.id);
      if (data.error) p.reject(Object.assign(new Error(data.error.message), { name: data.error.name }));
      else p.resolve(data.result);
    });
    this.worker.addEventListener("error", (e) => {
      const err = new Error(e.message || "worker_failed");
      this.pending.forEach((p) => p.reject(err));
      this.pending.clear();
    });
    this.ready = this.call("initialize", { cacheSize: 0, useNativeIntGemm: false });
  }

  call(name: string, ...args: unknown[]): Promise<unknown> {
    const id = ++this.serial;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.worker.postMessage({ id, name, args });
    });
  }

  async load(model: OfflineModel, onBytes: (n: number) => void) {
    const key = `${model.from}${model.to}`;
    if (this.loaded.has(key)) return;
    const get = async (part: string) => {
      const f = model.files[part];
      if (!f) return null;
      const buf = await invoke<ArrayBuffer>("translation_model_file", {
        url: f.name,
        sha256: f.expectedSha256Hash,
      });
      onBytes(f.size || buf.byteLength);
      return buf;
    };
    const [modelBuf, lex, vocab, src, trg] = await Promise.all(
      ["model", "lex", "vocab", "srcvocab", "trgvocab"].map(get),
    );
    const vocabs = vocab ? [vocab] : [src, trg];
    if (!modelBuf || !lex || vocabs.some((v) => !v)) throw new Error("bad_model");
    await this.ready;
    await this.call(
      "loadTranslationModel",
      { from: model.from, to: model.to },
      { model: modelBuf, shortlist: lex, vocabs, qualityModel: null, config: model.config },
    );
    this.loaded.add(key);
  }

  async translate(models: OfflineModel[], texts: string[]): Promise<string[]> {
    const out = (await this.call("translate", {
      models: models.map(({ from, to }) => ({ from, to })),
      texts: texts.map((text) => ({ text, html: false, qualityScores: false })),
    })) as { target: { text: string } }[];
    return out.map((r) => r.target.text);
  }
}

let shared: BergamotWorker | null = null;

/** Total download size of a job's models (for the progress bar). */
export function modelBytes(models: OfflineModel[]): number {
  return models.reduce(
    (sum, m) => sum + Object.values(m.files).reduce((s, f) => s + (f.size || 0), 0),
    0,
  );
}

/**
 * Translates `job.lines`; blank lines stay blank. `onProgress` gets 0–100:
 * the first 30 % is loading models, the rest is translating.
 */
export async function runOfflineJob(
  job: OfflineJob,
  onProgress: (percent: number) => void,
): Promise<string[]> {
  shared ??= new BergamotWorker();
  const worker = shared;
  const total = Math.max(modelBytes(job.models), 1);
  let got = 0;
  for (const m of job.models) {
    await worker.load(m, (n) => {
      got += n;
      onProgress(Math.min(30, (got / total) * 30));
    });
  }
  onProgress(30);

  const out = job.lines.slice();
  const todo = job.lines.map((l, i) => [l, i] as const).filter(([l]) => l.trim() !== "");
  for (let i = 0; i < todo.length; i += CHUNK) {
    const chunk = todo.slice(i, i + CHUNK);
    const translated = await worker.translate(
      job.models,
      chunk.map(([l]) => l),
    );
    chunk.forEach(([, idx], k) => (out[idx] = translated[k] ?? ""));
    onProgress(30 + ((i + chunk.length) / todo.length) * 70);
  }
  return out;
}
