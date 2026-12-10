import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { FileText, Loader2 } from "lucide-react";
import { toast } from "sonner";
import { commands } from "@/lib/tauri";
import { cn } from "@/lib/utils";

/** Product names, shown as-is in every language. */
export const BROWSER_NAMES: Record<string, string> = {
  firefox: "Firefox",
  chrome: "Chrome",
  edge: "Edge",
  brave: "Brave",
  vivaldi: "Vivaldi",
  opera: "Opera",
  chromium: "Chromium",
  safari: "Safari",
};

export type SignInChoice =
  | { kind: "browser"; browser: string }
  | { kind: "file"; path: string; count: number };

let browsersCache: Promise<string[]> | null = null;
/** Installed browsers, detected once per session. */
export function useInstalledBrowsers(): string[] | null {
  const [list, setList] = useState<string[] | null>(null);
  useEffect(() => {
    browsersCache ??= commands.detectBrowsers().catch(() => []);
    let alive = true;
    void browsersCache.then((b) => alive && setList(b));
    return () => {
      alive = false;
    };
  }, []);
  return list;
}

/** Asks for a cookies.txt and checks it; null when cancelled or invalid. */
export async function pickCookiesFile(
  t: (k: string, o?: Record<string, unknown>) => string,
): Promise<SignInChoice | null> {
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "cookies.txt", extensions: ["txt"] }],
  });
  if (typeof picked !== "string") return null;
  try {
    const count = await commands.validateCookiesFile(picked);
    return { kind: "file", path: picked, count };
  } catch (err) {
    const code = String(err);
    toast.error(
      t(
        code.includes("empty")
          ? "signIn.fileEmpty"
          : code.includes("not_netscape")
            ? "signIn.fileNotNetscape"
            : "signIn.fileUnreadable",
      ),
    );
    return null;
  }
}

/**
 * One row of sign-in choices: every installed browser plus "cookies.txt".
 * Used inside a failed download (pick → retry) and in Settings.
 */
export function SignInPicker({
  current,
  exclude,
  busy,
  size = "sm",
  onPick,
}: {
  /** Browser currently in use, highlighted. */
  current?: string;
  /** Browser that just failed to give cookies, left out. */
  exclude?: string;
  busy?: boolean;
  size?: "sm" | "md";
  onPick: (choice: SignInChoice) => void | Promise<void>;
}) {
  const { t } = useTranslation();
  const browsers = useInstalledBrowsers();
  const [pending, setPending] = useState<string | null>(null);

  const run = async (key: string, choice: () => Promise<SignInChoice | null>) => {
    setPending(key);
    try {
      const c = await choice();
      if (c) await onPick(c);
    } finally {
      setPending(null);
    }
  };

  const chip = cn(
    "inline-flex items-center gap-1.5 rounded-full border font-medium",
    "transition-[background-color,border-color,color,transform] duration-150 ease-out active:scale-95 motion-reduce:active:scale-100 disabled:opacity-60",
    size === "sm" ? "h-6 px-2.5 text-[11px]" : "h-8 px-3.5 text-sm",
  );

  if (browsers === null) {
    return <Loader2 className="h-3.5 w-3.5 animate-spin text-muted-foreground" />;
  }

  const shown = browsers.filter((b) => b !== exclude);

  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {shown.map((b) => {
        const active = current === b;
        return (
          <button
            key={b}
            type="button"
            disabled={busy || pending !== null}
            aria-pressed={active}
            onClick={() => run(b, async () => ({ kind: "browser", browser: b }))}
            className={cn(
              chip,
              active
                ? "border-primary bg-primary text-primary-foreground"
                : "border-border/60 bg-background/60 hover:bg-background",
            )}
          >
            {pending === b && <Loader2 className="h-3 w-3 animate-spin" />}
            {BROWSER_NAMES[b] ?? b}
          </button>
        );
      })}
      <button
        type="button"
        disabled={busy || pending !== null}
        onClick={() => run("file", () => pickCookiesFile(t))}
        className={cn(chip, "border-dashed border-border bg-transparent hover:bg-background/60")}
      >
        {pending === "file" ? (
          <Loader2 className="h-3 w-3 animate-spin" />
        ) : (
          <FileText className="h-3 w-3" />
        )}
        cookies.txt
      </button>
    </div>
  );
}

/** Stores a sign-in choice: a browser clears the file and vice versa. */
export async function saveSignIn(
  choice: SignInChoice,
  save: (key: string, value: string) => Promise<unknown> = commands.saveSetting,
) {
  if (choice.kind === "browser") {
    await save("cookies_file", "");
    await save("browser_cookies", choice.browser);
  } else {
    await save("cookies_file", choice.path);
  }
}
