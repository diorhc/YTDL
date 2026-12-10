import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { commands, type RssFeed } from "@/lib/tauri";

/** Keywords arrive as a JSON string from the DB ("[]") or as an array. */
export function keywordsToText(raw: RssFeed["keywords"] | string | undefined) {
  if (Array.isArray(raw)) return raw.join(", ");
  if (typeof raw === "string" && raw.trim().startsWith("[")) {
    try {
      const list = JSON.parse(raw) as unknown;
      if (Array.isArray(list)) return list.map(String).join(", ");
    } catch {
      /* fall through */
    }
  }
  return typeof raw === "string" ? raw : "";
}

export function textToKeywords(text: string): string[] {
  return text
    .split(/[,\n]/)
    .map((k) => k.trim())
    .filter((k) => k && k !== "-");
}

/**
 * Per-channel auto-download: new videos that match the keywords are queued
 * automatically by the background RSS check.
 */
export function FeedSettingsDialog({
  feed,
  open,
  onOpenChange,
  onSaved,
}: {
  feed: RssFeed | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSaved: () => void;
}) {
  const { t } = useTranslation();
  const [auto, setAuto] = useState(false);
  const [watchLive, setWatchLive] = useState(false);
  const [keywords, setKeywords] = useState("");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (feed && open) {
      setAuto(Boolean(feed.autoDownload));
      setWatchLive(Boolean(feed.watchLive));
      setKeywords(keywordsToText(feed.keywords));
    }
  }, [feed, open]);

  const save = async () => {
    if (!feed) return;
    setSaving(true);
    try {
      await commands.updateFeedSettings(
        feed.id,
        JSON.stringify(textToKeywords(keywords)),
        auto,
      );
      if (Boolean(feed.watchLive) !== watchLive) {
        await commands.setFeedWatchLive(feed.id, watchLive);
      }
      toast.success(t("rss.feedSettingsSaved"));
      onSaved();
      onOpenChange(false);
    } catch (err) {
      toast.error(String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-md rounded-surface">
        <DialogHeader>
          <DialogTitle>{t("rss.feedSettings")}</DialogTitle>
          <DialogDescription className="truncate">
            {feed?.channelName || feed?.title}
          </DialogDescription>
        </DialogHeader>

        <label className="flex items-start justify-between gap-4">
          <span>
            <span className="block text-sm font-medium">
              {t("rss.autoDownloadFeed")}
            </span>
            <span className="block text-xs text-muted-foreground">
              {t("rss.autoDownloadFeedDesc")}
            </span>
          </span>
          <Switch checked={auto} onCheckedChange={setAuto} />
        </label>

        <label className="flex items-start justify-between gap-4">
          <span>
            <span className="block text-sm font-medium">{t("rss.watchLive")}</span>
            <span className="block text-xs text-muted-foreground">{t("rss.watchLiveDesc")}</span>
          </span>
          <Switch checked={watchLive} onCheckedChange={setWatchLive} />
        </label>

        <div className="space-y-1.5">
          <label htmlFor="feed-keywords" className="text-sm font-medium">
            {t("rss.keywords")}
          </label>
          <Input
            id="feed-keywords"
            value={keywords}
            onChange={(e) => setKeywords(e.target.value)}
            placeholder={t("rss.keywordsPlaceholder")}
            className="rounded-full"
          />
          <p className="text-xs text-muted-foreground">
            {t("rss.keywordsHint")}
          </p>
        </div>

        <DialogFooter className="gap-2 sm:gap-0">
          <Button
            variant="outline"
            className="rounded-full"
            onClick={() => onOpenChange(false)}
          >
            {t("common.cancel")}
          </Button>
          <Button
            className="rounded-full"
            onClick={() => void save()}
            disabled={saving}
          >
            {t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
