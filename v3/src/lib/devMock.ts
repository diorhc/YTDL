/**
 * Browser preview mode (dev only).
 *
 * `npm run dev` opened in a normal browser has no Tauri backend, so every
 * `invoke` would fail and the app would be stuck on the setup screen. This
 * installs Tauri's official IPC mock with realistic sample data so the UI can
 * be developed and visually tested without building the Rust side.
 * It is only imported when `import.meta.env.DEV` is true and the page is NOT
 * running inside Tauri, so it never ships in production builds.
 */
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type { DownloadItem } from "./tauri";

const now = Date.now();
const iso = (minsAgo: number) => new Date(now - minsAgo * 60_000).toISOString();
const thumb = (id: string) => `https://i.ytimg.com/vi/${id}/mqdefault.jpg`;

// Worst-case rows (long URL-as-title, long Cyrillic title) to catch layout bugs.
const worstCase: DownloadItem[] = [
  {
    id: "w1",
    url: "https://www.youtube.com/watch?v=abcdefghijk&list=PLxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx&index=12",
    title:
      "https://www.youtube.com/watch?v=abcdefghijk&list=PLxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx&index=12",
    status: "downloading",
    progress: 12,
    speed: "812.4KiB/s",
    eta: "12:41",
    createdAt: new Date().toISOString(),
  },
  {
    id: "w2",
    url: "https://www.youtube.com/watch?v=ruLong",
    title:
      "Очень длинное название видео на русском языке, которое не помещается в одну строку и проверяет перенос, обрезку и выравнивание кнопок действий",
    thumbnail: thumb("WhWc3b3KhnY"),
    status: "merging",
    progress: 100,
    formatLabel: "2160p • MP4",
    createdAt: new Date().toISOString(),
  },
];

let downloads: DownloadItem[] = [
  {
    id: "d1",
    url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
    title: "Big Buck Bunny 60fps 4K - Official Blender Foundation Short Film",
    thumbnail: thumb("aqz-KE-bpKQ"),
    status: "downloading",
    progress: 37.4,
    speed: "4.21MiB/s",
    eta: "00:41",
    formatLabel: "1080p • MP4",
    createdAt: iso(2),
  },
  {
    id: "d2",
    url: "https://www.youtube.com/watch?v=eRsGyueVLvQ",
    title: "Sintel - Open Movie by Blender Foundation",
    thumbnail: thumb("eRsGyueVLvQ"),
    status: "queued",
    progress: 0,
    formatLabel: "Best",
    source: "playlist",
    createdAt: iso(3),
  },
  {
    id: "d3",
    url: "https://www.youtube.com/watch?v=R6MlUcmOul8",
    title: "Tears of Steel - Blender VFX Open Movie",
    thumbnail: thumb("R6MlUcmOul8"),
    status: "completed",
    progress: 100,
    filePath: "C:/Users/demo/Downloads/YTDL/Tears of Steel.mp4",
    fileSize: 734_003_200,
    formatLabel: "1080p • MP4",
    createdAt: iso(60),
  },
  {
    id: "d4",
    url: "https://www.youtube.com/watch?v=xxxxxxxxxxx",
    title: "Private video",
    status: "error",
    progress: 0,
    errorCode: "auth_required",
    error:
      "ERROR: [youtube] xxxxxxxxxxx: Private video. Sign in if you've been granted access to this video",
    createdAt: iso(120),
  },
  {
    id: "d5",
    url: "https://www.youtube.com/watch?v=WhWc3b3KhnY",
    title: "Spring - Blender Open Movie",
    thumbnail: thumb("WhWc3b3KhnY"),
    status: "paused",
    progress: 62,
    formatLabel: "Audio",
    createdAt: iso(200),
  },
];

const settings: Record<string, string> = {
  theme: "dark",
  language: "system",
  download_path: "C:/Users/demo/Downloads/YTDL",
  transcription_configured: "true",
  max_concurrent_downloads: "3",
  default_quality: "best",
  notifications: "true",
};

function setStatus(id: string, status: DownloadItem["status"]) {
  downloads = downloads.map((d) => (d.id === id ? { ...d, status } : d));
  void emit("download-status", { id, status });
}

