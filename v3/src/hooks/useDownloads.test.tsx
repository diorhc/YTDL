import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import { Provider, createStore } from "jotai";
import type { ReactNode } from "react";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { toast } from "sonner";
import { downloadsAtom } from "@/store/atoms";
import type { DownloadItem } from "@/lib/tauri";
import { useDownloads, useDownloadsSync } from "./useDownloads";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), info: vi.fn() },
}));

const base: DownloadItem = {
  id: "a",
  url: "https://www.youtube.com/watch?v=a",
  title: "Video A",
  status: "downloading",
  progress: 10,
  createdAt: "2026-12-01T00:00:00Z",
};

function setup(initial: DownloadItem[] = [base]) {
  const calls: Array<{ cmd: string; args: unknown }> = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === "get_downloads") return initial;
      return null;
    },
    { shouldMockEvents: true },
  );
  const store = createStore();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <Provider store={store}>{children}</Provider>
  );
  return { store, wrapper, calls };
}

describe("useDownloadsSync", () => {
  beforeEach(() => vi.clearAllMocks());
  afterEach(() => clearMocks());

  it("loads the list and applies progress / status / error events", async () => {
    const { store, wrapper } = setup();
    renderHook(() => useDownloadsSync(), { wrapper });
    await waitFor(() => expect(store.get(downloadsAtom)).toHaveLength(1));

    await act(() =>
      emit("download-progress", {
        id: "a",
        progress: 55,
        speed: "1MiB/s",
        eta: "00:10",
        status: "downloading",
      }),
    );
    expect(store.get(downloadsAtom)[0].progress).toBe(55);

    await act(() => emit("download-status", { id: "a", status: "paused" }));
    const paused = store.get(downloadsAtom)[0];
    expect(paused.status).toBe("paused");
    expect(paused.speed).toBeUndefined();

    await act(() =>
      emit("download-error", {
        id: "a",
        error: "ERROR: Private video",
        code: "auth_required",
      }),
    );
    expect(store.get(downloadsAtom)[0]).toMatchObject({
      status: "error",
      errorCode: "auth_required",
    });
    expect(toast.error).toHaveBeenCalledTimes(1);
  });

  it("toasts a completed download exactly once even with several consumers", async () => {
    const { store, wrapper } = setup();
    // One sync + several pages using the actions hook (previously each page
    // registered its own listeners and the toast appeared multiple times).
    renderHook(
      () => {
        useDownloadsSync();
        useDownloads();
        useDownloads();
      },
      { wrapper },
    );
    await waitFor(() => expect(store.get(downloadsAtom)).toHaveLength(1));

    await act(() =>
      emit("download-complete", { id: "a", outputPath: "C:/v.mp4" }),
    );
    expect(store.get(downloadsAtom)[0]).toMatchObject({
      status: "completed",
      progress: 100,
      filePath: "C:/v.mp4",
    });
    expect(toast.success).toHaveBeenCalledTimes(1);
  });

  it("removes deleted items and patches background metadata", async () => {
    const { store, wrapper } = setup([base, { ...base, id: "b" }]);
    renderHook(() => useDownloadsSync(), { wrapper });
    await waitFor(() => expect(store.get(downloadsAtom)).toHaveLength(2));

    await act(() => emit("download-updated", { id: "b", title: "Real title" }));
    expect(store.get(downloadsAtom)[1].title).toBe("Real title");

    await act(() => emit("download-removed", { id: "a" }));
    expect(store.get(downloadsAtom).map((d) => d.id)).toEqual(["b"]);
  });
});

describe("useDownloads actions", () => {
  afterEach(() => clearMocks());

  it("passes known metadata to start_download to skip a second fetch", async () => {
    const { wrapper, calls } = setup([]);
    const { result } = renderHook(() => useDownloads(), { wrapper });
    await act(async () => {
      await result.current.startDownload(
        "https://www.youtube.com/watch?v=x",
        "137+140",
        "1080p • MP4",
        { title: "Known", thumbnail: "https://i.ytimg.com/x.jpg" },
      );
    });
    const call = calls.find((c) => c.cmd === "start_download");
    expect(call?.args).toMatchObject({
      formatId: "137+140",
      formatLabel: "1080p • MP4",
      title: "Known",
      thumbnail: "https://i.ytimg.com/x.jpg",
    });
  });
});
