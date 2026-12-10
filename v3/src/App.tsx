import { useState, useEffect, lazy, Suspense } from "react";
import {
  HashRouter,
  Routes,
  Route,
  Navigate,
  useLocation,
} from "react-router-dom";
import { LazyMotion, MotionConfig, m } from "motion/react";
import { Provider as JotaiProvider, useSetAtom } from "jotai";
import { DirectionProvider } from "@radix-ui/react-direction";
import { useTranslation } from "react-i18next";
import { isRtl } from "@/lib/languages";
import { ThemeProvider } from "@/components/ThemeProvider";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { Toaster } from "@/components/ui/sonner";
import { Sidebar } from "@/components/layout/Sidebar";
import { MobileNav } from "@/components/layout/MobileNav";
import { TitleBar } from "@/components/layout/Titlebar";
import { UpdateChecker } from "@/components/UpdateChecker";
import { CommandPalette } from "@/components/CommandPalette";
import { SharedLinkReceiver } from "@/components/SharedLinkReceiver";
import { RemoteLinkReceiver } from "@/components/RemoteSend";
import { LinkDropZone } from "@/components/LinkDropZone";
import { SendToPhoneDialog } from "@/components/SendToPhone";
import { AutoSubtitles, LiveRecordingToasts } from "@/components/AutoSubtitles";
import { DownloadPage } from "@/pages/Download";
import { DashboardPage } from "@/pages/Dashboard";
import { SetupPage } from "@/pages/Setup";
import { commands } from "@/lib/tauri";
import { platformAtom } from "@/store/atoms";
import { useDownloadsSync } from "@/hooks/useDownloads";
import { useSettings } from "@/hooks/useSettings";

// Less-used pages are split into their own chunks to keep startup fast.
const RssPage = lazy(() =>
  import("@/pages/RSS").then((m) => ({ default: m.RssPage })),
);
const TranscribePage = lazy(() =>
  import("@/pages/Transcribe").then((m) => ({ default: m.TranscribePage })),
);
const SupportedSitesPage = lazy(() =>
  import("@/pages/SupportedSites").then((m) => ({
    default: m.SupportedSitesPage,
  })),
);
const SettingsPage = lazy(() =>
  import("@/pages/Settings").then((m) => ({ default: m.SettingsPage })),
);
const AboutPage = lazy(() =>
  import("@/pages/About").then((m) => ({ default: m.AboutPage })),
);

/** Syncs the detected platform value into the Jotai atom so all pages can read it. */
function PlatformSyncer({ platform }: { platform: string }) {
  const setPlatform = useSetAtom(platformAtom);
  useEffect(() => {
    if (platform) setPlatform(platform);
  }, [platform, setPlatform]);
  return null;
}

/**
 * App-wide background sync, mounted once:
 * - applies the saved theme + language on startup (previously only happened
 *   after visiting the Settings page)
 * - keeps the download list in sync with backend events on every page
 */
function AppSync() {
  useSettings();
  useDownloadsSync();
  return null;
}

/**
 * Routes with a short enter transition on navigation. No exit animation and
 * no `mode="wait"`: the new page renders immediately, so navigation never
 * feels delayed.
 */
function AnimatedRoutes() {
  const location = useLocation();
  return (
    <m.div
      key={location.pathname}
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.2, ease: [0.23, 1, 0.32, 1] }}
      className="h-full"
    >
      <Suspense fallback={null}>
        <Routes location={location}>
          <Route path="/" element={<DashboardPage />} />
          <Route path="/download" element={<DownloadPage />} />
          <Route path="/rss" element={<RssPage />} />
          <Route path="/transcribe" element={<TranscribePage />} />
          <Route path="/supported" element={<SupportedSitesPage />} />
          <Route path="/settings" element={<SettingsPage />} />
          <Route path="/about" element={<AboutPage />} />
          <Route path="*" element={<Navigate to="/" replace />} />
        </Routes>
      </Suspense>
    </m.div>
  );
}