const feeds = [
  {
    id: "f1",
    url: "https://www.youtube.com/feeds/videos.xml?channel_id=UCSMOQeBJ2RAnuFungnQOxLg",
    title: "Blender",
    channelName: "Blender",
    channelAvatar: "",
    lastChecked: iso(30),
    autoDownload: true,
    keywords: '["open movie","-shorts"]',
    items: Array.from({ length: 14 }, (_, i) => ({
      id: `fi${i}`,
      title:
        i === 2
          ? "Очень длинное название ролика в подписке, чтобы проверить перенос строк в карточке"
          : `Blender Studio update #${i + 1}`,
      url: `https://www.youtube.com/watch?v=feed${i}`,
      thumbnail: thumb(["aqz-KE-bpKQ", "eRsGyueVLvQ", "R6MlUcmOul8"][i % 3]),
      publishedAt: iso(60 * 24 * i + 5),
      status: i === 0 ? "downloaded" : "not_queued",
      videoType: i % 5 === 4 ? "short" : "video",
    })),
  },
  {
    id: "f2",
    url: "https://www.youtube.com/feeds/videos.xml?channel_id=UC_x5XG1OV2P6uZZ5FSM9Ttw",
    title: "Google for Developers",
    channelName: "Google for Developers",
    channelAvatar: "",
    lastChecked: iso(90),
    autoDownload: false,
    keywords: "[]",
    items: [],
  },
];

