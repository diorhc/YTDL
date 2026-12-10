import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { useTheme } from "next-themes";
import { toast } from "sonner";
import {
  ClipboardPaste,
  Download,
  Globe,
  Home,
  Info,
  Mic,
  Monitor,
  Moon,
  PauseCircle,
  PlayCircle,
  Rss,
  Search,
  Settings,
  Sun,
  type LucideIcon,
} from "lucide-react";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { commands } from "@/lib/tauri";
import { detectLinkKind } from "@/lib/links";
import { cn } from "@/lib/utils";

export const OPEN_COMMAND_PALETTE = "ytdl:open-command-palette";

type Command = {
  id: string;
  group: string;
  label: string;
  keywords?: string;
  icon: LucideIcon;
  run: () => void | Promise<void>;
};

/**
 * Ctrl/⌘+K palette: jump anywhere and run common actions from the keyboard.
 * Built on the app's Radix Dialog (focus trap, Esc, animation) — no extra deps.
 */
export function CommandPalette() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { setTheme } = useTheme();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen((o) => !o);
      }
    };
    const onOpen = () => setOpen(true);
    window.addEventListener("keydown", onKey);
    window.addEventListener(OPEN_COMMAND_PALETTE, onOpen);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener(OPEN_COMMAND_PALETTE, onOpen);
    };
  }, []);

  const setThemeAndSave = useCallback(
    (theme: "light" | "dark" | "system") => {
      setTheme(theme);
      void commands.saveSetting("theme", theme).catch(() => {});
    },
    [setTheme],
  );

  const allCommands = useMemo<Command[]>(() => {
    const go = t("palette.goTo");
    const act = t("palette.actions");
    const theme = t("palette.theme");
    const nav = (
      id: string,
      path: string,
      labelKey: string,
      icon: LucideIcon,
    ) => ({
      id,
      group: go,
      label: t(labelKey),
      icon,
      run: () => navigate(path),
    });
    return [
      {
        id: "paste-download",
        group: act,
        label: t("palette.downloadClipboard"),
        keywords: "paste clipboard url link вставить ссылка",
        icon: ClipboardPaste,
        run: async () => {
          let text = "";
          try {
            text = (await navigator.clipboard.readText()).trim();
          } catch {
            /* clipboard unavailable */
          }
          if (detectLinkKind(text) === "invalid") {
            toast.error(t("palette.noLinkInClipboard"));
            return;
          }
          try {
            await commands.startDownload(text);
            toast.success(t("palette.downloadStarted"));
            navigate("/download");
          } catch (err) {
            toast.error(
              t("download.startFailedWithError", { error: String(err) }),
            );
          }
        },
      },
      {
        id: "pause-all",
        group: act,
        label: t("download.pauseAll"),
        icon: PauseCircle,
        run: async () => {
          const n = await commands.pauseAllDownloads().catch(() => 0);
          toast.success(t("download.pausedCount", { count: n }));
        },
      },
      {
        id: "resume-all",
        group: act,
        label: t("download.resumeAll"),
        icon: PlayCircle,
        run: async () => {
          const n = await commands.resumeAllDownloads().catch(() => 0);
          toast.success(t("download.resumedCount", { count: n }));
        },
      },
      nav("nav-home", "/", "nav.home", Home),
      nav("nav-download", "/download", "nav.download", Download),
      nav("nav-rss", "/rss", "nav.rss", Rss),
      nav("nav-transcribe", "/transcribe", "nav.transcribe", Mic),
      nav("nav-supported", "/supported", "nav.supportedSites", Globe),
      nav("nav-settings", "/settings", "nav.settings", Settings),
      nav("nav-about", "/about", "nav.about", Info),
      {
        id: "theme-light",
        group: theme,
        label: t("settings.light", "Light"),
        icon: Sun,
        run: () => setThemeAndSave("light"),
      },
      {
        id: "theme-dark",
        group: theme,
        label: t("settings.dark", "Dark"),
        icon: Moon,
        run: () => setThemeAndSave("dark"),
      },
      {
        id: "theme-system",
        group: theme,
        label: t("settings.system", "System"),
        icon: Monitor,
        run: () => setThemeAndSave("system"),
      },
    ];
  }, [t, navigate, setThemeAndSave]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return allCommands;
    return allCommands.filter((c) =>
      `${c.label} ${c.group} ${c.keywords ?? ""}`.toLowerCase().includes(q),
    );
  }, [allCommands, query]);

  useEffect(() => setActive(0), [query, open]);

  useEffect(() => {
    listRef.current
      ?.querySelector<HTMLElement>(`[data-index="${active}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const runCommand = (c: Command) => {
    setOpen(false);
    setQuery("");
    void c.run();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((i) => Math.min(filtered.length - 1, i + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((i) => Math.max(0, i - 1));
    } else if (e.key === "Enter" && filtered[active]) {
      e.preventDefault();
      runCommand(filtered[active]);
    }
  };

  let lastGroup = "";
  return (
    <Dialog
      open={open}
      onOpenChange={(o) => {
        setOpen(o);
        if (!o) setQuery("");
      }}
    >
      <DialogContent
        aria-describedby={undefined}
        className="top-[20%] w-[calc(100%-2rem)] max-w-lg translate-y-0 gap-0 overflow-hidden rounded-surface p-0 data-[state=closed]:slide-out-to-top-[2%] data-[state=open]:slide-in-from-top-[2%] [&>button:last-child]:hidden"
      >
        <DialogTitle className="sr-only">{t("palette.title")}</DialogTitle>
        <div className="flex items-center gap-2 border-b border-border px-3">
          <Search className="h-4 w-4 shrink-0 text-muted-foreground" />
          <input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={onKeyDown}
            placeholder={t("palette.placeholder")}
            role="combobox"
            aria-expanded="true"
            aria-controls="command-list"
            aria-activedescendant={
              filtered[active] ? `cmd-${filtered[active].id}` : undefined
            }
            className="h-12 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          />
          <kbd className="rounded border border-border bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground">
            Esc
          </kbd>
        </div>
        <div
          ref={listRef}
          id="command-list"
          role="listbox"
          className="max-h-[320px] overflow-y-auto p-1.5"
        >
          {filtered.length === 0 && (
            <p className="py-8 text-center text-sm text-muted-foreground">
              {t("palette.empty")}
            </p>
          )}
          {filtered.map((c, i) => {
            const header =
              c.group !== lastGroup ? (
                <p className="px-2.5 pb-1 pt-2 text-[11px] font-medium uppercase tracking-wide text-muted-foreground">
                  {c.group}
                </p>
              ) : null;
            lastGroup = c.group;
            const Icon = c.icon;
            return (
              <div key={c.id}>
                {header}
                <div
                  id={`cmd-${c.id}`}
                  role="option"
                  aria-selected={i === active}
                  data-index={i}
                  onMouseMove={() => setActive(i)}
                  onClick={() => runCommand(c)}
                  className={cn(
                    "flex cursor-default items-center gap-3 rounded-md px-2.5 py-2 text-sm",
                    i === active && "bg-accent text-accent-foreground",
                  )}
                >
                  <Icon className="h-4 w-4 text-muted-foreground" />
                  {c.label}
                </div>
              </div>
            );
          })}
        </div>
      </DialogContent>
    </Dialog>
  );
}
