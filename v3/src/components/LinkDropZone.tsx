import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { useSetAtom } from "jotai";
import { AnimatePresence, m } from "motion/react";
import { Link2 } from "lucide-react";
import { toast } from "sonner";
import { parseHttpUrl } from "@/lib/links";
import { sharedUrlAtom } from "@/store/atoms";

/** First http(s) link in dropped data: a uri-list first, then plain text. */
export function linkFromDrop(uriList: string, text: string): string | null {
  const candidates = [
    ...uriList.split(/\r?\n/).filter((l) => l && !l.startsWith("#")),
    ...(text.match(/https?:\/\/[^\s<>"']+/gi) ?? []),
  ];
  for (const c of candidates) {
    const url = parseHttpUrl(c.trim());
    if (url) return url.toString();
  }
  return null;
}

const carriesText = (e: DragEvent) => {
  const types = Array.from(e.dataTransfer?.types ?? []);
  return types.includes("text/uri-list") || types.includes("text/plain");
};

const isEditable = (t: EventTarget | null) =>
  t instanceof HTMLElement &&
  (t.isContentEditable || t.closest("input, textarea, [contenteditable='true']") !== null);

/**
 * Drag a link from the browser onto any part of the window: the Download page
 * opens with it filled in. Text fields keep their normal drop behavior.
 */
export function LinkDropZone() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const setSharedUrl = useSetAtom(sharedUrlAtom);
  const [active, setActive] = useState(false);
  // dragenter/dragleave fire for every child element; count to know when we left.
  const depth = useRef(0);

  useEffect(() => {
    const enter = (e: DragEvent) => {
      if (!carriesText(e)) return;
      depth.current += 1;
      setActive(true);
    };
    const over = (e: DragEvent) => {
      if (!carriesText(e) || isEditable(e.target)) return;
      e.preventDefault(); // allow dropping here
      if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    };
    const leave = (e: DragEvent) => {
      if (!carriesText(e)) return;
      depth.current = Math.max(0, depth.current - 1);
      if (depth.current === 0) setActive(false);
    };
    const drop = (e: DragEvent) => {
      depth.current = 0;
      setActive(false);
      if (!carriesText(e) || isEditable(e.target)) return;
      e.preventDefault();
      const url = linkFromDrop(
        e.dataTransfer?.getData("text/uri-list") ?? "",
        e.dataTransfer?.getData("text/plain") ?? "",
      );
      if (!url) {
        toast.error(t("download.dropNoLink"));
        return;
      }
      setSharedUrl(url);
      navigate("/download");
      toast.success(t("download.dropAdded"));
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", over);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", over);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  }, [navigate, setSharedUrl, t]);

  return (
    <AnimatePresence>
      {active && (
        <m.div
          key="drop"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.12 }}
          className="pointer-events-none fixed inset-0 z-[90] flex items-center justify-center bg-background/60 p-6 backdrop-blur-sm"
        >
          <m.div
            initial={{ scale: 0.96 }}
            animate={{ scale: 1 }}
            exit={{ scale: 0.96 }}
            transition={{ type: "spring", stiffness: 520, damping: 38 }}
            className="surface flex w-full max-w-sm flex-col items-center gap-3 rounded-surface border-2 border-dashed border-primary/50 px-6 py-8 text-center"
          >
            <div className="flex h-11 w-11 items-center justify-center rounded-full bg-primary/10 text-primary">
              <Link2 className="h-5 w-5" />
            </div>
            <p className="text-sm font-semibold">{t("download.dropTitle")}</p>
            <p className="text-xs text-muted-foreground">{t("download.dropHint")}</p>
          </m.div>
        </m.div>
      )}
    </AnimatePresence>
  );
}