export function installDevMock() {
  if (new URLSearchParams(location.search).has("worst")) {
    downloads = [...worstCase, ...downloads];
  }
  // `?mock=1000` adds a large history to exercise grouping + virtualization.
  const extra = Number(new URLSearchParams(location.search).get("mock") || 0);
  for (let i = 0; i < Math.min(extra, 20000); i++) {
    downloads.push({
      id: `bulk-${i}`,
      url: `https://www.youtube.com/watch?v=bulk${i}`,
      title: `Archived video #${i + 1}`,
      status: "completed",
      progress: 100,
      fileSize: 50_000_000 + i * 1000,
      filePath: `C:/Users/demo/Downloads/YTDL/Archived video ${i + 1}.mp4`,
      formatLabel: "1080p • MP4",
      createdAt: iso(300 + i * 90),
    });
  }
  mockWindows("main");
  const transcripts = [
    {
      id: "t1",
      source: "C:/Users/me/Videos/Interview.mp4",
      title: "Interview.mp4",
      status: "completed",
      progress: 100,
      language: "en",
      text: "Welcome to the show. Today we talk about open source video tools and how subtitles make videos searchable.",
      createdAt: new Date().toISOString(),
      hasSegments: true,
    },
    {
      id: "t2",
      source: "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
      title: "Big Buck Bunny",
      status: "completed",
      progress: 100,
      language: "en",
      text: "A large rabbit wakes up in the forest and meets three rodents.",
      createdAt: new Date(Date.now() - 86400000).toISOString(),
      hasSegments: false,
    },
  ];
  mockIPC(
    (cmd, payload) => {
      const args = (payload ?? {}) as Record<string, unknown>;
      switch (cmd) {
        case "check_ytdlp":
        case "check_ffmpeg":
          return true;
        case "get_platform":
          return "windows";
        case "remote_start":
        case "remote_reset":
          return {
            url: `http://192.168.1.20:47310/s/${cmd === "remote_reset" ? "b7" : "a1"}c0ffee0ddba11f00dcafe1234567890`,
            qrSvg:
              '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21"><rect width="21" height="21" fill="#fff"/><path d="M1 1h7v7H1zM13 1h7v7h-7zM1 13h7v7H1zM10 10h2v2h-2zM14 14h3v3h-3z" fill="#000"/></svg>',
            port: 47310,
          };
        case "remote_stop":
          return null;
        case "get_video_info":
          // Preview helpers: a link containing "live" / "premiere".
          if (String(args.url).includes("premiere")) {
            return {
              id: "prem1",
              title: "Album premiere: Night Drive",
              thumbnail: "",
              duration: 0,
              uploader: "Studio",
              url: String(args.url),
              formats: [],
              liveStatus: "is_upcoming",
              releaseTimestamp: Math.floor(Date.now() / 1000) + 2 * 3600 + 300,
            };
          }
          if (String(args.url).includes("live")) {
            return {
              id: "live1",
              title: "Lofi radio, live 24/7",
              thumbnail: "",
              duration: 0,
              uploader: "Radio",
              url: String(args.url),
              formats: [
                { formatId: "301", ext: "mp4", resolution: "1920x1080", height: 1080, vcodec: "avc1", acodec: "mp4a", formatNote: "" },
              ],
              liveStatus: "is_live",
            };
          }
          return {
            id: "aqz-KE-bpKQ",
            title: "Big Buck Bunny 60fps 4K - Official Blender Foundation Short Film",
            thumbnail: "https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg",
            duration: 635,
            uploader: "Blender",
            url: String(args.url ?? ""),
            formats: [
              { formatId: "137", ext: "mp4", resolution: "1920x1080", height: 1080, vcodec: "avc1", acodec: "none", filesize: 120000000 },
              { formatId: "136", ext: "mp4", resolution: "1280x720", height: 720, vcodec: "avc1", acodec: "none", filesize: 60000000 },
              { formatId: "140", ext: "m4a", resolution: "audio only", vcodec: "none", acodec: "mp4a", filesize: 10000000, tbr: 128 },
            ],
          };
        case "translate_transcript": {
          const code = String((args as { code?: string })?.code ?? "");
          const id = `tr-${Date.now()}`;
          const started = { id, title: `Interview.mp4 [${code.toUpperCase()}]`, source: "file" };
          // Offline path through the dev proxy to the real Bergamot models.
          if (settings.translate_provider === "free" || settings.translate_provider === "openai") {
            return started;
          }
          return fetch("/bergamot-models/index.json")
            .then((r) => r.json() as Promise<Record<string, Record<string, unknown>>>)
            .then((reg) => {
              const key = `en${code}`;
              if (!reg[key]) return started;
              const models = [key].map((k) => ({
                from: k.slice(0, 2),
                to: k.slice(2),
                files: Object.fromEntries(Object.entries(reg[k]).filter(([p]) => p !== "config")),
                config: (reg[k].config as Record<string, unknown>) ?? {},
              }));
              return {
                ...started,
                offline: {
                  models,
                  lines: [
                    "Welcome to the show.",
                    "Today we talk about open source video tools",
                    "",
                    "and how subtitles make videos searchable.",
                  ],
                },
              };
            });
        }
        case "start_transcription": {
          const id = `t${Date.now()}`;
          [30, 70].forEach((p, i) =>
            setTimeout(() => void emit("transcription-progress", { id, progress: p, status: "processing" }), 600 * (i + 1)),
          );
          setTimeout(
            () =>
              void emit("transcription-progress", {
                id,
                progress: 100,
                status: "completed",
                language: "en",
                text: "Welcome to the show.",
                hasSegments: true,
              }),
            2000,
          );
          return id;
        }
        case "embed_transcript": {
          const video = String(args.video);
          if (args.burn) {
            [25, 60, 90, 100].forEach((p, i) =>
              setTimeout(() => void emit("embed-progress", { id: args.id, progress: p }), 500 * (i + 1)),
            );
            return new Promise((r) => setTimeout(() => r(video.replace(/\.\w+$/, ".ru-burned.mp4")), 2300));
          }
          return video.replace(/\.\w+$/, ".ru.mp4");
        }
        case "translation_model_file":
          return fetch(
            String(args.url).replace("https://bergamot.s3.amazonaws.com/models/", "/bergamot-models/"),
          ).then((r) => r.arrayBuffer());
        case "offline_translation_languages":
          return ["bg", "cs", "de", "en", "es", "et", "fr", "it", "pt", "ru", "uk"];
        case "offline_models_size":
          return 0;
        case "clear_offline_models":
          return null;
        case "offline_translation_progress":
          void emit("transcription-progress", {
            id: args.id,
            progress: Number(args.progress ?? 0),
            status: "processing",
          });
          return null;
        case "finish_offline_translation": {
          const lines = (args.lines as string[] | null) ?? [];
          console.info("[devMock] offline translation", args.error ?? lines);
          void emit("transcription-progress", {
            id: args.id,
            progress: 100,
            status: args.error ? "error" : "completed",
            text: lines.filter(Boolean).join(" "),
            error: args.error ?? undefined,
            language: args.code,
            hasSegments: true,
          });
          return null;
        }
        case "archive_count":
          return 128;
        case "run_diagnostics":
          return {
            checks: [
              { id: "app", status: "ok", detail: "3.2.0 · windows x86_64" },
              { id: "ytdlp", status: "ok", detail: "2026.11.23" },
              { id: "ffmpeg", status: "ok", detail: "7.1-full_build" },
              { id: "deno", status: "warn", detail: "not installed", hint: "deno" },
              { id: "cookies", status: "warn", detail: "file, 42 cookies, 45 days old", hint: "cookiesOld" },
              { id: "network", status: "ok", detail: "youtube.com 180 ms" },
              { id: "disk", status: "ok", detail: "212.4 GB free" },
            ],
            report: "YTDL 3.2.0 diagnostics\n(dev mock)",
          };
        case "save_diagnostics_report":
          return null;
        case "remote_file_link":
          return {
            url: "http://192.168.1.20:47310/s/0123456789abcdef/f/" + String(args.id),
            qrSvg:
              '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#fff"/><rect x="1" y="1" width="3" height="3"/><rect x="6" y="1" width="3" height="3"/><rect x="1" y="6" width="3" height="3"/><rect x="6" y="6" width="1" height="1"/></svg>',
            started: true,
          };
        case "archive_clear":
          return null;
        case "detect_browsers":
          return ["firefox", "chrome", "edge"];
        case "validate_cookies_file":
          return 42;
        case "get_app_version":
          return "3.2.0-dev";
        case "get_downloads":
          return downloads;
        case "get_feeds":
          return feeds;
        case "get_transcripts":
          return transcripts;
        case "export_transcript":
          return null;
        case "save_subtitles_next_to_source":
          return "C:/Users/me/Videos/Interview.srt";
        case "get_settings":
          return settings;
        case "save_setting":
          settings[String(args.key)] = String(args.value);
          return null;
        case "pause_download":
          setStatus(String(args.id), "paused");
          return null;
        case "cancel_download":
          setStatus(String(args.id), "cancelled");
          return null;
        case "resume_download":
        case "retry_download":
          setStatus(String(args.id), "queued");
          return null;
        case "delete_download":
          downloads = downloads.filter((d) => d.id !== args.id);
          return Boolean(args.deleteFile);
        case "start_download": {
          const id = `d${Date.now()}`;
          downloads = [
            {
              id,
              url: String(args.url),
              title: String(args.url),
              status: "queued",
              progress: 0,
              createdAt: new Date().toISOString(),
            },
            ...downloads,
          ];
          return id;
        }
        case "get_ytdlp_version":
        case "get_ytdlp_latest_version":
          return "2026.11.30";
        case "check_deno":
          return "deno 2.9.8 (mock)";
        case "check_ffmpeg_update":
          return false;
        default:
          console.debug("[devMock] unhandled command:", cmd, args);
          return null;
      }
    },
    { shouldMockEvents: true },
  );

  // Simulated progress for the active download.
  window.setInterval(() => {
    const d = downloads.find((x) => x.status === "downloading");
    if (!d) return;
    const progress = Math.min(100, d.progress + Math.random() * 2.5);
    d.progress = progress;
    void emit("download-progress", {
      id: d.id,
      progress,
      speed: `${(3 + Math.random() * 2).toFixed(2)}MiB/s`,
      eta: "00:3" + Math.floor(Math.random() * 9),
      status: "downloading",
    });
    if (progress >= 100) {
      d.status = "completed";
      void emit("download-complete", { id: d.id, outputPath: "C:/demo.mp4" });
    }
  }, 800);
}
