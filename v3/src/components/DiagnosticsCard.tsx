import { useState } from "react";
import { useTranslation } from "react-i18next";
import { save } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import {
  AlertTriangle,
  Bug,
  CheckCircle2,
  Copy,
  Download,
  Loader2,
  Stethoscope,
  Wrench,
  XCircle,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { commands, type DiagnosticCheck } from "@/lib/tauri";
import { cn } from "@/lib/utils";
import { useSettings } from "@/hooks/useSettings";

const ISSUES_URL = "https://github.com/diorhc/YTDL/issues/new";

/** A pre-filled GitHub issue: the summary goes in the URL, the full report
 * is on the clipboard (URLs have a length limit). */
export function issueUrl(checks: DiagnosticCheck[], report: string, pasteHint: string): string {
  const version = /^YTDL\s+(\S+)/m.exec(report)?.[1] ?? "";
  const lines = checks.map((c) => `- ${c.status === "ok" ? "✅" : c.status === "warn" ? "⚠️" : "❌"} ${c.id}: ${c.detail}`);
  const body = [
    "**What happened?**",
    "",
    "",
    "**Checks**",
    ...lines,
    "",
    `<!-- ${pasteHint} -->`,
    "```",
    "",
    "```",
  ].join("\n");
  const title = version ? `[${version}] ` : "";
  return `${ISSUES_URL}?title=${encodeURIComponent(title)}&body=${encodeURIComponent(body)}`;
}

const ICON = {
  ok: <CheckCircle2 className="h-4 w-4 text-status-done" aria-hidden />,
  warn: <AlertTriangle className="h-4 w-4 text-status-paused" aria-hidden />,
  fail: <XCircle className="h-4 w-4 text-status-error" aria-hidden />,
} as const;

/**
 * Settings → Advanced: checks yt-dlp, ffmpeg, Deno, cookies, the network and
 * the disk in one go, and copies or saves a report for a bug report.
 */
export function DiagnosticsCard() {
  const { t } = useTranslation();
  const [running, setRunning] = useState(false);
  const [checks, setChecks] = useState<DiagnosticCheck[] | null>(null);
  const [report, setReport] = useState("");
  const [fixing, setFixing] = useState<string | null>(null);
  const { selectDirectory } = useSettings();

  /** What "Fix" does for a failed check, if anything can be done here. */
  const fixFor = (c: DiagnosticCheck): (() => Promise<unknown>) | null => {
    if (c.status === "ok") return null;
    switch (c.id) {
      case "ytdlp":
        return () => commands.installYtdlp();
      case "ffmpeg":
        return () => commands.installFfmpeg();
      case "deno":
        return () => commands.installDeno();
      case "disk":
        return () => selectDirectory();
      default:
        return null;
    }
  };

  const fix = async (c: DiagnosticCheck, action: () => Promise<unknown>) => {
    setFixing(c.id);
    try {
      await action();
      await run();
    } catch (e) {
      toast.error(t("diagnostics.fixFailed", { error: String(e) }));
    } finally {
      setFixing(null);
    }
  };

  const reportIssue = async () => {
    if (!checks) return;
    await navigator.clipboard.writeText(report).catch(() => {});
    toast.info(t("diagnostics.issueClipboard"));
    await commands
      .openExternal(issueUrl(checks, report, t("diagnostics.issuePaste")))
      .catch((e) => toast.error(String(e)));
  };

  const run = async () => {
    setRunning(true);
    try {
      const result = await commands.runDiagnostics();
      setChecks(result.checks);
      setReport(result.report);
    } catch (e) {
      toast.error(t("diagnostics.failed", { error: String(e) }));
    } finally {
      setRunning(false);
    }
  };

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(report);
      toast.success(t("diagnostics.copied"));
    } catch (e) {
      toast.error(String(e));
    }
  };

  const saveReport = async () => {
    const stamp = new Date().toISOString().slice(0, 10);
    const path = await save({
      defaultPath: `ytdl-diagnostics-${stamp}.txt`,
      filters: [{ name: "Text", extensions: ["txt"] }],
    }).catch(() => null);
    if (!path) return;
    try {
      await commands.saveDiagnosticsReport(path, report);
      toast.success(t("diagnostics.saved"));
    } catch (e) {
      toast.error(String(e));
    }
  };

  const problems = checks?.filter((c) => c.status !== "ok").length ?? 0;

  return (
    <div className="space-y-3 p-4 sm:p-5">
      <div className="flex flex-col gap-3 md:flex-row md:items-center md:gap-6">
        <div className="min-w-0 flex-1 space-y-1">
          <p className="flex items-center gap-2 text-sm font-semibold">
            <Stethoscope className="h-4 w-4 text-primary" aria-hidden />
            {t("diagnostics.title")}
          </p>
          <p className="text-xs leading-relaxed text-muted-foreground">
            {t("diagnostics.desc")}
          </p>
        </div>
        <Button
          variant="secondary"
          className="h-9 rounded-full"
          onClick={() => void run()}
          disabled={running}
        >
          {running ? (
            <Loader2 className="me-1.5 h-4 w-4 animate-spin" />
          ) : (
            <Stethoscope className="me-1.5 h-4 w-4" />
          )}
          {running
            ? t("diagnostics.running")
            : checks
              ? t("diagnostics.runAgain")
              : t("diagnostics.run")}
        </Button>
      </div>

      {checks && (
        <div className="space-y-3" aria-live="polite">
          <p
            className={cn(
              "text-xs font-medium",
              problems ? "text-status-paused" : "text-status-done",
            )}
          >
            {problems
              ? t("diagnostics.problems", { count: problems })
              : t("diagnostics.allGood")}
          </p>
          <ul className="divide-y divide-border rounded-lg border border-border">
            {checks.map((c) => (
              <li key={c.id} className="flex items-start gap-2.5 px-3 py-2">
                <span className="mt-0.5 shrink-0">{ICON[c.status]}</span>
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-baseline justify-between gap-x-3">
                    <span className="text-sm font-medium">
                      {t(`diagnostics.check.${c.id}`)}
                    </span>
                    <span className="num truncate text-xs text-muted-foreground">
                      {c.detail}
                    </span>
                  </div>
                  {c.hint && c.status !== "ok" && (
                    <p className="mt-0.5 text-xs text-muted-foreground">
                      {t(`diagnostics.hint.${c.hint}`)}
                    </p>
                  )}
                </div>
                {(() => {
                  const action = fixFor(c);
                  if (!action) return null;
                  return (
                    <Button
                      variant="secondary"
                      size="sm"
                      className="h-7 shrink-0 self-center rounded-full px-3 text-xs"
                      disabled={fixing !== null || running}
                      onClick={() => void fix(c, action)}
                    >
                      {fixing === c.id ? (
                        <Loader2 className="me-1 h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Wrench className="me-1 h-3.5 w-3.5" />
                      )}
                      {c.id === "disk" ? t("diagnostics.chooseFolder") : t("diagnostics.fix")}
                    </Button>
                  );
                })()}
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap justify-end gap-2">
            <Button
              variant="outline"
              size="sm"
              className="h-8 rounded-full"
              onClick={() => void copy()}
            >
              <Copy className="me-1.5 h-3.5 w-3.5" />
              {t("diagnostics.copy")}
            </Button>
            <Button
              variant="outline"
              size="sm"
              className="h-8 rounded-full"
              onClick={() => void saveReport()}
            >
              <Download className="me-1.5 h-3.5 w-3.5" />
              {t("diagnostics.save")}
            </Button>
            <Button
              variant="outline"
              size="sm"
              className="h-8 rounded-full"
              onClick={() => void reportIssue()}
            >
              <Bug className="me-1.5 h-3.5 w-3.5" />
              {t("diagnostics.reportIssue")}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
