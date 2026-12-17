<div align="center">

# YTDL

**Download video and audio from YouTube and 1000+ other sites, powered by [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [FFmpeg](https://ffmpeg.org/).**

[![Latest release](https://img.shields.io/github/v/release/diorhc/YTDL?style=for-the-badge)](https://github.com/diorhc/YTDL/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg?style=for-the-badge)](LICENSE)

</div>

---

## Two editions

Pick one and download it from [**Releases**](https://github.com/diorhc/YTDL/releases). Don't use `git clone` to install: releases are ready to run.

<table>
<tr>
<td width="50%" valign="top">

### v3: desktop and Android app

![YTDL v3](https://i.imgur.com/Y8KGMg6.png)

A native app (Tauri, React, Rust) with downloads, transcription, subtitles, RSS subscriptions and live-stream recording.

| System | File |
| --- | --- |
| Windows | `.exe` or `.msi` |
| Linux | `.AppImage`, `.deb` or `.rpm` |
| macOS | `.dmg` (when the release has one) |
| Android 7+ | `.apk` |

[Read about v3 →](v3/README.md)

</td>
<td width="50%" valign="top">

### v2: web interface

A small Python server you open in a browser. It needs no installation and also runs on Android through Termux, so a phone or another computer on your Wi-Fi can use it.

| System | File |
| --- | --- |
| Windows | `YTDL-v2-windows.zip` |
| Linux, macOS | `YTDL-v2-unix.tar.gz` |
| Android (Termux) | `YTDL-v2-unix.tar.gz` |

[Read about v2 →](v2/README.md)

</td>
</tr>
</table>

**Not sure?** Take **v3**. Choose **v2** if you want a web page on a home server, Termux, or nothing installed.

## What they can do

| | v2 | v3 |
| --- | :-: | :-: |
| Video up to 8K, MP4 / MKV / WebM, H.264 or AV1/VP9, HDR | ✅ | ✅ |
| Audio: MP3, M4A, Opus, FLAC, WAV | ✅ | ✅ |
| Download a part of a video (exact frames) | ✅ | ✅ |
| Subtitles inside the video or as `.srt` | ✅ | ✅ |
| SponsorBlock: cut out or mark sponsors, intros and more | ✅ | ✅ |
| Chapters, cover and tags in the file | ✅ | ✅ |
| Playlists and channels, skip what you already have | ✅ | ✅ |
| Sign in with a browser's cookies, proxy, speed limit | ✅ | ✅ |
| Several audio languages in one file, loudness levelling | ✅ | — |
| Live streams: record from the start | ✅ | ✅ |
| Live streams: chat, split into parts, auto-record a channel | — | ✅ |
| Transcription (Whisper on your computer or OpenAI) | — | ✅ |
| Make and translate subtitles, burn them into the picture | — | ✅ |
| RSS subscriptions with automatic downloads | — | ✅ |
| Send a link from your phone by scanning a QR code | — | ✅ |
| Updates itself | — | ✅ |
| Interface in 22 languages | ✅ | ✅ |

## Privacy

Everything runs on your own device. YTDL has no accounts, no ads and no telemetry. It connects only to:

- the sites you download from;
- GitHub, to check for updates;
- the download servers of yt-dlp, FFmpeg, Deno and the Whisper models, when you install or update them;
- services you turn on yourself: SponsorBlock, OpenAI.

## License

[MIT](LICENSE). The Android app of v3 includes [youtubedl-android](https://github.com/yausername/youtubedl-android) and is therefore distributed under GPL-3.0 (see [v3/ANDROID_LICENSE.md](v3/ANDROID_LICENSE.md)).

Download only what you have the right to download, and follow each site's terms.

<div align="center">

[Report a bug](https://github.com/diorhc/YTDL/issues) · Made by [diorhc](https://github.com/diorhc)

</div>
