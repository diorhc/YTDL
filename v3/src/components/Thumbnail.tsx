import { useEffect, useState, type ReactNode } from "react";
import { commands } from "@/lib/tauri";

/** Hosts the page may load images from itself (img-src in tauri.conf.json). */
const DIRECT_HOSTS = /(^|\.)(ytimg\.com|yt3\.ggpht\.com|yt3\.googleusercontent\.com)$/;

export function isDirectImage(url: string): boolean {
  try {
    const { protocol, hostname } = new URL(url);
    return (
      protocol === "data:" ||
      (protocol === "https:" && DIRECT_HOSTS.test(hostname))
    );
  } catch {
    return false;
  }
}

// One download per cover, shared by every list that shows it.
const loaded = new Map<string, Promise<string>>();

function load(url: string): Promise<string> {
  let image = loaded.get(url);
  if (!image) {
    image = commands
      .getThumbnail(url)
      .then((bytes) => URL.createObjectURL(new Blob([bytes])));
    // Try again the next time it is shown
    image.catch(() => loaded.delete(url));
    loaded.set(url, image);
  }
  return image;
}

/** An address the page can show: YouTube as is, others through the app. */
export function useThumbnail(url?: string): string | undefined {
  const [fetched, setFetched] = useState<{ url: string; src: string }>();
  const direct = !!url && isDirectImage(url);
  useEffect(() => {
    if (!url || direct) return;
    let cancelled = false;
    load(url)
      .then((src) => !cancelled && setFetched({ url, src }))
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [url, direct]);
  if (direct) return url;
  return fetched && fetched.url === url ? fetched.src : undefined;
}

/** A cover image, or `fallback` while there is none to show. */
export function Thumbnail({
  url,
  alt = "",
  className,
  fallback = null,
}: {
  url?: string;
  alt?: string;
  className?: string;
  fallback?: ReactNode;
}) {
  const src = useThumbnail(url);
  const [broken, setBroken] = useState<string>();
  if (!src || broken === src) return <>{fallback}</>;
  return (
    <img
      src={src}
      alt={alt}
      className={className}
      loading="lazy"
      onError={() => setBroken(src)}
    />
  );
}
