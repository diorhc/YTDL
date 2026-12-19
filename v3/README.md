<div align="center">

![YTDL v3](https://i.imgur.com/Y8KGMg6.png)

# YTDL v3

**A desktop and Android app for downloading video and audio, with transcription and subtitles.**

[← Back to YTDL](../README.md)

</div>

---

## Install

Download the file for your system from [**Releases**](https://github.com/diorhc/YTDL/releases/latest).

| System | File | Notes |
| --- | --- | --- |
| Windows 10/11 | `YTDL_x.y.z_x64-setup.exe` or `.msi` | The installer isn't code-signed: if SmartScreen warns, choose **More info → Run anyway**. |
| Linux | `.AppImage` (any distro), `.deb` (Debian/Ubuntu) or `.rpm` (Fedora) | Make the AppImage executable: `chmod +x YTDL*.AppImage`. |
| macOS | `.dmg` | Built when the release has one. The app isn't notarized: right-click it → **Open**, or allow it in **System Settings → Privacy & Security**. |
| Android 7+ | `arm64-v8a.apk` (almost every phone) or `universal.apk` | Allow installs from your browser or file manager. yt-dlp, Python and FFmpeg are built in. |

On first start the desktop app offers to install **yt-dlp**, **FFmpeg** and **Deno** (the JavaScript engine YouTube needs for every quality). They are downloaded from their official servers and checked against the published SHA-256 where one exists.

**Updates.** The app checks GitHub for a new version and updates itself after you confirm. yt-dlp can update itself too (Settings → **Update yt-dlp automatically**).

## What it can do

**Downloads**
- Video up to 8K or audio only. Paste a link, drop it on the window, or let the app pick it up from the clipboard.
- Download only a part (`1:30 – 2:45`), cut on exact frames.
- Playlists and channels: tick the videos you want. A download archive skips what you already have, even after you clear the history.
- A queue with several downloads at once, pause and resume. Unfinished downloads can resume when the app starts.
- Live streams: record from the start, save the chat, split long recordings into parts. Premieres start recording when they begin.
- Send a link from your phone: scan a QR code on the same Wi-Fi, paste the link, and it opens on your computer. `ytdl://download?url=…` links open the app from a browser.

**Transcription and subtitles**
- Speech to text with Whisper on your computer (offline, models from tiny to large-v3) or with the OpenAI API. Export as TXT, SRT or VTT.
- Subtitles after a download: transcribe, translate, then add them to the video or burn them into the picture.
- Translation works offline for English ↔ Bulgarian, Czech, German, Spanish, Estonian, French, Italian, Portuguese, Russian and Ukrainian (Bergamot, the engine behind Firefox translations). Other languages go through OpenAI.
- Your OpenAI key is kept in the system password store (Windows Credential Manager, macOS Keychain, GNOME Keyring / KWallet), not in a file.

**RSS subscriptions**
- Follow YouTube channels (`@handle`, `/channel/…`) or any RSS/Atom feed. New videos can download automatically, filtered by keywords (`-word` excludes).
- A channel can be watched for live streams and recorded automatically.

**Also:** a list of 1000+ supported sites, a command palette, light and dark themes, tray icon, start with the system, interface in 22 languages, a diagnostics report for bug reports.

## Settings

| Group | What you can set |
| --- | --- |
| Quality and format | Default quality, container (MP4, MKV, WebM), video codec (best, H.264/AAC that plays everywhere, HDR), audio format (original, MP3, M4A, Opus, FLAC, WAV) and bitrate |
| File | Cover, tags and chapters in the file; subtitles inside the video or as `.srt`, languages, YouTube's automatic subtitles |
| SponsorBlock | Cut out or mark as chapters: sponsor, intro, outro, self-promotion, preview, filler, interaction reminders, off-topic music, hook |
| Folders | Download folder, one folder per channel or playlist |
| Speed | Downloads at once, parallel fragments for YouTube and HLS (1–16), speed limit |
| Network and sign-in | Proxy (HTTP, HTTPS, SOCKS), **Pretend to be Chrome** for sites that block scripts, **Browser for cookies** to sign in |
| Advanced | Your own yt-dlp flags (only safe ones are passed on) or a yt-dlp config file, update yt-dlp automatically, resume downloads on launch |

## Where things are

| | Windows | macOS | Linux | Android |
| --- | --- | --- | --- | --- |
| Downloads | `Downloads\YTDL` | `~/Downloads/YTDL` | `~/Downloads/YTDL` | `Download/YTDL` |
| App data, tools, history | `%APPDATA%\com.ytdl.desktop` | `~/Library/Application Support/com.ytdl.desktop` | `~/.local/share/com.ytdl.desktop` | inside the app |

yt-dlp, FFmpeg and Deno are in the `binaries` folder inside the app data folder.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "Sign in to confirm you're not a bot", age-restricted or members-only video | Settings → **Browser for cookies**: pick the browser you're signed in with. Close it first if reading its cookies fails. |
| Only low qualities on YouTube | Install Deno when the app offers it, or update yt-dlp. |
| A site refuses downloads (403, Cloudflare) | Turn on **Pretend to be Chrome** in Settings. |
| Downloads stopped working after a site change | Update yt-dlp: sites change and yt-dlp catches up within days. |
| Something else | Settings → **Diagnostics** checks yt-dlp, FFmpeg, Deno, cookies, the network and free space. **Report bug** opens a GitHub issue; you see the report before sending it. |

## For developers

Requirements: [Rust](https://www.rust-lang.org/tools/install) 1.77.2+, [Node.js](https://nodejs.org/) 20+ (CI uses 24), and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system. Android also needs the Android SDK and NDK.

```bash
npm install
npm run tauri:dev            # run the desktop app
npm run tauri:build          # build installers
npm run android:libs         # once, before the first Android build
npm run tauri:android:build  # build the APK
```

Checks (the same as CI):

```bash
npm run lint && npm run typecheck && npm test
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

```text
v3/
├── src/            React 19 + TypeScript interface (pages, components, hooks, 22 locales)
├── src-tauri/      Rust: downloads, database, RSS, transcription, updater
│   └── src/        one module per feature (download.rs, rss.rs, live_watch.rs, …)
├── public/         static files
└── scripts/        build helpers (Android libraries, Bergamot files)
```

Releases are built by GitHub Actions when a `v3.*` tag is pushed (`.github/workflows/release.yml`).

## License

[MIT](../LICENSE). The Android app is distributed under GPL-3.0 because it includes [youtubedl-android](https://github.com/yausername/youtubedl-android): see [ANDROID_LICENSE.md](ANDROID_LICENSE.md).
