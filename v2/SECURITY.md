# Security Policy

YTDL v2 is a local web app: it is meant to run on your own computer (or your
home network), not on the public internet. This page lists what protects it.

## Network

- The server listens on `127.0.0.1` by default. Set `FLASK_HOST=0.0.0.0` only
  if other devices on your network should reach it.
- The Werkzeug debugger is never enabled (it allows running code), even with
  `DEBUG_MODE=true`.
- No CORS headers: other websites open in your browser can't read files from
  the app.
- JSON endpoints accept only `Content-Type: application/json`, so a page on
  another site can't trigger them with a plain form post.

## Files (CWE-22)

- File paths never come from the browser. Downloads are served and opened by
  download ID or by file name; the name is looked up in a listing of the
  downloads folder, so a request can't point outside it.
- Only exact (case-insensitive) name matches are served. Partial "similar
  name" matching was removed: it could hand out the wrong file.

## Outgoing requests (SSRF, CWE-918)

- Links must be `http(s)` and must not carry a user name or password.
- The host name is resolved and every address is checked: loopback,
  link-local (cloud metadata, `169.254.x`), private LANs (`10.x`,
  `172.16-31.x`, `192.168.x`, `fc00::/7`), multicast and reserved addresses are
  refused. This also catches tricks like `127.1` or names that point inward.
  `ALLOW_PRIVATE_URLS=true` allows LAN addresses (e.g. a NAS).
- VPN "fake IP" ranges (`198.18.0.0/15`, `100.64.0.0/10`) stay allowed.
- The thumbnail proxy only fetches thumbnails the server returned itself
  (`/api/thumbnail/<token>`), follows redirects only to public addresses, and
  serves only images (no SVG/HTML), max 8 MB.

## Error messages (CWE-209)

Exception text and local paths stay in the server log. The browser gets a
short fixed message ("This video is private.", "Download failed.", ...).
User-supplied values are escaped before they go into a log line.

## Browser side (XSS, CWE-79)

Titles, languages, notices and error messages from sites are inserted as text,
never as HTML. Images are only loaded from the app's own thumbnail proxy or
`https:` addresses. The Content-Security-Policy allows scripts, styles and fonts
only from the app itself (`/static`): no inline code, no CDN, so an injected
`<script>` or `onclick` would not run.

## Input checks

- Quality must be one of `best, 4k, 1440p, 1080p, 720p, 480p, 360p, 240p, 144p`.
- Trim times must be numbers between 0 and 7 days.
- Audio language codes: letters, digits, `-` and `_` only.
- File names are cleaned (no path separators, reserved characters or Windows
  device names) and `%` is escaped for yt-dlp's name template.
- Rate limiting per client address. `X-Forwarded-For` is trusted only with
  `TRUST_PROXY=true` (behind your own reverse proxy).

## Environment variables

| Variable              | Default     | Purpose                                              |
| --------------------- | ----------- | ---------------------------------------------------- |
| `FLASK_HOST`          | `127.0.0.1` | Listen address                                       |
| `ALLOW_PRIVATE_URLS`  | `false`     | Allow links to LAN addresses                         |
| `TRUST_PROXY`         | `false`     | Trust `X-Forwarded-For` for rate limiting            |
| `DOWNLOADS_API_TOKEN` | (none)      | Protects `/api/completed_downloads` (`X-API-Token`)  |
| `INSECURE_SSL`        | `false`     | Skip certificate checks (only for sites you trust)   |

## Reporting a vulnerability

Open a private security advisory on GitHub:
<https://github.com/diorhc/YTDL/security/advisories/new>
