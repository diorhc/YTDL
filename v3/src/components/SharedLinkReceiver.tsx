import { useEffect } from "react";
import { useNavigate } from "react-router-dom";
import { useAtomValue, useSetAtom } from "jotai";
import { listen } from "@tauri-apps/api/event";
import { toast } from "sonner";
import { commands } from "@/lib/tauri";
import { platformAtom, sharedUrlAtom } from "@/store/atoms";
import i18n from "@/i18n";

/**
 * Opens the Download page with a link handed to the app from outside:
 * Android "Share → YTDL" (from YouTube or any app), or on desktop a
 * `ytdl://download?url=…` link from a browser script such as YouTube+.
 * Renders nothing.
 */
export function SharedLinkReceiver() {
  const platform = useAtomValue(platformAtom);
  const setSharedUrl = useSetAtom(sharedUrlAtom);
  const navigate = useNavigate();

  useEffect(() => {
    if (!platform) return;
    const take = async () => {
      const url = await commands.takeSharedUrl().catch(() => null);
      if (!url) return;
      setSharedUrl(url);
      navigate("/download");
      toast.info(i18n.t("download.sharedLinkReceived"));
    };

    if (platform !== "android") {
      // Desktop: a link that started the app waits until it is taken; later
      // ones announce themselves with an event.
      void take();
      const off = listen("shared-link", () => void take());
      return () => {
        void off.then((f) => f());
      };
    }

    const check = async () => {
      if (document.visibilityState !== "visible") return;
      await take();
    };
    void check();
    document.addEventListener("visibilitychange", check);
    // A share can also arrive while YTDL is already in the foreground (no
    // visibility change), so poll lightly while visible.
    const timer = window.setInterval(() => void check(), 2000);
    return () => {
      document.removeEventListener("visibilitychange", check);
      window.clearInterval(timer);
    };
  }, [platform, setSharedUrl, navigate]);

  return null;
}
