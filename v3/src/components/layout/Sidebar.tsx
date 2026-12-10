import { cn } from "@/lib/utils";
import { useTranslation } from "react-i18next";
import { useNavigate, useLocation } from "react-router-dom";
import { m } from "motion/react";
import {
  Download,
  Rss,
  Mic,
  Globe,
  Settings,
  Info,
  Home,
  Search,
  type LucideIcon,
} from "lucide-react";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
  TooltipProvider,
} from "@/components/ui/tooltip";
import { OPEN_COMMAND_PALETTE } from "@/components/CommandPalette";
import {
  NAV_ITEM,
  NAV_ITEM_ACTIVE,
  NAV_ITEM_IDLE,
  NAV_PANEL,
  NAV_PILL,
  NAV_SPRING,
} from "./navStyles";

const navItems = [
  { path: "/download", icon: Download, labelKey: "nav.download" },
  { path: "/rss", icon: Rss, labelKey: "nav.rss" },
  { path: "/transcribe", icon: Mic, labelKey: "nav.transcribe" },
  { path: "/supported", icon: Globe, labelKey: "nav.supportedSites" },
];

const bottomItems = [
  { path: "/settings", icon: Settings, labelKey: "nav.settings" },
  { path: "/about", icon: Info, labelKey: "nav.about" },
];

function NavButton({
  path,
  icon: Icon,
  label,
  active,
  onNavigate,
}: {
  path: string;
  icon: LucideIcon;
  label: string;
  active: boolean;
  onNavigate: (path: string) => void;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          onClick={() => onNavigate(path)}
          aria-label={label}
          aria-current={active ? "page" : undefined}
          className={cn(
            NAV_ITEM,
            "flex h-12 w-12 items-center justify-center",
            active ? NAV_ITEM_ACTIVE : NAV_ITEM_IDLE,
          )}
        >
          {active && (
            <m.span
              layoutId="sidebar-active-pill"
              transition={NAV_SPRING}
              className={NAV_PILL}
            />
          )}
          <Icon className="relative w-6 h-6" />
        </button>
      </TooltipTrigger>
      <TooltipContent side="right">{label}</TooltipContent>
    </Tooltip>
  );
}

export function Sidebar() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const currentPath = location.pathname;

  return (
    <TooltipProvider delayDuration={300} skipDelayDuration={150}>
      <aside className="titlebar-drag relative z-40 hidden md:flex flex-col items-center w-[88px] min-w-[88px] py-3 px-2">
        {/* Floating pill container */}
        <div className={cn("titlebar-no-drag flex h-full w-full flex-col items-center gap-0.5 py-3", NAV_PANEL)}>
          <NavButton
            path="/"
            icon={Home}
            label={t("nav.home")}
            active={currentPath === "/"}
            onNavigate={navigate}
          />

          <div className="w-7 h-px bg-border/60 my-1.5" />

          <nav
            className="flex flex-col items-center gap-0.5 flex-1"
            aria-label={t("messages.navMain")}
          >
            {navItems.map(({ path, icon, labelKey }) => (
              <NavButton
                key={path}
                path={path}
                icon={icon}
                label={t(labelKey)}
                active={currentPath === path}
                onNavigate={navigate}
              />
            ))}
          </nav>

          <div className="w-7 h-px bg-border/60 my-1.5" />

          <nav className="flex flex-col items-center gap-0.5" aria-label={t("messages.navApp")}>
            <Tooltip>
              <TooltipTrigger asChild>
                <button
                  onClick={() =>
                    window.dispatchEvent(new Event(OPEN_COMMAND_PALETTE))
                  }
                  aria-label={t("palette.title")}
                  aria-keyshortcuts="Control+K"
                  className={cn(NAV_ITEM, NAV_ITEM_IDLE, "flex h-12 w-12 items-center justify-center")}
                >
                  <Search className="h-6 w-6" />
                </button>
              </TooltipTrigger>
              <TooltipContent side="right">
                {t("palette.title")}{" "}
                <kbd className="ms-1 rounded border border-border px-1 text-[10px]">
                  Ctrl K
                </kbd>
              </TooltipContent>
            </Tooltip>
            {bottomItems.map(({ path, icon, labelKey }) => (
              <NavButton
                key={path}
                path={path}
                icon={icon}
                label={t(labelKey)}
                active={currentPath === path}
                onNavigate={navigate}
              />
            ))}
          </nav>
        </div>
      </aside>
    </TooltipProvider>
  );
}
