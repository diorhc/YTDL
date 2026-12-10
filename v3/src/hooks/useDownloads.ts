import { useAtom, useSetAtom, useStore } from "jotai";
import { useCallback, useEffect } from "react";
import { commands, events } from "@/lib/tauri";
import type { DownloadItem, DownloadStatus, LiveMode } from "@/lib/tauri";
import { isRunningStatus } from "@/lib/downloadStatus";
import { downloadsAtom, downloadLoadingAtom } from "@/store/atoms";
import { toast } from "sonner";
import i18n from "@/i18n";

const t = (key: string, opts?: Record<string, unknown>) => i18n.t(key, opts);

function patch(
  list: DownloadItem[],
  id: string,
  update: Partial<DownloadItem>,
): DownloadItem[] {
  let changed = false;
  const next = list.map((d) => {
    if (d.id !== id) return d;
    changed = true;
    return { ...d, ...update };
  });
  return changed ? next : list;
}

/**
 * Registers the backend download event listeners and loads the initial list.
 * Mount exactly ONCE (in <App/>): every page reads the shared atom, so
 * toasts are never duplicated and listeners survive page navigation.
 */
export function useDownloadsSync() {
  const store = useStore();
  const setDownloads = useSetAtom(downloadsAtom);
  const setLoading = useSetAtom(downloadLoadingAtom);

  useEffect(() => {
    let disposed = false;
    const unlistenPromises = [
      events.onDownloadProgress((evt) => {
        setDownloads((prev) =>
          patch(prev, evt.id, {
            progress: evt.progress,
            speed: evt.speed,
            eta: evt.eta,
            status: (evt.status as DownloadStatus) || "downloading",
          }),
        );
      }),
      events.onDownloadStatusChange((evt) => {
        const update: Partial<DownloadItem> = { status: evt.status };
        if (!isRunningStatus(evt.status)) {
          update.speed = undefined;
          update.eta = undefined;
        }
        if (evt.status === "queued") update.error = undefined;
        setDownloads((prev) => patch(prev, evt.id, update));
      }),
      events.onDownloadUpdated((evt) => {
        setDownloads((prev) =>
          patch(prev, evt.id, {
            ...(evt.title ? { title: evt.title } : {}),
            ...(evt.thumbnail ? { thumbnail: evt.thumbnail } : {}),
          }),
        );
      }),
      events.onDownloadRemoved((evt) => {
        setDownloads((prev) => prev.filter((d) => d.id !== evt.id));
      }),
      events.onDownloadComplete((evt) => {
        const item = store.get(downloadsAtom).find((d) => d.id === evt.id);
        setDownloads((prev) =>
          patch(prev, evt.id, {
            status: "completed",
            progress: 100,
            filePath: evt.outputPath || undefined,
            fileSize: evt.fileSize || undefined,
            speed: undefined,
            eta: undefined,
          }),
        );
        const path = evt.outputPath;
        toast.success(t("download.completedToast"), {
          description: item?.title,
          // One click to the result instead of hunting for it in the list.
          action: path
            ? {
                label: t("download.openFile"),
                onClick: () => void commands.openPath(path).catch(() => {}),
              }
            : undefined,
        });
      }),
      events.onDownloadError((evt) => {
        setDownloads((prev) =>
          patch(prev, evt.id, {
            status: "error",
            error: evt.error,
            errorCode: evt.code,
            speed: undefined,
            eta: undefined,
          }),
        );
        toast.error(t("download.failedToast", { error: evt.error }));
      }),
    ];

    // Listeners are registered before the initial fetch so no event is lost.
    (async () => {
      try {
        setLoading(true);
        const data = await commands.getDownloads();
        if (!disposed) setDownloads(data);
      } catch (err) {
        console.error("Failed to load downloads:", err);
      } finally {
        if (!disposed) setLoading(false);
      }
    })();

    return () => {
      disposed = true;
      Promise.all(unlistenPromises)
        .then((fns) => fns.forEach((fn) => fn()))
        .catch(() => {});
    };
  }, [store, setDownloads, setLoading]);
}

/** Download state + actions. Safe to call from any number of components. */
export function useDownloads() {
  const [downloads, setDownloads] = useAtom(downloadsAtom);
  const [loading] = useAtom(downloadLoadingAtom);

  const loadDownloads = useCallback(async () => {
    try {
      setDownloads(await commands.getDownloads());
    } catch (err) {
      console.error("Failed to load downloads:", err);
    }
  }, [setDownloads]);

  const startDownload = useCallback(
    async (
      url: string,
      formatId?: string,
      formatLabel?: string,
      meta?: {
        title?: string;
        thumbnail?: string;
        section?: string;
        live?: LiveMode;
        liveChat?: boolean;
        splitMinutes?: number;
      },
    ) => {
      try {
        const id = await commands.startDownload(
          url,
          formatId,
          formatLabel,
          meta,
        );
        await loadDownloads();
        return id;
      } catch (err) {
        toast.error(t("download.startFailedWithError", { error: String(err) }));
        throw err;
      }
    },
    [loadDownloads],
  );

  // Status changes are confirmed by `download-status` events from the backend,
  // so actions only need to surface failures.
  const run = useCallback(async (fn: () => Promise<unknown>) => {
    try {
      await fn();
    } catch (err) {
      toast.error(t("download.actionFailed", { error: String(err) }));
    }
  }, []);

  const pauseDownload = useCallback(
    (id: string) => run(() => commands.pauseDownload(id)),
    [run],
  );
  const resumeDownload = useCallback(
    (id: string) => run(() => commands.resumeDownload(id)),
    [run],
  );
  const cancelDownload = useCallback(
    (id: string) => run(() => commands.cancelDownload(id)),
    [run],
  );
  const retryDownload = useCallback(
    (id: string) => run(() => commands.retryDownload(id)),
    [run],
  );

  const deleteDownload = useCallback(
    async (id: string, deleteFile = false) => {
      try {
        const fileDeleted = await commands.deleteDownload(id, deleteFile);
        setDownloads((prev) => prev.filter((d) => d.id !== id));
        toast.success(
          fileDeleted ? t("download.deletedWithFile") : t("download.deleted"),
        );
      } catch (err) {
        toast.error(t("download.actionFailed", { error: String(err) }));
      }
    },
    [setDownloads],
  );

  const getVideoInfo = useCallback(
    (url: string) => commands.getVideoInfo(url),
    [],
  );

  return {
    downloads,
    loading,
    loadDownloads,
    startDownload,
    pauseDownload,
    resumeDownload,
    cancelDownload,
    retryDownload,
    deleteDownload,
    getVideoInfo,
  };
}
