import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AnimatePresence, m } from "motion/react";
import { Captions, ChevronDown } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import { LANGUAGES, TRANSLATE_TARGETS } from "@/lib/languages";
import { lastAutoSubs, type AutoSubsPlan } from "@/lib/autoSubs";

/**
 * Quality dialog section: "after downloading, transcribe and add subtitles"
 * (optionally translated, optionally burned into the picture).
 */
export function AutoSubsPanel({
  onChange,
}: {
  onChange: (plan: (AutoSubsPlan & { on: boolean }) | null) => void;
}) {
  const { t } = useTranslation();
  const [state, setState] = useState(lastAutoSubs);
  const [open, setOpen] = useState(state.on);
  const update = (patch: Partial<typeof state>) => {
    const next = { ...state, ...patch };
    setState(next);
    onChange(next);
  };
  const langName = (code: string) =>
    code
      ? (LANGUAGES.find((l) => l.code === code)?.name ??
        TRANSLATE_TARGETS.find((l) => l.code === code)?.english ??
        code)
      : t("autoSubs.original");

  return (
    <div className="mt-2 rounded-xl border border-border/70 bg-background/40">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-full items-center gap-2 px-3 py-2 text-start text-xs"
      >
        <Captions className="h-3.5 w-3.5 text-muted-foreground" aria-hidden />
        <span className="font-medium">{t("autoSubs.title")}</span>
        <span className="ms-auto truncate text-muted-foreground">
          {state.on
            ? `${langName(state.lang)}${state.burn ? ` · ${t("autoSubs.burnShort")}` : ""}`
            : t("autoSubs.off")}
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
            <div className="space-y-2.5 px-3 pb-3 text-xs">
              <label className="flex items-center justify-between gap-3">
                <span>{t("autoSubs.enable")}</span>
                <Switch checked={state.on} onCheckedChange={(on) => update({ on })} />
              </label>
              <div
                className={cn("space-y-2.5 transition-opacity", !state.on && "pointer-events-none opacity-50")}
                aria-disabled={!state.on}
              >
                <label className="flex items-center justify-between gap-3">
                  <span>{t("autoSubs.language")}</span>
                  <select
                    value={state.lang}
                    onChange={(e) => update({ lang: e.target.value })}
                    className="h-7 max-w-[55%] rounded-full border border-border bg-background px-2.5 text-xs"
                    disabled={!state.on}
                  >
                    <option value="">{t("autoSubs.original")}</option>
                    {TRANSLATE_TARGETS.map((l) => (
                      <option key={l.code} value={l.code}>
                        {langName(l.code)}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="flex items-center justify-between gap-3">
                  <span className="min-w-0">
                    {t("autoSubs.burn")}
                    <span className="block text-[11px] text-muted-foreground">{t("autoSubs.burnHint")}</span>
                  </span>
                  <Switch
                    checked={state.burn}
                    onCheckedChange={(burn) => update({ burn })}
                    disabled={!state.on}
                  />
                </label>
              </div>
            </div>
          </m.div>
        )}
      </AnimatePresence>
    </div>
  );
}
