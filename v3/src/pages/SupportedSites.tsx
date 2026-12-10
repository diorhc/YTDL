import { useState, useMemo } from "react";
import { PageHeader } from "@/components/layout/PageHeader";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Search, Globe } from "lucide-react";

const popularSites = [
  { name: "YouTube", domain: "youtube.com" },
  { name: "YouTube Music", domain: "music.youtube.com" },
  { name: "TikTok", domain: "tiktok.com" },
  { name: "Instagram", domain: "instagram.com" },
  { name: "Twitter/X", domain: "twitter.com" },
  { name: "Facebook", domain: "facebook.com" },
  { name: "Twitch", domain: "twitch.tv" },
  { name: "Vimeo", domain: "vimeo.com" },
  { name: "Dailymotion", domain: "dailymotion.com" },
  { name: "SoundCloud", domain: "soundcloud.com" },
  { name: "Bilibili", domain: "bilibili.com" },
  { name: "Reddit", domain: "reddit.com" },
  { name: "VK", domain: "vk.com" },
  { name: "Rutube", domain: "rutube.ru" },
  { name: "Odnoklassniki", domain: "ok.ru" },
  { name: "Pornhub", domain: "pornhub.com" },
  { name: "Bandcamp", domain: "bandcamp.com" },
  { name: "Yandex Music", domain: "music.yandex.ru" },
  { name: "Crunchyroll", domain: "crunchyroll.com" },
  { name: "Niconico", domain: "nicovideo.jp" },
  { name: "LinkedIn", domain: "linkedin.com" },
  { name: "Tumblr", domain: "tumblr.com" },
  { name: "Ted", domain: "ted.com" },
  { name: "ESPN", domain: "espn.com" },
  { name: "NBC", domain: "nbc.com" },
  { name: "Arte", domain: "arte.tv" },
  { name: "Rumble", domain: "rumble.com" },
];

export function SupportedSitesPage() {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");

  const filteredSites = useMemo(() => {
    if (!search.trim()) return popularSites;
    const q = search.toLowerCase();
    return popularSites.filter(
      (s) =>
        s.name.toLowerCase().includes(q) || s.domain.toLowerCase().includes(q),
    );
  }, [search]);

  return (
    <div className="flex flex-col h-full">
      <PageHeader
        title={t("supported.title")}
        description={t("supported.subtitle")}
      />
      <div className="flex min-h-0 flex-1 flex-col px-4 pb-6 sm:px-6">
        <div className="relative mb-5">
          <Search className="pointer-events-none absolute start-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            placeholder={t("supported.search")}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            aria-label={t("supported.search")}
            className="h-11 rounded-full ps-10"
          />
        </div>

        <h2 className="mb-3 text-sm font-medium text-muted-foreground">
          {t("supported.popular")}
        </h2>

        <ScrollArea className="flex-1">
          <ul className="grid grid-cols-2 gap-2.5 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5">
            {filteredSites.map((site) => (
              <li
                key={site.domain}
                className="surface-card flex items-center gap-3 p-3"
              >
                <SiteMonogram name={site.name} />
                <div className="min-w-0">
                  <p className="truncate text-sm font-medium">{site.name}</p>
                  <p className="truncate text-xs text-muted-foreground">
                    {site.domain}
                  </p>
                </div>
              </li>
            ))}
          </ul>

          {filteredSites.length === 0 && (
            <div className="flex flex-col items-center justify-center py-16 text-center">
              <Globe className="mb-4 h-12 w-12 text-muted-foreground/30" />
              <p className="text-muted-foreground">{t("common.noResults")}</p>
            </div>
          )}

          <p className="mt-6 text-center text-sm text-muted-foreground">
            <Badge variant="outline">1000+</Badge> {t("supported.footer")}
          </p>
        </ScrollArea>
      </div>
    </div>
  );
}

/** Letter tile with a stable per-site hue (no emoji, no remote favicons). */
function SiteMonogram({ name }: { name: string }) {
  let hash = 0;
  for (const ch of name) hash = (hash * 31 + ch.charCodeAt(0)) % 360;
  return (
    <span
      aria-hidden
      className="grid h-9 w-9 shrink-0 place-items-center rounded-xl text-sm font-semibold"
      style={{
        backgroundColor: `hsl(${hash} 70% 50% / 0.14)`,
        color: `hsl(${hash} 65% var(--monogram-l, 42%))`,
      }}
    >
      {name.charAt(0)}
    </span>
  );
}
