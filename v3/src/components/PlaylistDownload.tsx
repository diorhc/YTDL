import { useState, useCallback, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useAtomValue } from "jotai";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Card } from "@/components/ui/card";
import { platformAtom } from "@/store/atoms";
import {
  Loader2,
  AlertCircle,
  List,
  ClipboardPaste,
  ChevronDown,
} from "lucide-react";
import { commands, type PlaylistInfo } from "@/lib/tauri";
import { useDownloads } from "@/hooks/useDownloads";
import { toast } from "sonner";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";

interface PlaylistDownloadProps {
  onDownloadStart: () => void;
  /** Prefill from the single-video tab when a playlist link was detected. */
  initialUrl?: string;
}

export function PlaylistDownload({
  onDownloadStart,
  initialUrl,
}: PlaylistDownloadProps) {
  const { t } = useTranslation();
  const platform = useAtomValue(platformAtom);
  const isAndroid = platform === "android";
  const [url, setUrl] = useState(initialUrl ?? "");
  useEffect(() => {
    if (initialUrl) setUrl(initialUrl);
  }, [initialUrl]);
  const [loading, setLoading] = useState(false);
  const [playlist, setPlaylist] = useState<PlaylistInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [startIndex, setStartIndex] = useState("1");
  const [endIndex, setEndIndex] = useState("");
  const [selectedQuality, setSelectedQuality] = useState<string>("best");
  const [starting, setStarting] = useState(false);
  const { loadDownloads } = useDownloads();

  const handleFetchPlaylist = useCallback(async () => {
    if (!url.trim()) return;

    setLoading(true);
    setError(null);
    setPlaylist(null);

    try {
      const info = await commands.getPlaylistInfo(url.trim());
      setPlaylist(info);
      setStartIndex("1");
      setEndIndex(String(info.entryCount));
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : String(err || t("download.fetchPlaylistFailed")),
      );
    } finally {
      setLoading(false);
    }
  }, [url, t]);

  const handleDownloadPlaylist = useCallback(async () => {
    if (!playlist) return;

    const start = parseInt(startIndex, 10) || 1;
    const end = parseInt(endIndex, 10) || playlist.entryCount;

    setStarting(true);
    try {
      const ids = await commands.startPlaylistDownload({
        url: url.trim(),
        startIndex: start,
        endIndex: end,
        format: selectedQuality,
        playlistTitle: playlist.title,
        entries: playlist.entries.filter(
          (e) => e.index >= start && e.index <= end,
        ),
      });
      await loadDownloads();
      toast.success(t("download.playlistQueued", { count: ids.length }));
      onDownloadStart();
      setUrl("");
      setPlaylist(null);
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : String(err || t("download.startFailed")),
      );
    } finally {
      setStarting(false);
    }
  }, [
    playlist,
    url,
    startIndex,
    endIndex,
    selectedQuality,
    onDownloadStart,
    loadDownloads,
    t,
  ]);

  const handlePaste = useCallback(async () => {
    try {
      const text = await navigator.clipboard.readText();
      setUrl(text.trim());
    } catch (err) {
      console.error("Failed to paste:", err);
    }
  }, []);

  return (
    <div className="flex flex-col h-full gap-4">
      {/* URL Input */}
      <div
        className={`flex gap-2 items-center ${isAndroid ? "w-full overflow-hidden" : ""}`}
      >
        <Input
          dir="ltr"
          placeholder={t("download.playlistPlaceholder")}
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && handleFetchPlaylist()}
          className="flex-1 h-12 rounded-full bg-background/50 border-border/50 focus-visible:ring-primary/50 text-base min-w-0"
        />
        <Button
          variant="outline"
          onClick={handlePaste}
          className={`h-12 rounded-full bg-background/50 border-border/50 hover:bg-muted shadow-sm whitespace-nowrap flex-shrink-0 ${isAndroid ? "w-12 px-0" : ""}`}
        >
          <ClipboardPaste className="w-5 h-5" />
          <span className={`${isAndroid ? "hidden" : "hidden sm:inline"}`}>
            {t("download.paste")}
          </span>
        </Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="outline"
              className={`h-12 rounded-full bg-background/50 border-border/50 hover:bg-muted shadow-sm whitespace-nowrap flex-shrink-0 ${isAndroid ? "w-12 px-0" : ""}`}
            >
              <ChevronDown className="w-5 h-5" />
              <span className={`${isAndroid ? "hidden" : "hidden sm:inline"}`}>
                {selectedQuality === "best"
                  ? t("download.bestQuality")
                  : selectedQuality === "2160p"
                    ? t("download.quality4k")
                    : selectedQuality === "1440p"
                      ? "1440p"
                      : selectedQuality === "1080p"
                        ? "1080p"
                        : selectedQuality === "720p"
                          ? "720p"
                          : selectedQuality === "480p"
                            ? "480p"
                            : t("download.audioOnly")}
              </span>
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="rounded-xl">
            <DropdownMenuItem onClick={() => setSelectedQuality("best")}>
              {t("download.bestQuality")}
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setSelectedQuality("2160p")}>
              {t("download.quality4k")}
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setSelectedQuality("1440p")}>
              1440p
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setSelectedQuality("1080p")}>
              1080p
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setSelectedQuality("720p")}>
              720p
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setSelectedQuality("480p")}>
              480p
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setSelectedQuality("bestaudio")}>
              {t("download.audioOnly")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <Button
          onClick={handleFetchPlaylist}
          disabled={!url.trim() || loading}
          className="h-12 rounded-full shadow-sm text-base font-medium whitespace-nowrap"
        >
          {loading ? <Loader2 className="w-5 h-5 animate-spin me-2" /> : null}
          <span className="hidden sm:inline">
            {t("download.fetchPlaylist")}
          </span>
        </Button>
      </div>

      {/* Error */}
      {error && (
        <Card className="border-destructive/30 bg-destructive/5 p-4">
          <div className="flex items-start gap-2">
            <AlertCircle className="w-5 h-5 text-destructive shrink-0 mt-0.5" />
            <div>
              <p className="font-medium text-destructive">
                {t("download.error")}
              </p>
              <p className="text-sm text-muted-foreground">{error}</p>
            </div>
          </div>
        </Card>
      )}

      {/* Loading */}
      {loading && (
        <Card className="p-8">
          <div className="flex flex-col items-center gap-3">
            <Loader2 className="w-8 h-8 animate-spin text-primary" />
            <p className="text-sm text-muted-foreground">
              {t("download.fetchingPlaylist")}
            </p>
          </div>
        </Card>
      )}

      {/* Playlist Info */}
      {playlist && !loading && (
        <div className="space-y-4">
          <Card className="p-4">
            <div className="flex items-center gap-3 mb-4">
              <List className="w-5 h-5 text-primary" />
              <div>
                <h3 className="font-semibold">{playlist.title}</h3>
                <p className="text-sm text-muted-foreground">
                  {t("download.videosCount", { count: playlist.entryCount })}
                </p>
              </div>
            </div>

            {/* Range Selection */}
            <div className="flex gap-2 mb-4">
              <div className="flex-1">
                <label className="text-sm text-muted-foreground mb-1 block">
                  {t("download.rangeStart")}
                </label>
                <Input
                  type="number"
                  min="1"
                  max={playlist.entryCount}
                  value={startIndex}
                  onChange={(e) => setStartIndex(e.target.value)}
                  className="h-9"
                />
              </div>
              <div className="flex-1">
                <label className="text-sm text-muted-foreground mb-1 block">
                  {t("download.rangeEnd")}
                </label>
                <Input
                  type="number"
                  min="1"
                  max={playlist.entryCount}
                  value={endIndex}
                  onChange={(e) => setEndIndex(e.target.value)}
                  className="h-9"
                />
              </div>
            </div>

            <Button
              onClick={handleDownloadPlaylist}
              disabled={starting}
              className="w-full"
            >
              {starting && <Loader2 className="w-4 h-4 animate-spin" />}
              {t("download.downloadSelected")} (
              {(parseInt(endIndex) || playlist.entryCount) -
                (parseInt(startIndex) || 1) +
                1}
              )
            </Button>
          </Card>
        </div>
      )}
    </div>
  );
}
