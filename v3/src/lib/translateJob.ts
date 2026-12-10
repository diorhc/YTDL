import { listen } from "@tauri-apps/api/event";
import { commands } from "@/lib/tauri";
import { runOfflineJob } from "@/lib/offlineTranslate";

/**
 * Starts translating transcript `sourceId` into `code`. The offline engine
 * runs here in the webview (in the background); the others run in Rust.
 * Resolves with the new transcript's id as soon as it exists.
 */
export async function startTranslation(sourceId: string, code: string, english: string) {
  const started = await commands.translateTranscript(sourceId, english, code);
  if (started.offline) {
    const job = started.offline;
    void (async () => {
      let last = 0;
      try {
        const lines = await runOfflineJob(job, (p) => {
          if (p - last >= 2 || p >= 100) {
            last = p;
            void commands.offlineTranslationProgress(started.id, p);
          }
        });
        await commands.finishOfflineTranslation(started.id, sourceId, code, { lines });
      } catch (e) {
        await commands.finishOfflineTranslation(started.id, sourceId, code, {
          error: String(e instanceof Error ? e.message : e),
        });
      }
    })();
  }
  return started;
}

type Progress = { id?: string; status?: string; error?: string; language?: string };

/**
 * Waits until transcript `id` is done (transcription or translation).
 * Listens to progress events and also checks the list every few seconds,
 * so a missed event can't hang the caller.
 */
export function waitForTranscript(
  id: string,
  onProgress?: (percent: number) => void,
): Promise<{ language?: string }> {
  return new Promise((resolve, reject) => {
    let finished = false;
    let unlisten: (() => void) | undefined;
    const done = (fn: () => void) => {
      if (finished) return;
      finished = true;
      clearInterval(timer);
      unlisten?.();
      fn();
    };
    void listen<Progress & { progress?: number }>("transcription-progress", (e) => {
      const p = e.payload;
      if (p.id !== id) return;
      if (typeof p.progress === "number") onProgress?.(p.progress);
      if (p.status === "completed") done(() => resolve({ language: p.language }));
      if (p.status === "error") done(() => reject(new Error(p.error || "failed")));
    }).then((u) => (finished ? u() : (unlisten = u)));
    const timer = setInterval(() => {
      void commands
        .getTranscripts()
        .then((list) => {
          const item = list.find((t) => t.id === id);
          if (item?.status === "completed") done(() => resolve({ language: item.language }));
          if (item?.status === "error") done(() => reject(new Error(item.error || "failed")));
        })
        .catch(() => {});
    }, 5000);
  });
}
