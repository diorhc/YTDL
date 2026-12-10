import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { CalendarClock, Radio } from "lucide-react";
import type { LiveMode } from "@/lib/tauri";
import { cn } from "@/lib/utils";
import { Switch } from "@/components/ui/switch";

/** "in 2 h 5 min" style countdown, in the UI language. */
function useCountdown(target?: number): string | null {
  const { i18n } = useTranslation();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!target) return;
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, [target]);
  if (!target) return null;
  const minutes = Math.round((target * 1000 - now) / 60_000);
  if (minutes <= 0) return null;
  const rtf = new Intl.RelativeTimeFormat(i18n.language, { numeric: "auto" });
  if (minutes < 60) return rtf.format(minutes, "minute");
  const hours = Math.round(minutes / 60);
  if (hours < 48) return rtf.format(hours, "hour");
  return rtf.format(Math.round(hours / 24), "day");
}

/**
 * Quality dialog panel for a live stream (record from the start or from
 * now) or a scheduled stream / premiere (wait, then record it whole).
 */
/** Extra choices for a recording: save the chat, cut into parts. */
export type LiveExtras = { chat: boolean; splitMinutes: number };

const SPLITS = [0, 30, 60, 120];

function LiveExtrasRow({
  value,
  onChange,
}: {
  value: LiveExtras;
  onChange: (v: LiveExtras) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-border/60 pt-2">
      <label className="inline-flex items-center gap-2">
        <Switch
          checked={value.chat}
          onCheckedChange={(chat) => onChange({ ...value, chat })}
          aria-label={t("download.liveChat")}
        />
        <span>{t("download.liveChat")}</span>
      </label>
      <label className="ms-auto inline-flex items-center gap-2">
        <span className="text-muted-foreground">{t("download.liveSplit")}</span>
        <select
          value={value.splitMinutes}
          onChange={(e) => onChange({ ...value, splitMinutes: Number(e.target.value) })}
          className="h-7 rounded-full border border-border bg-background px-2.5 text-xs"
        >
          {SPLITS.map((m) => (
            <option key={m} value={m}>
              {m === 0
                ? t("download.liveSplitOff")
                : m < 60
                  ? t("download.liveSplitMinutes", { count: m })
                  : t("download.liveSplitHours", { count: m / 60 })}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}

export function LivePanel({
  upcoming,
  releaseTimestamp,
  mode,
  onModeChange,
  extras,
  onExtrasChange,
}: {
  upcoming: boolean;
  releaseTimestamp?: number;
  mode: LiveMode;
  onModeChange: (mode: LiveMode) => void;
  extras: LiveExtras;
  onExtrasChange: (v: LiveExtras) => void;
}) {
  const { t, i18n } = useTranslation();
  const countdown = useCountdown(upcoming ? releaseTimestamp : undefined);

  if (upcoming) {
    const when = releaseTimestamp
      ? new Intl.DateTimeFormat(i18n.language, {
          dateStyle: "medium",
          timeStyle: "short",
        }).format(new Date(releaseTimestamp * 1000))
      : null;
    return (
      <div className="mt-3 flex items-start gap-2.5 rounded-lg border border-border bg-muted/30 px-3 py-2.5 text-xs">
        <CalendarClock
          className="mt-0.5 h-4 w-4 shrink-0 text-primary"
          aria-hidden
        />
        <div className="min-w-0 space-y-0.5">
          <p className="font-medium text-foreground">
            {when
              ? t("download.liveUpcomingAt", { when })
              : t("download.liveUpcoming")}
            {countdown && (
              <span className="text-muted-foreground"> · {countdown}</span>
            )}
          </p>
          <p className="text-muted-foreground">{t("download.liveUpcomingHint")}</p>
          <LiveExtrasRow value={extras} onChange={onExtrasChange} />
        </div>
      </div>
    );
  }

  const options: { value: LiveMode; label: string }[] = [
    { value: "from_start", label: t("download.liveFromStart") },
    { value: "now", label: t("download.liveFromNow") },
  ];
  return (
    <div className="mt-3 rounded-lg border border-border bg-muted/30 px-3 py-2.5 text-xs">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <span className="inline-flex items-center gap-1.5 font-semibold text-status-error">
          <Radio className="h-3.5 w-3.5" aria-hidden />
          {t("download.liveNow")}
        </span>
        <div
          role="radiogroup"
          aria-label={t("download.liveNow")}
          className="ms-auto inline-flex rounded-md bg-background p-0.5"
        >
          {options.map((o) => (
            <button
              key={o.value}
              type="button"
              role="radio"
              aria-checked={mode === o.value}
              onClick={() => onModeChange(o.value)}
              className={cn(
                "rounded px-2.5 py-1 font-medium transition-colors",
                mode === o.value
                  ? "bg-primary text-primary-foreground"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              {o.label}
            </button>
          ))}
        </div>
      </div>
      <p className="mt-1.5 text-muted-foreground">{t("download.liveHint")}</p>
      <LiveExtrasRow value={extras} onChange={onExtrasChange} />
    </div>
  );
}
