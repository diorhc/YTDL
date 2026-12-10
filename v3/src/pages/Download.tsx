import { PageHeader } from "@/components/layout/PageHeader";
import React, {
  useState,
  useCallback,
  useMemo,
  useEffect,
  useRef,
  memo,
} from "react";
import { useTranslation } from "react-i18next";
import { TrimRange } from "@/components/TrimRange";
import { LivePanel, type LiveExtras } from "@/components/LivePanel";
import {
  canPause,
  isActiveStatus,
  isIndeterminateStatus,
  isRunningStatus,
} from "@/lib/downloadStatus";
import { useAtom } from "jotai";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/tabs";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  Download as DownloadIcon,
  ClipboardPaste,
  ExternalLink,
  FolderOpen,
  Trash2,
  RotateCcw,
  Pause,
  Play,
  X,
  FileVideo,
  Zap,
  Loader2,
  Music,
  List,
  Search,
  PauseCircle,
  PlayCircle,
  XCircle,
  Rss,
  SlidersHorizontal,
} from "lucide-react";
import { formatBytes, formatDuration, cn } from "@/lib/utils";
import { useDownloads } from "@/hooks/useDownloads";
import {
  videoInfoAtom,
  showQualityDialogAtom,
  pendingUrlAtom,
  sharedUrlAtom,
} from "@/store/atoms";
import type {
  DownloadItem,
  LiveMode,
  VideoInfo,
  VideoFormat,
} from "@/lib/tauri";
import { PlaylistDownload } from "@/components/PlaylistDownload";
import { DownloadErrorBlock } from "@/components/DownloadErrorBlock";
import { StatusBadge } from "@/components/StatusBadge";
import { detectLinkKind, displayTitle, shortLink } from "@/lib/links";
import { DownloadContextMenu } from "@/components/DownloadContextMenu";
import { AutoSubsPanel } from "@/components/AutoSubsPanel";
import { lastAutoSubs, planAutoSubs, rememberAutoSubs, type AutoSubsPlan } from "@/lib/autoSubs";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  withGroupHeaders,
  type HistoryGroup,
  type HistoryRow,
} from "@/lib/historyGroups";
import { EmptyState } from "@/components/EmptyState";
import { RowSkeleton } from "@/components/ui/skeleton";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Checkbox } from "@/components/ui/checkbox";
import { AnimatePresence, m } from "motion/react";
import { commands } from "@/lib/tauri";
import { toast } from "sonner";

type FilterTab = "all" | "active" | "completed" | "error";
type DownloadTab = "single" | "playlist";
type SourceFilter = "all" | "single" | "playlist";