export default function App() {
  const [setupDone, setSetupDone] = useState<boolean | null>(null);
  const [platform, setPlatform] = useState<string>("");
  const showDesktopTitleBar = platform !== "android" && platform !== "ios";

  useEffect(() => {
    // Check if required components are available.
    // Each check is independent so one failure doesn't block the other.
    const checkSetup = async () => {
      try {
        const [ytdlp, ffmpeg] = await Promise.all([
          commands.checkYtdlp().catch(() => false),
          commands.checkFfmpeg().catch(() => false),
        ]);
        setSetupDone(ytdlp && ffmpeg);
      } catch {
        setSetupDone(false);
      }
    };
    checkSetup();

    commands
      .getPlatform()
      .then(setPlatform)
      .catch(() => setPlatform(""));
  }, []);

  return (
    <LanguageDirection>
      <JotaiProvider>
        <LazyMotion
          strict
          features={() =>
            import("@/lib/motionFeatures").then((mod) => mod.default)
          }
        >
          <MotionConfig reducedMotion="user">
            <PlatformSyncer platform={platform} />
            <ErrorBoundary>
              <ThemeProvider>
                <AppSync />
                <HashRouter>
                  <div className="flex h-[100dvh] w-full overflow-hidden bg-background text-foreground sm:rounded-[18px] sm:shadow-[0_12px_40px_rgba(0,0,0,0.6)]">
                    {setupDone === null ? (
                      /* Loading state while checking setup */
                      <div className="flex-1 flex items-center justify-center">
                        <div className="animate-spin rounded-full h-8 w-8 border-b-2 border-primary" />
                      </div>
                    ) : setupDone === false ? (
                      /* Setup wizard when components missing */
                      <div className="flex-1 flex flex-col overflow-hidden">
                        {showDesktopTitleBar && <TitleBar />}
                        <SetupPage onComplete={() => setSetupDone(true)} />
                      </div>
                    ) : (
                      <>
                        {/* Sidebar navigation (Desktop) */}
                        <Sidebar />

                        {/* Mobile navigation (Bottom) */}
                        <MobileNav />

                        {/* Main content area with floating titlebar */}
                        <div className="flex-1 flex flex-col overflow-hidden relative pb-[calc(4.75rem+max(env(safe-area-inset-bottom),0.5rem))] md:pb-0">
                          {/* Floating title bar buttons - positioned over content */}
                          {showDesktopTitleBar && <TitleBar />}

                          {/* Page content */}
                          <main className="flex-1 overflow-y-auto overflow-x-hidden pt-[env(safe-area-inset-top)] pl-[env(safe-area-inset-left)] pr-[env(safe-area-inset-right)]">
                            <AnimatedRoutes />
                          </main>
                        </div>

                        {/* Update checker - shows on startup if updates available */}
                        {setupDone && <UpdateChecker />}
                        {setupDone && <CommandPalette />}
                        {setupDone && <SharedLinkReceiver />}
                        {setupDone && <RemoteLinkReceiver />}
                        {setupDone && <AutoSubtitles />}
                        {setupDone && <LiveRecordingToasts />}
                  {setupDone && showDesktopTitleBar && <LinkDropZone />}
                  {setupDone && showDesktopTitleBar && <SendToPhoneDialog />}
                      </>
                    )}
                  </div>
                </HashRouter>
                <Toaster position="top-center" richColors closeButton />
              </ThemeProvider>
            </ErrorBoundary>
          </MotionConfig>
        </LazyMotion>
      </JotaiProvider>
    </LanguageDirection>
  );
}

/** Radix primitives default to LTR; feed them the active language's direction. */
function LanguageDirection({ children }: { children: React.ReactNode }) {
  const { i18n } = useTranslation();
  return (
    <DirectionProvider dir={isRtl(i18n.language) ? "rtl" : "ltr"}>
      {children}
    </DirectionProvider>
  );
}
