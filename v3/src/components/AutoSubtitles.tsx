import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { listen } from "@tauri-apps/api/event";
import { events, commands } from "@/lib/tauri";
import { takeAutoSubs, type AutoSubsPlan } from "@/lib/autoSubs";
import { startTranslation, waitForTranscript } from "@/lib/translateJob";
import { TRANSLATE_TARGETS } from "@/lib/languages";

/** Says so when a watched channel went live and its recording started. */
export function LiveRecordingToasts() {
  const { t } = useTranslation();
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void listen<{ channel: string; title: string }>("live-recording-started", (e) =>
      toast(t("rss.liveStarted", { channel: e.payload.channel }), { description: e.payload.title }),
    ).then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [t]);
  return null;
}

/**
 * Runs "download → transcribe → translate → embed" for downloads that asked
 * for subtitles in the quality dialog. Mounted once; shows one toast per
 * video that follows the steps.
 */
export function AutoSubtitles() {
  const { t } = useTranslation();
  const navigate = useNavigate();

  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void events
      .onDownloadComplete((e) => {
        const plan = takeAutoSubs(e.id);
        if (plan && e.outputPath) void run(e.outputPath, plan);
      })
      .then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };

    async function run(video: string, plan: AutoSubsPlan) {
      const name = video.split(/[\\/]/).pop() ?? video;
      const toastId = toast.loading(t("autoSubs.transcribing", { name }));
      const step = (key: string, percent?: number) =>
        toast.loading(
          percent != null
            ? `${t(key, { name })} ${Math.round(percent)}%`
            : t(key, { name }),
          { id: toastId },
        );
      try {
        const settings = await commands.getSettings();
        if (settings.transcription_configured !== "true") {
          toast.error(t("autoSubs.notConfigured"), {
            id: toastId,
            action: { label: t("autoSubs.setUp"), onClick: () => navigate("/transcribe") },
          });
          return;
        }
        const model =
          settings.transcribe_provider === "local"
            ? settings.local_model_id || "whisper-base"
            : settings.openai_model || "whisper-1";
        const tid = await commands.startTranscription(video, model);
        const spoken = await waitForTranscript(tid, (p) => step("autoSubs.transcribing", p));

        let subsId = tid;
        const same = (spoken.language ?? "").split("-")[0] === plan.lang.split("-")[0];
        if (plan.lang && !same) {
          step("autoSubs.translating");
          const english = TRANSLATE_TARGETS.find((l) => l.code === plan.lang)?.english ?? plan.lang;
          const started = await startTranslation(tid, plan.lang, english);
          await waitForTranscript(started.id, (p) => step("autoSubs.translating", p));
          subsId = started.id;
        }

        step(plan.burn ? "autoSubs.burning" : "autoSubs.embedding");
        const offProgress = plan.burn
          ? await events.onEmbedProgress((p) => {
              if (p.id === subsId) step("autoSubs.burning", p.progress);
            })
          : undefined;
        try {
          const out = await commands.embedTranscript(subsId, video, plan.burn);
          toast.success(t("autoSubs.done", { file: out.split(/[\\/]/).pop() }), {
            id: toastId,
            duration: 10000,
            action: {
              label: t("transcribe.showInFolder"),
              onClick: () => void commands.revealPath(out).catch(() => {}),
            },
          });
        } finally {
          offProgress?.();
        }
      } catch (err) {
        toast.error(t("autoSubs.failed", { name, error: String(err instanceof Error ? err.message : err) }), {
          id: toastId,
        });
      }
    }
  }, [t, navigate]);

  return null;
}
