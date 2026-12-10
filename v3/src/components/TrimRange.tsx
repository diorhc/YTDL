import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AnimatePresence, m } from "motion/react";
import { ChevronDown, Play, RotateCcw, Scissors } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { formatTime, parseTime, sectionFor } from "@/lib/time";
import { youtubeId } from "@/lib/links";
import { cn } from "@/lib/utils";

// Two native range inputs stacked on one track: only the thumbs take the pointer.
const THUMB =
  "pointer-events-none absolute inset-0 h-full w-full appearance-none bg-transparent " +
  "[&::-webkit-slider-thumb]:pointer-events-auto [&::-webkit-slider-thumb]:h-4 " +
  "[&::-webkit-slider-thumb]:w-4 [&::-webkit-slider-thumb]:cursor-grab " +
  "[&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-full " +
  "[&::-webkit-slider-thumb]:border-2 [&::-webkit-slider-thumb]:border-solid [&::-webkit-slider-thumb]:border-primary " +
  "[&::-webkit-slider-thumb]:bg-background [&::-webkit-slider-thumb]:shadow " +
  "active:[&::-webkit-slider-thumb]:cursor-grabbing focus-visible:outline-none " +
  "focus-visible:[&::-webkit-slider-thumb]:ring-2 focus-visible:[&::-webkit-slider-thumb]:ring-ring";

/**
 * "Download only a part": a timeline with start/end handles, exact time
 * fields, the fragment length and, for YouTube, a preview of the fragment.
 * Reports the yt-dlp section ("1:30-2:45") or undefined for the whole video.
 */
export function TrimRange({
  url,
  duration,
  onChange,
}: {
  url: string;
  duration?: number;
  onChange: (section: string | undefined) => void;
}) {
  const { t } = useTranslation();
  const max = duration && duration > 0 ? Math.floor(duration) : undefined;
  const [open, setOpen] = useState(false);
  const [start, setStart] = useState(0);
  const [end, setEnd] = useState(max ?? 0);
  const [startText, setStartText] = useState("");
  const [endText, setEndText] = useState("");
  const [preview, setPreview] = useState<{ s: number; e: number } | null>(null);
  const ytId = youtubeId(url);

  // Collapsing the panel only hides it: the range still applies (on phones
  // it has to be folded away to reach the quality list). Reset clears it.
  const section = sectionFor(start, end, max);
  useEffect(() => onChange(section), [section, onChange]);

  useEffect(() => setStartText(formatTime(start)), [start]);
  useEffect(() => setEndText(end > 0 ? formatTime(end) : ""), [end]);

  const commitStart = () => {
    const v = parseTime(startText);
    if (v === null || v >= (end || Infinity)) return setStartText(formatTime(start));
    setStart(Math.max(0, v));
  };
  const commitEnd = () => {
    const v = parseTime(endText);
    if (v === null || v <= start) return setEndText(end > 0 ? formatTime(end) : "");
    setEnd(max ? Math.min(max, v) : v);
  };
  const reset = () => {
    setStart(0);
    setEnd(max ?? 0);
    setPreview(null);
  };

  const length = end > start ? end - start : 0;
  const pct = (v: number) => (max ? (v / max) * 100 : 0);

  return (
    <div className="mt-3 rounded-xl border border-border/70 bg-background/40">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-full items-center gap-2 px-3 py-2 text-start text-xs"
      >
        <Scissors className="h-3.5 w-3.5 text-muted-foreground" aria-hidden />
        <span className="font-medium">{t("download.trimTitle")}</span>
        <span
          className={cn(
            "num ms-auto truncate",
            section ? "font-medium text-primary" : "text-muted-foreground",
          )}
        >
          {section
            ? `${formatTime(start)} – ${formatTime(end)} · ${formatTime(length)}`
            : t("download.trimWhole")}
        </span>
        <ChevronDown
          className={cn("h-3.5 w-3.5 shrink-0 text-muted-foreground transition-transform", open && "rotate-180")}
          aria-hidden
        />
      </button>

      <AnimatePresence initial={false}>
        {open && (
          <m.div
            key="panel"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.18, ease: [0.2, 0, 0, 1] }}
            className="overflow-hidden"
          >
            <div className="flex flex-col gap-3 px-3 pb-3">
              {preview && ytId && (
                <div className="aspect-video max-h-44 overflow-hidden rounded-lg bg-black">
                  <iframe
                    key={`${preview.s}-${preview.e}`}
                    title={t("download.trimPreview")}
                    src={`https://www.youtube-nocookie.com/embed/${ytId}?start=${preview.s}&end=${preview.e}&autoplay=1&rel=0`}
                    allow="autoplay; encrypted-media"
                    className="h-full w-full"
                  />
                </div>
              )}

              {max ? (
                <div className="relative h-5">
                  <div className="absolute inset-x-0 top-1/2 h-1.5 -translate-y-1/2 rounded-full bg-muted" />
                  <div
                    className="absolute top-1/2 h-1.5 -translate-y-1/2 rounded-full bg-primary"
                    style={{ insetInlineStart: `${pct(start)}%`, width: `${pct(end) - pct(start)}%` }}
                  />
                  <input
                    type="range"
                    min={0}
                    max={max}
                    step={1}
                    value={start}
                    onChange={(e) => setStart(Math.min(Number(e.target.value), end - 1))}
                    aria-label={t("download.trimStart")}
                    aria-valuetext={formatTime(start)}
                    className={THUMB}
                  />
                  <input
                    type="range"
                    min={0}
                    max={max}
                    step={1}
                    value={end}
                    onChange={(e) => setEnd(Math.max(Number(e.target.value), start + 1))}
                    aria-label={t("download.trimEnd")}
                    aria-valuetext={formatTime(end)}
                    className={THUMB}
                  />
                </div>
              ) : null}

              <div className="flex flex-wrap items-center gap-2 text-xs">
                <Input
                  value={startText}
                  onChange={(e) => setStartText(e.target.value)}
                  onBlur={commitStart}
                  onKeyDown={(e) => e.key === "Enter" && commitStart()}
                  placeholder="0:00"
                  aria-label={t("download.trimStart")}
                  className="num h-7 w-20 rounded-full px-3 text-xs"
                />
                <span aria-hidden className="text-muted-foreground">–</span>
                <Input
                  value={endText}
                  onChange={(e) => setEndText(e.target.value)}
                  onBlur={commitEnd}
                  onKeyDown={(e) => e.key === "Enter" && commitEnd()}
                  placeholder={max ? formatTime(max) : "1:00"}
                  aria-label={t("download.trimEnd")}
                  className="num h-7 w-20 rounded-full px-3 text-xs"
                />
                {length > 0 && (
                  <span className="num text-muted-foreground">
                    {t("download.trimLength", { len: formatTime(length) })}
                  </span>
                )}
                <div className="ms-auto flex items-center gap-1">
                  {ytId && section && (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-7 rounded-full px-2.5 text-xs"
                      onClick={() => setPreview({ s: Math.floor(start), e: Math.ceil(end) })}
                    >
                      <Play className="me-1 h-3 w-3" />
                      {t("download.trimPreview")}
                    </Button>
                  )}
                  {section && (
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7 rounded-full"
                      onClick={reset}
                      aria-label={t("download.trimReset")}
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                    </Button>
                  )}
                </div>
              </div>
            </div>
          </m.div>
        )}
      </AnimatePresence>
    </div>
  );
}
