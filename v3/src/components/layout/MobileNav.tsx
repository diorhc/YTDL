import { cn } from "@/lib/utils";
import { useTranslation } from "react-i18next";
import { useNavigate, useLocation } from "react-router-dom";
import { m } from "motion/react";
import { Download, Rss, Mic, Settings, Home, Globe, Info } from "lucide-react";
import {
  NAV_ITEM,
  NAV_ITEM_ACTIVE,
  NAV_ITEM_IDLE,
  NAV_PANEL,
  NAV_PILL,
  NAV_SPRING,
} from "./navStyles";

const navItems = [
  { path: "/", icon: Home, labelKey: "nav.home" },
  { path: "/download", icon: Download, labelKey: "nav.downloadShort" },
  { path: "/rss", icon: Rss, labelKey: "nav.rss" },
  { path: "/transcribe", icon: Mic, labelKey: "nav.transcribeShort" },
  { path: "/supported", icon: Globe, labelKey: "nav.sites" },
  { path: "/settings", icon: Settings, labelKey: "nav.settingsShort" },
  { path: "/about", icon: Info, labelKey: "nav.aboutShort" },
];

/**
 * Phone navigation: the same floating panel and items as the desktop sidebar,
 * laid out horizontally with labels (there are no tooltips on touch).
 */
export function MobileNav() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const currentPath = location.pathname;

  return (
    <nav
      aria-label={t("messages.navMain")}
      className="md:hidden fixed bottom-0 start-0 end-0 z-50 px-1.5 pb-[max(env(safe-area-inset-bottom),0.5rem)]"
    >
      <div
        className={cn(
          "flex items-center p-1 backdrop-blur-xl",
          NAV_PANEL,
        )}
      >
        {navItems.map(({ path, icon: Icon, labelKey }) => {
          const isActive = currentPath === path;
          return (
            // Only the current tab carries its label; the rest are icons.
            // The active tab widens to fit the label and the others share
            // what is left, with layout animation so the swap reads as one
            // motion instead of a jump.
            <m.button
              key={path}
              layout
              transition={NAV_SPRING}
              onClick={() => navigate(path)}
              aria-current={isActive ? "page" : undefined}
              aria-label={t(labelKey)}
              className={cn(
                NAV_ITEM,
                "flex h-12 min-w-0 items-center justify-center gap-1.5",
                isActive ? "flex-none px-3.5" : "flex-1",
                isActive ? NAV_ITEM_ACTIVE : NAV_ITEM_IDLE,
              )}
            >
              {isActive && (
                <m.span
                  layoutId="mobile-active-pill"
                  transition={NAV_SPRING}
                  className={NAV_PILL}
                />
              )}
              <m.span layout="position" transition={NAV_SPRING} className="relative">
                <Icon className="h-5 w-5" />
              </m.span>
              {isActive && (
                <m.span
                  layout="position"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  transition={{ duration: 0.18, delay: 0.06, ease: "easeOut" }}
                  aria-hidden
                  className="relative whitespace-nowrap text-[13px] font-semibold leading-none"
                >
                  {t(labelKey)}
                </m.span>
              )}
            </m.button>
          );
        })}
      </div>
    </nav>
  );
}
