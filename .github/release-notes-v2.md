## YTDL v2.2

### What's new

- **New web interface.** Redesigned page with a video sheet (quality, MP3, audio track, trim), a list of downloads with progress, speed, time left and **Cancel**, and a history panel. Self-hosted font and animations (Motion): the page loads nothing from other sites.
- **Terminal control panel.** `launcher.bat` / `launcher.sh` now open `tui.py`: start and stop the web interface, see its log, check Python/yt-dlp/FFmpeg, update yt-dlp, and turn on phone access (local network) with one key.
- **Simpler first start.** The launchers set everything up on their own: Windows, Linux and macOS download a private Python and FFmpeg into the YTDL folder (each checked against its SHA-256; no `sudo`, nothing installed into the system); Termux installs what is missing via `pkg`.
- **YouTube reliability.** yt-dlp now gets a JavaScript runtime (Deno, installed by the launchers; Node.js on Termux), so YouTube lists every format and refuses less often; a refused stream (HTTP 403) is retried automatically, and a failed download says why in the browser.
- **yt-dlp and FFmpeg at full strength.** A "Format and extras" panel: MP4, MKV or WebM; H.264/AAC that plays everywhere or the best AV1/VP9; MP3, M4A, Opus, FLAC or WAV at 320/192/128 kbit/s; subtitles (including YouTube's automatic ones) inside the video or as .srt; SponsorBlock cut-out or chapter marks; chapters, cover and tags in the file. Clips are cut on exact frames. Choices are remembered.
- **Playlists and channels.** A playlist or channel link lists its videos (up to 500) to tick; they download through a queue, 3 at a time. A download archive can skip videos you already have.
- **More from yt-dlp and FFmpeg.** Exact format choice, frame-rate limit, HDR, several audio languages in one file, subtitles burned into the picture, loudness normalisation for audio, one file per chapter (ZIP), chosen SponsorBlock categories, live streams recorded from the start.
- **Sign-in and network.** Use a browser's cookies for age-restricted or members-only videos, a proxy and a speed limit (only on the computer that runs YTDL). Sites that block scripts are retried as a real Chrome (curl_cffi).
- **Lighter install.** MoviePy and its numpy dependency are gone: yt-dlp drives FFmpeg itself, with 8 parallel fragments per download (`CONCURRENT_FRAGMENTS`, 1–32). The download row shows each stage (merging, subtitles, cover).
- **Trimmed clips** are saved as `Title (1m22s-3m24s).mp4` and no longer overwrite the full video.
- **Security.** The server listens on `127.0.0.1` by default (set `FLASK_HOST=0.0.0.0` for your network). Files are served only from the downloads folder, links to local/private addresses are refused, the thumbnail proxy only loads thumbnails the app returned itself, and error details no longer reach the browser. See `SECURITY.md`.
- **Parallel downloads** no longer mix up each other's quality, trim and progress.
- **Cancel** now actually stops a download.
- **Audio-only (mp3)** downloads work again: the file was saved under a wrong name and the conversion failed.
- **FFmpeg found in PATH** is now really used by yt-dlp (merging and conversion used to fail).
- **YouTube:** removed outdated extractor tweaks that broke extraction and dropped HD formats.
- **The right file** is delivered at the end of a download (it could pick another download's file), and the folder is no longer left with `.orig` copies.
- Titles, languages and errors from sites are shown as text (no HTML injection).
- No more crash when the console can't print emoji.
- **Several audio languages** in one file now get the right language on every track, and none goes missing.
- **HDR off** really means SDR: at low resolutions an HDR 60 fps stream used to win over SDR 30 fps and looked washed out.
- **MP4** downloads of sources MP4 can't hold without re-encoding (OGG/Theora and the like) are kept as MKV instead of failing with an empty file.
- The progress bar no longer jumps back when the audio starts after the video.
- A proxy that doesn't answer now says so, instead of a general error.
- **Termux:** downloads go to the phone's Download/YTDL folder, where the gallery and file manager see them.

### Files

- `YTDL-v2-windows.zip`: Windows, run `launcher.bat`
- `YTDL-v2-unix.tar.gz`: Linux / macOS (`launcher.sh`) and Android/Termux (`launcher_termux.sh`)

### Updating

1. Download the archive and replace the old v2 files (your `downloads` folder can stay).
2. Run the launcher: it notices the changed `requirements.txt` and installs the new packages.

This release line is for **YTDL v2** only. The desktop and Android app is **v3**.

---

_Auto-generated changelog is appended below._