export function DownloadPage() {
  const { t } = useTranslation();
  const [url, setUrl] = useState("");
  // Link found in the clipboard when the window gets focus (offered, never auto-pasted)
  const [clipboardLink, setClipboardLink] = useState<string | null>(null);
  const dismissedClipboard = useRef<string | null>(null);
  const [playlistHandoff, setPlaylistHandoff] = useState<string>();
  const linkKind = useMemo(() => detectLinkKind(url), [url]);
  // Link shared from another app (Android "Share → YTDL")
  const [sharedUrl, setSharedUrl] = useAtom(sharedUrlAtom);
  useEffect(() => {
    if (!sharedUrl) return;
    setUrl(sharedUrl);
    setDownloadTab("single");
    setSharedUrl(null);
  }, [sharedUrl, setSharedUrl]);
  const [searchQuery, setSearchQuery] = useState("");
  const [fetchingInfo, setFetchingInfo] = useState(false);
  const [filterTab, setFilterTab] = useState<FilterTab>("all");
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>("all");
  const [downloadTab, setDownloadTab] = useState<DownloadTab>("single");
  const [videoInfo, setVideoInfo] = useAtom(videoInfoAtom);
  const [showQuality, setShowQuality] = useAtom(showQualityDialogAtom);
  const [pendingUrl, setPendingUrl] = useAtom(pendingUrlAtom);
  const [pendingDelete, setPendingDelete] = useState<DownloadItem | null>(null);
  const [deleteAlsoFile, setDeleteAlsoFile] = useState(false);

  const {
    downloads,
    loading,
    startDownload,
    pauseDownload,
    resumeDownload,
    cancelDownload,
    retryDownload,
    deleteDownload,
    getVideoInfo,
  } = useDownloads();

  // Search and filter downloads
  const filteredDownloads = useMemo(() => {
    let result = downloads;

    // Apply source filter
    if (sourceFilter !== "all") {
      // RSS auto-downloads are single videos for filtering purposes.
      result = result.filter(
        (d) =>
          (d.source === "playlist" ? "playlist" : "single") === sourceFilter,
      );
    }

    // Apply search filter
    if (searchQuery.trim()) {
      const query = searchQuery.toLowerCase();
      result = result.filter(
        (d) =>
          d.title.toLowerCase().includes(query) ||
          d.url.toLowerCase().includes(query),
      );
    }

    // Apply status filter
    switch (filterTab) {
      case "active":
        return result.filter(
          (d) => isActiveStatus(d.status),
        );
      case "completed":
        return result.filter((d) => d.status === "completed");
      case "error":
        return result.filter(
          (d) => d.status === "error" || d.status === "cancelled",
        );
      default:
        return result;
    }
  }, [downloads, searchQuery, filterTab, sourceFilter]);

  // Source counts
  const sourceCounts = useMemo(
    () => ({
      all: downloads.length,
      single: downloads.filter((d) => d.source !== "playlist").length,
      playlist: downloads.filter((d) => d.source === "playlist").length,
    }),
    [downloads],
  );

  // Batch control functions
  const handlePauseAll = async () => {
    try {
      const count = await commands.pauseAllDownloads();
      if (count > 0) {
        toast.success(t("download.pausedCount", { count }));
      }
    } catch (err) {
      toast.error(t("download.pauseFailed", { error: String(err) }));
    }
  };

  const handleResumeAll = async () => {
    try {
      const count = await commands.resumeAllDownloads();
      if (count > 0) {
        toast.success(t("download.resumedCount", { count }));
      }
    } catch (err) {
      toast.error(t("download.resumeFailed", { error: String(err) }));
    }
  };

  const handleCancelAll = async () => {
    try {
      const count = await commands.cancelAllDownloads();
      if (count > 0) {
        toast.success(t("download.cancelledCount", { count }));
      }
    } catch (err) {
      toast.error(t("download.cancelFailed", { error: String(err) }));
    }
  };

  const counts = useMemo(
    () => ({
      all: downloads.length,
      active: downloads.filter(
        (d) => isActiveStatus(d.status),
      ).length,
      completed: downloads.filter((d) => d.status === "completed").length,
      error: downloads.filter(
        (d) => d.status === "error" || d.status === "cancelled",
      ).length,
    }),
    [downloads],
  );

  const handlePaste = useCallback(async () => {
    try {
      const text = await navigator.clipboard.readText();
      setUrl(text);
    } catch {
      // Clipboard access denied
    }
  }, []);

  const handleQuickDownload = useCallback(async () => {
    if (!url.trim()) return;
    const downloadUrl = url.trim();
    setUrl("");
    try {
      await startDownload(downloadUrl);
    } catch {
      // Error already toasted
    }
  }, [url, startDownload]);

  const handleFetchInfo = useCallback(async () => {
    if (!url.trim()) return;
    setFetchingInfo(true);
    try {
      const info = await getVideoInfo(url.trim());
      setVideoInfo(info);
      setPendingUrl(url.trim());
      setShowQuality(true);
    } catch {
      // Fallback to quick download in the default quality
      toast.info(t("download.infoFailed"));
      handleQuickDownload();
    } finally {
      setFetchingInfo(false);
    }
  }, [
    url,
    getVideoInfo,
    setVideoInfo,
    setPendingUrl,
    setShowQuality,
    handleQuickDownload,
    t,
  ]);

  const handleQualitySelect = useCallback(
    async (
      formatId: string,
      formatLabel?: string,
      section?: string,
      live?: LiveMode,
      autoSubs?: AutoSubsPlan,
      extras?: LiveExtras,
    ) => {
      setShowQuality(false);
      const downloadUrl = pendingUrl;
      setUrl("");
      try {
        const id = await startDownload(downloadUrl, formatId, formatLabel, {
          title: videoInfo?.title,
          thumbnail: videoInfo?.thumbnail,
          section,
          live,
          liveChat: live ? extras?.chat : undefined,
          splitMinutes: live ? extras?.splitMinutes : undefined,
        });
        if (autoSubs && id) planAutoSubs(id, autoSubs);
      } catch {
        // Error toasted
      }
    },
    [pendingUrl, startDownload, setShowQuality, videoInfo],
  );

  /**
   * Keyboard control for the queue: ↑/↓ move between rows, Enter opens a
   * finished file, Space pauses/resumes, Delete asks to remove.
   */
  const handleRowKeyDown = useCallback(
    (e: React.KeyboardEvent<HTMLDivElement>, item: DownloadItem) => {
      if (e.target !== e.currentTarget) return; // ignore keys from inner buttons
      const rows = Array.from(
        document.querySelectorAll<HTMLElement>("[data-download-row]"),
      );
      const index = rows.indexOf(e.currentTarget);
      switch (e.key) {
        case "ArrowDown":
          e.preventDefault();
          rows[Math.min(rows.length - 1, index + 1)]?.focus();
          break;
        case "ArrowUp":
          e.preventDefault();
          rows[Math.max(0, index - 1)]?.focus();
          break;
        case "Home":
          e.preventDefault();
          rows[0]?.focus();
          break;
        case "End":
          e.preventDefault();
          rows[rows.length - 1]?.focus();
          break;
        case "Enter":
          if (item.status === "completed" && item.filePath) {
            e.preventDefault();
            void commands.openPath(item.filePath).catch(() => {});
          }
          break;
        case " ":
          e.preventDefault();
          if (canPause(item.status)) void pauseDownload(item.id);
          else if (item.status === "paused") void resumeDownload(item.id);
          break;
        case "Delete":
        case "Backspace":
          e.preventDefault();
          setDeleteAlsoFile(false);
          setPendingDelete(item);
          break;
      }
    },
    [pauseDownload, resumeDownload],
  );

  // Offer a copied link when the user comes back to the app. Read locally only.
  useEffect(() => {
    const check = async () => {
      if (!document.hasFocus()) return;
      try {
        const text = (await navigator.clipboard.readText()).trim();
        if (
          detectLinkKind(text) !== "invalid" &&
          text !== dismissedClipboard.current
        ) {
          setClipboardLink(text);
        }
      } catch {
        // Clipboard unavailable or denied — the Paste button still works.
      }
    };
    void check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, []);

  const applyClipboardLink = useCallback(() => {
    if (!clipboardLink) return;
    dismissedClipboard.current = clipboardLink;
    setUrl(clipboardLink);
    setClipboardLink(null);
  }, [clipboardLink]);

  const dismissClipboardLink = useCallback(() => {
    dismissedClipboard.current = clipboardLink;
    setClipboardLink(null);
  }, [clipboardLink]);

  const openAsPlaylist = useCallback(() => {
    setPlaylistHandoff(url.trim());
    setDownloadTab("playlist");
    setUrl("");
  }, [url]);

  const viewportRef = useRef<HTMLDivElement>(null);
  // History grouped by day ("Today", "Yesterday", …); headers are rows too so
  // the same list feeds both the animated and the virtualized renderer.
  const rows = useMemo(
    () => withGroupHeaders(filteredDownloads),
    [filteredDownloads],
  );

  const renderQueueItem = useCallback(
    (dl: DownloadItem) => (
      <DownloadContextMenu
        download={dl}
        onPause={pauseDownload}
        onResume={resumeDownload}
        onCancel={cancelDownload}
        onRetry={retryDownload}
        onDelete={(item) => {
          setDeleteAlsoFile(false);
          setPendingDelete(item);
        }}
      >
        <div
          role="listitem"
          tabIndex={0}
          data-download-row
          aria-label={`${dl.title}, ${t(`download.status_${dl.status}`, dl.status)}`}
          onKeyDown={(e) => handleRowKeyDown(e, dl)}
          className="rounded-card outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <DownloadItemCard
            download={dl}
            onPause={pauseDownload}
            onResume={resumeDownload}
            onCancel={cancelDownload}
            onRetry={retryDownload}
            onDelete={(item) => {
              setDeleteAlsoFile(false);
              setPendingDelete(item);
            }}
          />
        </div>
      </DownloadContextMenu>
    ),
    [
      pauseDownload,
      resumeDownload,
      cancelDownload,
      retryDownload,
      handleRowKeyDown,
      t,
    ],
  );

  const confirmDelete = useCallback(async () => {
    if (!pendingDelete) return;
    const item = pendingDelete;
    setPendingDelete(null);
    await deleteDownload(item.id, deleteAlsoFile && !!item.filePath);
  }, [pendingDelete, deleteAlsoFile, deleteDownload]);

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      {/* Delete confirmation */}
      <Dialog
        open={pendingDelete !== null}
        onOpenChange={(open) => !open && setPendingDelete(null)}
      >
        <DialogContent className="max-w-md rounded-2xl">
          <DialogHeader>
            <DialogTitle>{t("download.deleteTitle")}</DialogTitle>
            <DialogDescription className="line-clamp-2 break-words">
              {pendingDelete?.title}
            </DialogDescription>
          </DialogHeader>
          <p className="text-sm text-muted-foreground">
            {t("download.deleteDesc")}
          </p>
          {pendingDelete?.filePath && (
            <label className="flex items-center gap-2.5 text-sm cursor-pointer select-none">
              <Checkbox
                checked={deleteAlsoFile}
                onCheckedChange={(v) => setDeleteAlsoFile(v === true)}
              />
              {t("download.deleteAlsoFile")}
            </label>
          )}
          <DialogFooter className="gap-2 sm:gap-0">
            <Button
              variant="outline"
              className="rounded-full"
              onClick={() => setPendingDelete(null)}
            >
              {t("common.cancel", "Cancel")}
            </Button>
            <Button
              variant="destructive"
              className="rounded-full"
              onClick={() => void confirmDelete()}
            >
              <Trash2 className="w-4 h-4" />
              {t("download.deleteConfirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <PageHeader
        title={t("nav.download")}
        description={t("download.subtitle")}
        className="pb-3"
      />

      {/* URL input */}
      <div className="shrink-0 px-4 pb-3 sm:px-6">
        <div className="relative overflow-hidden surface p-4 sm:p-5">
          <div className="absolute inset-0 bg-gradient-to-br from-primary/5 to-transparent pointer-events-none" />
          <div className="relative z-10">
            <Tabs
              value={downloadTab}
              onValueChange={(v) => setDownloadTab(v as DownloadTab)}
            >
              <div className="mb-3">
                <TabsList className="grid h-9 w-full grid-cols-2 rounded-full bg-muted p-1 sm:inline-grid sm:w-auto">
                  <TabsTrigger value="single" className="rounded-full px-4">
                    <FileVideo className="h-4 w-4" />
                    <span>{t("download.singleVideo")}</span>
                  </TabsTrigger>
                  <TabsTrigger value="playlist" className="rounded-full px-4">
                    <List className="h-4 w-4" />
                    <span>{t("download.playlist")}</span>
                  </TabsTrigger>
                </TabsList>
              </div>

              {/* Single Video Tab */}
              <TabsContent
                value="single"
                className="mt-0 data-[state=active]:animate-in data-[state=active]:fade-in-50"
              >
                {/* The field gets the space; buttons become icons below 1024px */}
                <div className="flex flex-wrap items-center gap-2 sm:flex-nowrap">
                  <div
                    dir="ltr"
                    className="relative min-w-0 basis-full sm:basis-auto sm:flex-1"
                  >
                    <Input
                      placeholder={t("download.placeholder")}
                      value={url}
                      onChange={(e) => setUrl(e.target.value)}
                      onKeyDown={(e) =>
                        e.key === "Enter" && handleQuickDownload()
                      }
                      aria-label={t("download.title")}
                      className="h-11 w-full rounded-full bg-background/50 pe-10 text-base focus-visible:ring-primary/50"
                    />
                    {url && (
                      <button
                        onClick={() => setUrl("")}
                        aria-label={t("download.clearUrl")}
                        title={t("download.clearUrl")}
                        className="absolute end-2.5 top-1/2 -translate-y-1/2 rounded-full p-1.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                      >
                        <X className="h-4 w-4" />
                      </button>
                    )}
                  </div>

                  <Button
                    variant="outline"
                    onClick={handlePaste}
                    aria-label={t("download.paste")}
                    title={t("download.paste")}
                    className="h-11 w-11 shrink-0 rounded-full bg-background/50 px-0 shadow-sm lg:w-auto lg:px-4"
                  >
                    <ClipboardPaste className="h-5 w-5" />
                    <span className="hidden lg:inline">
                      {t("download.paste")}
                    </span>
                  </Button>
                  <Button
                    variant="outline"
                    onClick={handleFetchInfo}
                    disabled={!url.trim() || fetchingInfo}
                    aria-label={t("download.selectQuality")}
                    title={t("download.selectQuality")}
                    className="h-11 w-11 shrink-0 rounded-full bg-background/50 px-0 shadow-sm lg:w-auto lg:px-4"
                  >
                    {fetchingInfo ? (
                      <Loader2 className="h-5 w-5 animate-spin" />
                    ) : (
                      <SlidersHorizontal className="h-5 w-5" />
                    )}
                    <span className="hidden lg:inline">
                      {t("download.selectQuality")}
                    </span>
                  </Button>
                  <Button
                    onClick={handleQuickDownload}
                    disabled={!url.trim()}
                    aria-label={t("download.downloadNow")}
                    title={t("download.downloadNow")}
                    className="h-11 flex-1 rounded-full px-5 text-sm font-semibold shadow-sm sm:flex-none"
                  >
                    <DownloadIcon className="h-5 w-5" />
                    <span>{t("download.downloadNow")}</span>
                  </Button>
                </div>
                {/* Smart hints: copied link, playlist detection */}
                <AnimatePresence initial={false}>
                  {clipboardLink && !url && (
                    <m.div
                      key="clip"
                      initial={{ opacity: 0, y: -4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ duration: 0.18, ease: "easeOut" }}
                      className="mt-3 flex items-center gap-2 rounded-full border border-border bg-muted/50 py-1 ps-3 pe-1 text-xs"
                      role="status"
                    >
                      <ClipboardPaste className="h-3.5 w-3.5 shrink-0 text-muted-foreground" />
                      <span className="text-muted-foreground">
                        {t("download.clipboardHint")}
                      </span>
                      <span className="min-w-0 flex-1 truncate font-medium">
                        {shortLink(clipboardLink)}
                      </span>
                      <Button
                        size="sm"
                        className="h-7 rounded-full px-3 text-xs"
                        onClick={applyClipboardLink}
                      >
                        {t("download.paste")}
                      </Button>
                      <button
                        type="button"
                        onClick={dismissClipboardLink}
                        aria-label={t("common.close", "Close")}
                        className="rounded-full p-1 text-muted-foreground hover:bg-background hover:text-foreground"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </m.div>
                  )}
                  {(linkKind === "playlist" ||
                    linkKind === "video_in_playlist") && (
                    <m.div
                      key="playlist"
                      initial={{ opacity: 0, y: -4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ duration: 0.18, ease: "easeOut" }}
                      className="mt-3 flex flex-wrap items-center gap-2 text-xs text-muted-foreground"
                      role="status"
                    >
                      <List className="h-3.5 w-3.5" />
                      {linkKind === "playlist"
                        ? t("download.playlistDetected")
                        : t("download.partOfPlaylist")}
                      <button
                        type="button"
                        onClick={openAsPlaylist}
                        className="font-medium text-primary underline-offset-2 hover:underline"
                      >
                        {t("download.openAsPlaylist")}
                      </button>
                    </m.div>
                  )}
                </AnimatePresence>
              </TabsContent>

              {/* Playlist Tab */}
              <TabsContent value="playlist" className="mt-0">
                <PlaylistDownload
                  initialUrl={playlistHandoff}
                  onDownloadStart={() => setDownloadTab("single")}
                />
              </TabsContent>
            </Tabs>
          </div>
        </div>
      </div>

      {/* Quality Selection Dialog */}
      {videoInfo && (
        <QualityDialog
          open={showQuality}
          info={videoInfo}
          onSelect={handleQualitySelect}
          onClose={() => setShowQuality(false)}
        />
      )}

      {/* Download Queue Section — keeps a usable minimum height; on very
          short windows the page scrolls instead of hiding the list. */}
      <div className="flex min-h-[260px] flex-1 flex-col px-4 pb-4 sm:px-6 sm:pb-6">
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden surface">
          <div className="space-y-2.5 border-b bg-muted/20 px-4 py-3 sm:px-5">
            <div className="flex items-center gap-3">
              <h2 className="min-w-0 truncate text-base font-semibold tracking-tight">
                {t("download.queue")}
              </h2>

              {/* Bulk actions: icons with tooltips below 1024px */}
              <div className="ms-auto flex gap-1.5">
                <Button
                  variant="outline"
                  size="sm"
                  onClick={handlePauseAll}
                  disabled={counts.active === 0}
                  aria-label={t("download.pauseAll")}
                  title={t("download.pauseAll")}
                  className="h-8 rounded-full px-2 text-xs lg:px-3"
                >
                  <PauseCircle className="h-3.5 w-3.5" />
                  <span className="hidden lg:inline">
                    {t("download.pauseAll")}
                  </span>
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={handleResumeAll}
                  disabled={!downloads.some((d) => d.status === "paused")}
                  aria-label={t("download.resumeAll")}
                  title={t("download.resumeAll")}
                  className="h-8 rounded-full px-2 text-xs lg:px-3"
                >
                  <PlayCircle className="h-3.5 w-3.5" />
                  <span className="hidden lg:inline">
                    {t("download.resumeAll")}
                  </span>
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={handleCancelAll}
                  disabled={counts.active === 0}
                  aria-label={t("download.cancelAll")}
                  title={t("download.cancelAll")}
                  className="h-8 rounded-full px-2 text-xs lg:px-3"
                >
                  <XCircle className="h-3.5 w-3.5" />
                  <span className="hidden lg:inline">
                    {t("download.cancelAll")}
                  </span>
                </Button>
              </div>
            </div>

            {/* Status filter + search */}
            <div className="flex flex-col gap-2 lg:flex-row lg:items-center">
              <div className="scrollbar-hide -mx-1 flex items-center gap-2 overflow-x-auto px-1">
                <Tabs
                  value={filterTab}
                  onValueChange={(v) => setFilterTab(v as FilterTab)}
                >
                  <TabsList className="h-8 rounded-full border border-border/50 bg-background/80 p-0.5">
                    <TabsTrigger
                      value="all"
                      className="num rounded-full px-2.5 text-xs"
                    >
                      {t("download.all")} {counts.all}
                    </TabsTrigger>
                    <TabsTrigger
                      value="active"
                      className="num rounded-full px-2.5 text-xs"
                    >
                      {t("download.active")} {counts.active}
                    </TabsTrigger>
                    <TabsTrigger
                      value="completed"
                      className="num rounded-full px-2.5 text-xs"
                    >
                      {t("download.completed")} {counts.completed}
                    </TabsTrigger>
                    <TabsTrigger
                      value="error"
                      className="num rounded-full px-2.5 text-xs"
                    >
                      {t("download.stopped")} {counts.error}
                    </TabsTrigger>
                  </TabsList>
                </Tabs>
                {/* Source Filter (All / Single / Playlist) */}
                <Tabs
                  value={sourceFilter}
                  onValueChange={(v) => setSourceFilter(v as SourceFilter)}
                >
                  <TabsList className="h-8 rounded-full border border-border/50 bg-background/80 p-0.5">
                    <TabsTrigger
                      value="all"
                      className="num rounded-full px-2.5 text-xs"
                    >
                      {t("download.all")} {sourceCounts.all}
                    </TabsTrigger>
                    <TabsTrigger
                      value="single"
                      className="num rounded-full px-2.5 text-xs"
                      title={t("download.single")}
                    >
                      <FileVideo className="h-3.5 w-3.5" />
                      <span className="hidden xl:inline">
                        {t("download.single")}
                      </span>
                      {sourceCounts.single}
                    </TabsTrigger>
                    <TabsTrigger
                      value="playlist"
                      className="num rounded-full px-2.5 text-xs"
                      title={t("download.playlist")}
                    >
                      <List className="h-3.5 w-3.5" />
                      <span className="hidden xl:inline">
                        {t("download.playlist")}
                      </span>
                      {sourceCounts.playlist}
                    </TabsTrigger>
                  </TabsList>
                </Tabs>
              </div>

              <div className="relative w-full lg:min-w-[160px] lg:flex-1">
                <Search className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
                <Input
                  placeholder={t("download.searchPlaceholder")}
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  onKeyDown={(e) => e.key === "Escape" && setSearchQuery("")}
                  aria-label={t("download.searchPlaceholder")}
                  className="h-8 w-full rounded-full bg-background/80 ps-9 pe-8 text-sm focus-visible:ring-primary/30"
                />
                {searchQuery && (
                  <button
                    onClick={() => setSearchQuery("")}
                    aria-label={t("download.clearFilters")}
                    className="absolute end-2 top-1/2 -translate-y-1/2 rounded-full p-1 text-muted-foreground hover:text-foreground"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            </div>
          </div>

          <ScrollArea className="flex-1" viewportRef={viewportRef}>
            <div className="p-3 sm:p-4">
              {loading && downloads.length === 0 ? (
                <div className="flex flex-col gap-3" aria-busy="true">
                  <RowSkeleton />
                  <RowSkeleton />
                  <RowSkeleton />
                </div>
              ) : filteredDownloads.length === 0 ? (
                downloads.length > 0 ? (
                  // The list isn't empty — the filters hide everything.
                  <EmptyState
                    icon={Search}
                    title={t("download.noMatches")}
                    description={t("download.noMatchesDesc")}
                    action={{
                      label: t("download.clearFilters"),
                      onClick: () => {
                        setSearchQuery("");
                        setFilterTab("all");
                        setSourceFilter("all");
                      },
                    }}
                  />
                ) : (
                  <EmptyState
                    icon={DownloadIcon}
                    title={t("download.noDownloads")}
                    description={t("download.noDownloadsDesc")}
                    action={{
                      label: t("download.pasteLink"),
                      icon: <ClipboardPaste className="w-4 h-4" />,
                      onClick: () => void handlePaste(),
                    }}
                  />
                )
              ) : (
                <QueueList
                  rows={rows}
                  virtual={rows.length > VIRTUALIZE_AT}
                  getScrollElement={() => viewportRef.current}
                  renderItem={renderQueueItem}
                />
              )}
            </div>
          </ScrollArea>
        </div>
      </div>
    </div>
  );
}

// ─── Queue list (animated or virtualized) ───────────────────────────

/** Above this many rows, render only what's on screen (no layout animations). */
const VIRTUALIZE_AT = 150;

function GroupHeader({ group }: { group: HistoryGroup }) {
  const { t } = useTranslation();
  return (
    <div
      role="presentation"
      className="px-1 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground first:pt-0"
    >
      {t(`download.group_${group}`)}
    </div>
  );
}

function QueueList({
  rows,
  virtual,
  getScrollElement,
  renderItem,
}: {
  rows: HistoryRow<DownloadItem>[];
  virtual: boolean;
  getScrollElement: () => HTMLElement | null;
  renderItem: (dl: DownloadItem) => React.ReactNode;
}) {
  if (virtual) {
    return (
      <VirtualQueue
        rows={rows}
        getScrollElement={getScrollElement}
        renderItem={renderItem}
      />
    );
  }
  return (
    <div className="flex flex-col gap-3" role="list">
      {/* initial={false}: no cascade on first paint, only real
          additions/removals animate (enter from slightly below,
          exit collapses so siblings close the gap smoothly). */}
      <AnimatePresence initial={false}>
        {rows.map((row) => (
          <m.div
            key={row.key}
            layout="position"
            initial={{ opacity: 0, y: 8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{
              opacity: 0,
              scale: 0.98,
              transition: { duration: 0.15, ease: "easeIn" },
            }}
            transition={{ duration: 0.22, ease: [0.23, 1, 0.32, 1] }}
          >
            {row.kind === "header" ? (
              <GroupHeader group={row.group} />
            ) : (
              renderItem(row.item)
            )}
          </m.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

/**
 * Renders only the rows near the viewport, so a history of thousands of
 * downloads scrolls as smoothly as ten. Row heights vary (errors, progress),
 * so each row is measured after render.
 */
function VirtualQueue({
  rows,
  getScrollElement,
  renderItem,
}: {
  rows: HistoryRow<DownloadItem>[];
  getScrollElement: () => HTMLElement | null;
  renderItem: (dl: DownloadItem) => React.ReactNode;
}) {
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement,
    estimateSize: (i) => (rows[i]?.kind === "header" ? 32 : 112),
    overscan: 6,
    getItemKey: (i) => rows[i]?.key ?? i,
  });
  return (
    <div
      role="list"
      className="relative w-full"
      style={{ height: virtualizer.getTotalSize() }}
    >
      {virtualizer.getVirtualItems().map((v) => {
        const row = rows[v.index];
        return (
          <div
            key={v.key}
            data-index={v.index}
            ref={virtualizer.measureElement}
            className="absolute start-0 top-0 w-full pb-3"
            style={{ transform: `translateY(${v.start}px)` }}
          >
            {row.kind === "header" ? (
              <GroupHeader group={row.group} />
            ) : (
              renderItem(row.item)
            )}
          </div>
        );
      })}
    </div>
  );
}

// ─── Quality Selection Dialog ────────────────────────────────────────

type MergedFormat = VideoFormat & {
  merged?: boolean;
  audioFormatId?: string;
};

function QualityDialog({
  open,
  info,
  onSelect,
  onClose,
}: {
  open: boolean;
  info: VideoInfo;
  onSelect: (
    formatId: string,
    formatLabel?: string,
    section?: string,
    live?: LiveMode,
    autoSubs?: AutoSubsPlan,
    extras?: LiveExtras,
  ) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [autoSubs, setAutoSubs] = useState<(AutoSubsPlan & { on: boolean }) | null>(() => lastAutoSubs());
  // Optional trim range ("only download 1:30–2:45")
  const [section, setSection] = useState<string | undefined>();
  const isLive = info.liveStatus === "is_live";
  const isUpcoming = info.liveStatus === "is_upcoming";
  const [liveMode, setLiveMode] = useState<LiveMode>("from_start");
  const [liveExtras, setLiveExtras] = useState<LiveExtras>({ chat: false, splitMinutes: 0 });
  const select = (formatId: string, label?: string) => {
    const live = isLive || isUpcoming;
    if (!live && autoSubs) rememberAutoSubs(autoSubs);
    onSelect(
      formatId,
      label,
      live ? undefined : section,
      isUpcoming ? "wait" : isLive ? liveMode : undefined,
      !live && autoSubs?.on ? { lang: autoSubs.lang, burn: autoSubs.burn } : undefined,
      live ? liveExtras : undefined,
    );
  };
  const [tab, setTab] = useState<"combined" | "video" | "audio">("combined");

  // Get helper function to extract resolution height
  const getHeight = (res: string, fmt?: VideoFormat): number => {
    // Prefer numeric height from yt-dlp when available (reliable for 4K+)
    if (fmt?.height && fmt.height > 0) return fmt.height;
    // Handle "1920x1080" format
    const dimMatch = res.match(/(\d+)x(\d+)/);
    if (dimMatch) {
      return parseInt(dimMatch[2] || "0");
    }
    // Handle "1080p" format
    const pMatch = res.match(/(\d+)p/);
    if (pMatch) {
      return parseInt(pMatch[1] || "0");
    }
    return 0;
  };

  // Convert raw resolution to standard label
  const formatResolution = (res: string, fmt?: VideoFormat): string => {
    const height = getHeight(res, fmt);
    if (height >= 2160) return "4K";
    if (height >= 1440) return "1440p";
    if (height >= 1080) return "1080p";
    if (height >= 720) return "720p";
    if (height >= 480) return "480p";
    if (height >= 360) return "360p";
    if (height > 0) return `${height}p`;
    return res; // Fallback to original
  };

  // Native combined formats (have both video and audio)
  const nativeCombined = info.formats.filter(
    (f) => f.vcodec !== "none" && f.acodec !== "none",
  );

  // Video-only formats (DASH video streams)
  const videoOnlyFormats = info.formats
    .filter((f) => f.vcodec !== "none" && f.acodec === "none")
    .sort((a, b) => getHeight(b.resolution, b) - getHeight(a.resolution, a));

  // Audio-only formats (DASH audio streams)
  const audioOnlyFormats = info.formats
    .filter((f) => f.vcodec === "none" && f.acodec !== "none")
    .sort((a, b) => (b.tbr || 0) - (a.tbr || 0));

  // Find best audio format for merging
  const bestAudio = audioOnlyFormats[0];

  // Create merged format options: video-only + best audio
  const mergedFormats: MergedFormat[] = bestAudio
    ? videoOnlyFormats.map((f) => ({
        ...f,
        formatId: `${f.formatId}+${bestAudio.formatId}`,
        merged: true,
        audioFormatId: bestAudio.formatId,
        // Estimate combined filesize
        filesize:
          f.filesize && bestAudio.filesize
            ? f.filesize + bestAudio.filesize
            : f.filesize,
      }))
    : [];

  // Combined = merged + native combined (deduplicate by resolution height only)
  const seenHeights = new Set<number>();
  const combinedFormats: MergedFormat[] = [];

  // First add merged formats (higher quality DASH streams)
  for (const fmt of mergedFormats) {
    const height = getHeight(fmt.resolution, fmt);
    if (!seenHeights.has(height)) {
      seenHeights.add(height);
      combinedFormats.push(fmt);
    }
  }

  // Then add native combined formats that have different heights
  for (const fmt of nativeCombined) {
    const height = getHeight(fmt.resolution, fmt);
    if (!seenHeights.has(height)) {
      seenHeights.add(height);
      combinedFormats.push(fmt as MergedFormat);
    }
  }

  // Sort by resolution descending
  combinedFormats.sort(
    (a, b) => getHeight(b.resolution, b) - getHeight(a.resolution, a),
  );

  const currentFormats: MergedFormat[] =
    tab === "combined"
      ? combinedFormats
      : tab === "video"
        ? videoOnlyFormats
        : audioOnlyFormats;

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent
        aria-describedby={undefined}
        className="flex max-h-[560px] w-[calc(100%-2rem)] max-w-[680px] flex-col gap-0 overflow-hidden rounded-surface p-0"
      >
        <div className="flex max-h-[560px] flex-col">
          {/* Header */}
          <div className="p-4 border-b">
            <div className="flex items-start gap-3">
              {info.thumbnail && (
                <img
                  src={info.thumbnail}
                  alt={info.title}
                  className="w-24 h-14 rounded object-cover flex-shrink-0"
                />
              )}
              <div className="min-w-0 flex-1">
                <DialogTitle className="text-sm font-semibold leading-snug line-clamp-2 pe-8">
                  {info.title}
                </DialogTitle>
                <p className="text-xs text-muted-foreground mt-0.5">
                  {[info.uploader, info.duration ? formatDuration(info.duration) : ""]
                    .filter(Boolean)
                    .join(" • ")}
                </p>
              </div>
            </div>

            <Tabs
              value={tab}
              onValueChange={(v) => setTab(v as typeof tab)}
              className="mt-3"
            >
              <TabsList className="grid w-full grid-cols-3 gap-2 sticky top-0 bg-card z-10">
                <TabsTrigger value="combined" className="w-full">
                  {t("download.videoAudio")} ({combinedFormats.length})
                </TabsTrigger>
                <TabsTrigger value="video" className="w-full">
                  {t("download.video")} ({videoOnlyFormats.length})
                </TabsTrigger>
                <TabsTrigger value="audio" className="w-full">
                  {t("download.audio")} ({audioOnlyFormats.length})
                </TabsTrigger>
              </TabsList>
            </Tabs>

            {isLive || isUpcoming ? (
              <LivePanel
                upcoming={isUpcoming}
                releaseTimestamp={info.releaseTimestamp ?? undefined}
                mode={liveMode}
                onModeChange={setLiveMode}
                extras={liveExtras}
                onExtrasChange={setLiveExtras}
              />
            ) : (
              <>
                <TrimRange
                  url={info.url}
                  duration={info.duration}
                  onChange={setSection}
                />
                {tab !== "audio" && <AutoSubsPanel onChange={setAutoSubs} />}
              </>
            )}
          </div>

          {/* Format list */}
          <ScrollArea key={tab} className="flex-1 h-72 overflow-auto">
            <div className="p-2 space-y-1">
              <button
                onClick={() => select("best", "Best")}
                className="w-full flex items-center gap-3 p-2.5 rounded-lg hover:bg-accent transition-colors text-start"
              >
                <Zap className="w-4 h-4 text-primary flex-shrink-0" />
                <span className="text-sm font-medium">
                  {isUpcoming
                    ? t("download.liveWaitAndRecord")
                    : t("download.bestQualityAuto")}
                </span>
                <Badge variant="secondary" className="ms-auto text-[10px]">
                  {t("download.recommended")}
                </Badge>
              </button>

              {currentFormats.map((fmt) => (
                <button
                  key={fmt.formatId}
                  onClick={() =>
                    select(
                      fmt.formatId,
                      tab === "audio"
                        ? `${t("download.audio")} • ${fmt.ext.toUpperCase()}`
                        : `${formatResolution(fmt.resolution, fmt)} • ${fmt.ext.toUpperCase()}`,
                    )
                  }
                  className="w-full flex items-center gap-3 p-2.5 rounded-lg hover:bg-accent transition-colors text-start"
                >
                  {tab === "audio" ? (
                    <Music className="w-4 h-4 text-muted-foreground flex-shrink-0" />
                  ) : (
                    <FileVideo className="w-4 h-4 text-muted-foreground flex-shrink-0" />
                  )}
                  <div className="flex-1 min-w-0">
                    <span className="text-sm font-medium">
                      {tab === "audio"
                        ? `${fmt.tbr ? Math.round(fmt.tbr) + "kbps" : ""} • ${fmt.ext.toUpperCase()}`
                        : `${formatResolution(fmt.resolution, fmt)} • ${fmt.ext.toUpperCase()}`}
                    </span>
                    {fmt.formatNote && (
                      <span className="text-xs text-muted-foreground ms-2">
                        {fmt.formatNote}
                      </span>
                    )}
                  </div>
                  <div className="text-end flex-shrink-0 text-xs text-muted-foreground space-x-2 rtl:space-x-reverse">
                    {fmt.fps != null && <span>{fmt.fps}fps</span>}
                    {fmt.filesize != null && (
                      <span>{formatBytes(fmt.filesize)}</span>
                    )}
                  </div>
                  {/* Codec and HDR badges */}
                  <div className="flex-shrink-0 flex gap-1">
                    {fmt.vcodec && fmt.vcodec !== "none" && (
                      <Badge variant="outline" className="text-[9px] py-0 px-1">
                        {fmt.vcodec.includes("av01")
                          ? "AV1"
                          : fmt.vcodec.includes("vp9")
                            ? "VP9"
                            : fmt.vcodec.includes("vp8")
                              ? "VP8"
                              : fmt.vcodec.includes("avc1")
                                ? "H.264"
                                : fmt.vcodec.includes("hev1") ||
                                    fmt.vcodec.includes("hvc1")
                                  ? "HEVC"
                                  : fmt.vcodec.split(".")[0].toUpperCase()}
                      </Badge>
                    )}
                    {fmt.formatNote?.toLowerCase().includes("hdr") && (
                      <Badge
                        variant="default"
                        className="text-[9px] py-0 px-1 bg-amber-500"
                      >
                        HDR
                      </Badge>
                    )}
                  </div>
                </button>
              ))}

              {currentFormats.length === 0 && !isUpcoming && (
                <p className="text-center text-sm text-muted-foreground py-4">
                  {t("download.noFormats")}
                </p>
              )}
            </div>
          </ScrollArea>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// ─── Download Item Card ──────────────────────────────────────────────

const DownloadItemCard = memo(function DownloadItemCard({
  download,
  onPause,
  onResume,
  onCancel,
  onRetry,
  onDelete,
}: {
  download: DownloadItem;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onCancel: (id: string) => void;
  onRetry: (id: string) => void;
  onDelete: (item: DownloadItem) => void;
}) {
  const { t } = useTranslation();
  const shown = displayTitle(download.title);

  return (
    <div className="flex w-full flex-col overflow-hidden p-2.5 shadow-sm transition-colors surface-inset hover:bg-accent/20 sm:flex-row sm:p-3">
      <div className="flex gap-3 sm:gap-4 w-full min-w-0">
        <div className="relative w-24 h-16 sm:w-32 sm:h-20 rounded-xl overflow-hidden flex-shrink-0 bg-muted/50 border border-border/50 shadow-sm">
          {download.thumbnail ? (
            <img
              src={download.thumbnail}
              alt=""
              className="w-full h-full object-cover"
            />
          ) : (
            <div className="flex items-center justify-center w-full h-full">
              <FileVideo className="w-8 h-8 text-muted-foreground/40" />
            </div>
          )}
          {/* subtle gradient overlay */}
          <div className="absolute inset-0 bg-gradient-to-t from-black/40 to-transparent" />
        </div>

        <div className="flex min-w-0 flex-1 flex-col pt-0.5">
          <h4
            className="line-clamp-2 text-sm font-semibold leading-tight [overflow-wrap:anywhere]"
            title={download.title}
          >
            {shown.title}
          </h4>
          {shown.link && (
            <p
              dir="ltr"
              className="mt-0.5 truncate text-start text-xs text-muted-foreground"
            >
              {shown.link}
            </p>
          )}

          {/* Status and meta on the start side, row actions on the end side:
              the title keeps the full width at every size. */}
          <div className="mt-auto flex items-end gap-2 pt-1.5">
            <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-muted-foreground">
              <StatusBadge status={download.status} />
              {download.formatLabel && (
                <span className="font-medium">{download.formatLabel}</span>
              )}
              {download.fileSize != null && download.fileSize > 0 && (
                <span className="num font-medium">
                  {formatBytes(download.fileSize)}
                </span>
              )}
              {download.source === "playlist" && (
                <span className="flex items-center gap-1 rounded bg-primary/10 px-1.5 py-0.5 font-medium text-primary">
                  <List className="h-3 w-3" />
                  {t("download.playlist")}
                </span>
              )}
              {download.source === "rss" && (
                <span className="flex items-center gap-1 rounded bg-primary/10 px-1.5 py-0.5 font-medium text-primary">
                  <Rss className="h-3 w-3" />
                  RSS
                </span>
              )}
            </div>
            <div className="-me-1 -mb-1 flex shrink-0 items-center gap-0.5">
              <ActionButtons
                download={download}
                onPause={onPause}
                onResume={onResume}
                onCancel={onCancel}
                onRetry={onRetry}
                onDelete={onDelete}
              />
            </div>
          </div>

          {/* Progress collapses away smoothly when the download finishes */}
          <AnimatePresence initial={false}>
            {isRunningStatus(download.status) && (
              <m.div
                key="progress"
                className="mt-2 space-y-1.5 overflow-hidden"
                initial={{ opacity: 0, height: 0 }}
                animate={{ opacity: 1, height: "auto" }}
                exit={{ opacity: 0, height: 0 }}
                transition={{ duration: 0.22, ease: [0.23, 1, 0.32, 1] }}
              >
                <div className="flex-1 h-1.5 bg-muted/50 rounded-full overflow-hidden">
                  {/* Termux downloads have no progress tracking — show indeterminate animation */}
                  {(download.title.startsWith("Termux:") &&
                    download.progress === 0) ||
                  isIndeterminateStatus(download.status) ? (
                    <div
                      className={cn(
                        "h-full w-full rounded-full animate-pulse opacity-50 motion-reduce:animate-none",
                        download.status === "recording"
                          ? "bg-status-error"
                          : "bg-primary",
                      )}
                    />
                  ) : (
                    <div
                      className={cn(
                        "h-full w-full origin-left rtl:origin-right rounded-full transition-transform duration-300 ease-out motion-reduce:transition-none",
                        download.status === "merging"
                          ? "bg-status-merging animate-pulse"
                          : "bg-status-active",
                      )}
                      style={{
                        transform: `scaleX(${Math.min(100, Math.max(0, download.progress)) / 100})`,
                      }}
                    />
                  )}
                </div>
                <div className="num flex items-center justify-between text-[10px] font-medium text-muted-foreground">
                  <span className="flex gap-2">
                    {download.title.startsWith("Termux:") &&
                    download.progress === 0 ? (
                      <span className="text-foreground">
                        {t("download.termuxRunning", "Running in Termux...")}
                      </span>
                    ) : download.status === "recording" ? (
                      <>
                        {/* Recording: the backend sends the size so far in `eta` */}
                        {download.eta && (
                          <span className="text-foreground">{download.eta}</span>
                        )}
                        {download.speed && <span>{download.speed}</span>}
                      </>
                    ) : download.status === "waiting" ||
                      download.status === "retrying" ? (
                      <span className="text-foreground">
                        {download.status === "waiting"
                          ? t("download.waitingPremiereHint")
                          : t("download.waitingNetworkHint")}
                      </span>
                    ) : (
                      <>
                        <span className="text-foreground">
                          {download.progress.toFixed(1)}%
                        </span>
                        {download.speed && download.speed !== "0" && (
                          <span>{download.speed}</span>
                        )}
                      </>
                    )}
                  </span>
                  <span>
                    {download.status === "downloading" &&
                      download.eta &&
                      `${t("download.eta")}: ${download.eta}`}
                  </span>
                </div>
              </m.div>
            )}
          </AnimatePresence>

          {download.status === "error" && download.error && (
            <DownloadErrorBlock download={download} />
          )}
        </div>
      </div>
    </div>
  );
});

function IconAction({
  label,
  className,
  onClick,
  children,
}: {
  label: string;
  className?: string;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      size="icon"
      aria-label={label}
      title={label}
      className={cn(
        "h-8 w-8 rounded-full transition-[transform,background-color] duration-150 ease-out active:scale-90 motion-reduce:active:scale-100",
        className,
      )}
      onClick={onClick}
    >
      {children}
    </Button>
  );
}

function ActionButtons({
  download,
  onPause,
  onResume,
  onCancel,
  onRetry,
  onDelete,
}: {
  download: DownloadItem;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onCancel: (id: string) => void;
  onRetry: (id: string) => void;
  onDelete: (item: DownloadItem) => void;
}) {
  const { t } = useTranslation();
  const raised =
    "bg-background/50 hover:bg-background shadow-sm border border-border/50";
  const { status } = download;

  return (
    <>
      {status === "completed" && download.filePath && (
        <>
          <IconAction
            label={t("download.openFile")}
            className="hover:bg-background/80"
            onClick={() => {
              commands
                .openPath(download.filePath!)
                .then((exact) => {
                  if (!exact) toast.info(t("download.fileMissingOpenedFolder"));
                })
                .catch((err) => {
                  toast.error(
                    t("download.openFileFailed", { error: String(err) }),
                  );
                });
            }}
          >
            <ExternalLink className="w-4 h-4" />
          </IconAction>
          <IconAction
            label={t("download.showInFolder")}
            className="hover:bg-background/80"
            onClick={() => {
              commands.revealPath(download.filePath!).catch((err) => {
                toast.error(
                  t("download.openFolderFailed", { error: String(err) }),
                );
              });
            }}
          >
            <FolderOpen className="w-4 h-4" />
          </IconAction>
        </>
      )}
      {canPause(status) && (
        <IconAction
          label={t("download.pause")}
          className={cn(raised, "text-status-paused")}
          onClick={() => onPause(download.id)}
        >
          <Pause className="w-4 h-4" />
        </IconAction>
      )}
      {status === "paused" && (
        <IconAction
          label={t("download.resume")}
          className={cn(raised, "text-status-done")}
          onClick={() => onResume(download.id)}
        >
          <Play className="w-4 h-4" />
        </IconAction>
      )}
      {(status === "error" || status === "cancelled") && (
        <IconAction
          label={t("download.retry")}
          className={cn(raised, "text-status-active")}
          onClick={() => onRetry(download.id)}
        >
          <RotateCcw className="w-4 h-4" />
        </IconAction>
      )}
      {(isActiveStatus(status) || status === "paused") && (
        <IconAction
          label={t("download.cancel")}
          className="hover:bg-destructive/10 text-destructive"
          onClick={() => onCancel(download.id)}
        >
          <X className="w-4 h-4" />
        </IconAction>
      )}
      <IconAction
        label={t("download.remove")}
        className="hover:bg-destructive/10 text-destructive"
        onClick={() => onDelete(download)}
      >
        <Trash2 className="w-4 h-4" />
      </IconAction>
    </>
  );
}
