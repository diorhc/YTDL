# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users
The general public: people who download a release from GitHub, run it on their
own computer and are not technical. They paste a link, pick a quality or audio,
and want the file. Some open the page from a phone on the same network.

## Product Purpose
YTDL v2 downloads video or audio from YouTube, VK, Rutube, Dzen, Yandex and the
other sites yt-dlp supports, through a page served by a local Flask app.
Success: the first download works without reading any documentation.

## Positioning
Light and installation-free: unpack and run. A browser page instead of a desktop
app, so it also runs on Termux where the desktop version (v3) does not.

## Capabilities and Constraints
- Video by quality (144p to 4K), audio only (MP3), audio track language, trimming.
- Several downloads at once; each can be cancelled.
- History is kept in the browser (localStorage).
- No build step and no CDN: everything the page loads is served by the app
  (strict Content-Security-Policy, works offline on a LAN).

## Brand Commitments
- The handwritten "by" mark next to the YTDL wordmark.
- Dark and light themes with a toggle.
- The first screen is a single link field in the centre.

## Product Principles
1. One field, one decision at a time: link, then format, then the file.
2. Every state says what is happening and what to do next.
3. Nothing leaves the user's machine except requests to the video site.
