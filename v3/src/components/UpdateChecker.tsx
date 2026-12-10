import { useEffect } from "react";
import { toast } from "sonner";
import { commands } from "@/lib/tauri";
import i18n from "@/i18n";

const LAST_CHECK_KEY = "ytdl.lastToolUpdateCheck";
const DENO_HINT_KEY = "ytdl.denoHintDismissedAt";
const DENO_HINT_INTERVAL_MS = 7 * 24 * 60 * 60 * 1000;
const CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000;

const t = (key: string, opts?: Record<string, unknown>) => i18n.t(key, opts);

/** Run at most once per day; network checks on every launch are noise. */
export function shouldCheckNow(now: number, last: string | null): boolean {
  const lastMs = last ? Number(last) : 0;
  return !Number.isFinite(lastMs) || now - lastMs >= CHECK_INTERVAL_MS;
}

async function updateYtdlp(latest: string | null) {
  try {
    await commands.updateYtdlp();
    toast.success(
      latest
        ? t("update.ytdlpUpdatedTo", { version: latest })
        : t("update.ytdlpSuccess"),
    );
  } catch (err) {
    toast.error(t("update.ytdlpFailed", { error: String(err) }));
  }
}

/**
 * Background component updates (replaces the blocking modal on every start).
 *
 * - yt-dlp: sites change constantly, so an outdated yt-dlp is the #1 cause of
 *   failed downloads. With "auto_update_ytdlp" on (default) it is updated
 *   silently and a toast confirms it; otherwise a toast offers the update.
 * - ffmpeg: ~100 MB and rarely urgent, so it's only offered via a toast.
 */
export function UpdateChecker() {
  useEffect(() => {
    let cancelled = false;

    // No JavaScript runtime → yt-dlp silently loses YouTube formats.
    // Offer Deno (at most weekly once dismissed); desktop only.
    const offerDeno = async () => {
      const dismissed = Number(localStorage.getItem(DENO_HINT_KEY) || 0);
      if (Date.now() - dismissed < DENO_HINT_INTERVAL_MS) return;
      const platform = await commands.getPlatform().catch(() => "");
      if (platform === "android" || platform === "ios") return;
      const version = await commands.checkDeno().catch(() => null);
      if (version || cancelled) return;
      toast.warning(t("update.denoMissing"), {
        description: t("update.denoMissingDesc"),
        duration: Infinity,
        onDismiss: () =>
          localStorage.setItem(DENO_HINT_KEY, String(Date.now())),
        action: {
          label: t("setup.install"),
          onClick: () => {
            const id = toast.loading(t("update.denoInstalling"));
            commands
              .installDeno()
              .then((v) =>
                toast.success(t("update.denoInstalled", { version: v }), {
                  id,
                }),
              )
              .catch((err) =>
                toast.error(t("update.denoFailed", { error: String(err) }), {
                  id,
                }),
              );
          },
        },
      });
    };

    const run = async () => {
      void offerDeno();
      if (!shouldCheckNow(Date.now(), localStorage.getItem(LAST_CHECK_KEY))) {
        return;
      }
      localStorage.setItem(LAST_CHECK_KEY, String(Date.now()));

      const [settings, current, latest, ffmpegUpdate] = await Promise.all([
        commands.getSettings().catch(() => ({}) as Record<string, string>),
        commands.getYtdlpVersion().catch(() => null),
        commands.getYtdlpLatestVersion().catch(() => null),
        commands.checkFfmpegUpdate().catch(() => false),
      ]);
      if (cancelled) return;

      // Unknown versions (offline, not installed) are left to the Setup page.
      if (current && latest && current.trim() !== latest.trim()) {
        if (settings.auto_update_ytdlp !== "false") {
          await updateYtdlp(latest);
        } else {
          toast.info(t("update.ytdlpAvailable", { version: latest }), {
            duration: 15000,
            action: {
              label: t("update.updateNow"),
              onClick: () => void updateYtdlp(latest),
            },
          });
        }
      }

      if (ffmpegUpdate && !cancelled) {
        toast.info(t("update.ffmpegAvailable"), {
          duration: 15000,
          action: {
            label: t("update.updateNow"),
            onClick: () => {
              const id = toast.loading(t("update.updating"));
              commands
                .updateFfmpeg()
                .then(() => toast.success(t("update.ffmpegSuccess"), { id }))
                .catch((err) =>
                  toast.error(
                    t("update.ffmpegFailed", { error: String(err) }),
                    {
                      id,
                    },
                  ),
                );
            },
          },
        });
      }
    };
    // Let the UI settle first; this is background work.
    const timer = window.setTimeout(() => void run(), 4000);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, []);

  return null;
}
