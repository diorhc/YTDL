/** What kind of link the user pasted — drives hints in the URL field. */
export type LinkKind =
  | "invalid"
  | "video"
  /** watch?v=…&list=… — one video that belongs to a playlist */
  | "video_in_playlist"
  /** /playlist?list=… or a list without a video */
  | "playlist";

export function parseHttpUrl(text: string): URL | null {
  const trimmed = text.trim();
  if (!/^https?:\/\//i.test(trimmed) || /\s/.test(trimmed)) return null;
  try {
    const u = new URL(trimmed);
    return u.hostname.includes(".") ? u : null;
  } catch {
    return null;
  }
}

export function detectLinkKind(text: string): LinkKind {
  const u = parseHttpUrl(text);
  if (!u) return "invalid";
  const host = u.hostname.replace(/^(www\.|m\.|music\.)/, "");
  const list = u.searchParams.get("list");
  if (host === "youtube.com" || host === "youtu.be") {
    const hasVideo =
      u.searchParams.has("v") ||
      host === "youtu.be" ||
      u.pathname.startsWith("/shorts/");
    // Auto-generated mixes (RD…) aren't real playlists to download.
    if (list && !list.startsWith("RD")) {
      return hasVideo ? "video_in_playlist" : "playlist";
    }
    if (u.pathname === "/playlist") return "playlist";
  }
  return "video";
}

/** Compact display form: host + shortened path, for suggestions/toasts. */
export function shortLink(text: string, max = 48): string {
  const u = parseHttpUrl(text);
  if (!u) return text.slice(0, max);
  const s = u.hostname.replace(/^www\./, "") + u.pathname + u.search;
  return s.length > max ? `${s.slice(0, max - 1)}…` : s;
}

/**
 * Title to show for a download. Before metadata arrives (or when it never
 * does) the stored title is the raw URL; show the site instead so the row
 * reads like a name, and keep the link itself as secondary text.
 */
export function displayTitle(title: string): {
  title: string;
  link: string | null;
} {
  const url = parseHttpUrl(title.trim());
  if (!url) return { title, link: null };
  const host = url.hostname.replace(/^(www|m)\./, "");
  return { title: host, link: shortLink(title) };
}

/** YouTube video id of a link (watch, youtu.be, shorts, live, embed), or null. */
export function youtubeId(text: string): string | null {
  const u = parseHttpUrl(text);
  if (!u) return null;
  const host = u.hostname.replace(/^(www\.|m\.|music\.)/, "");
  let id: string | null = null;
  if (host === "youtu.be") id = u.pathname.split("/")[1] ?? null;
  else if (host === "youtube.com" || host === "youtube-nocookie.com") {
    const [, first, second] = u.pathname.split("/");
    id = first === "watch" ? u.searchParams.get("v") : ["shorts", "live", "embed"].includes(first ?? "") ? second ?? null : null;
  }
  return id && /^[\w-]{11}$/.test(id) ? id : null;
}
