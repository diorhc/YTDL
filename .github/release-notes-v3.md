## YTDL v3.3.1

### Android

- **Downloads work again.** 3.3.0 failed with "ffmpeg not found" on every video that needs FFmpeg (merging video and audio, covers, MP3).
- **Updates inside the app.** About → Check for updates now downloads the new version, checks it and opens the Android installer, instead of sending you to this page. It works from 3.3.1 on, so install this version by hand once.
- **Smaller downloads.** Separate APKs for 64-bit (`arm64-v8a`, almost every phone) and 32-bit (`armeabi-v7a`) devices. `universal` still fits all.
- Messages no longer hide under the status bar.
- Diagnostics and "Install ffmpeg" no longer report the built-in FFmpeg as broken.
- A proxy with an `http://` address is no longer mistaken for a video link.

### All platforms

- **Covers for every site.** Instagram, TikTok and others showed a broken picture instead of the cover. The app now keeps its own copy, so covers also stay after the site's link expires.

## New in v3.3

### What's new

- **Format and quality settings.** Container (MP4, MKV or WebM), video codec (best, H.264/AAC that plays everywhere, or HDR), audio format (original, MP3, M4A, Opus, FLAC or WAV) and bitrate (128/192/256/320 kbit/s).
- **Subtitles as files.** Besides embedding them in the video, subtitles can be saved as `.srt` next to it, with or without YouTube's automatic ones.
- **SponsorBlock categories.** Choose which segments to cut out or mark as chapters: sponsor, intro, outro, self-promotion, preview, filler, interaction reminders, off-topic music, hook.
- **Chapters** in the file can be turned off.
- **Faster streams.** Parallel fragments for YouTube and HLS: 8 by default, adjustable from 1 to 16.
- **Network.** A proxy (HTTP, HTTPS or SOCKS) for every request, and a "connect like Chrome" mode for sites that block scripts (desktop).
- **Your OpenAI key** now lives in the system password store (Windows Credential Manager, macOS Keychain, GNOME Keyring/KWallet) instead of the settings file. It is moved there on first start.

### Fixes

- MP4 downloads of sources MP4 can't hold without re-encoding (OGG/Theora and the like) are kept as MKV instead of failing with an empty file.
- "HDR off" really means SDR: at low resolutions an HDR 60 fps stream used to win over SDR 30 fps and looked washed out.
- A subtitle that fails to download (rate limit, dropped connection) no longer fails the whole video.
- Trimmed clips no longer get the full video's chapters and subtitles, which ran out of sync with the clip.
- Embedded subtitles no longer leave `.vtt` files next to the video.
- A proxy that doesn't answer is reported as a network error and retried, instead of an unknown error.
- A link can never be read as a yt-dlp option.
- Files received from a phone with a reserved Windows name (`CON`, `NUL`, `COM1`…) are saved safely.

---

_Auto-generated changelog is appended below._
