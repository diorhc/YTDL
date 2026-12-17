#!/usr/bin/env python3
"""
YTDL Web Interface

Flask web interface for multi-platform video downloads:
- live progress via Server-Sent Events (SSE)
- quality choice, audio-only downloads, audio track choice, trimming
- downloads served only from the downloads folder, by download ID or file name

Security notes (see SECURITY.md):
- the server listens on 127.0.0.1 unless FLASK_HOST says otherwise
- file paths never come from the client: files are looked up by name in the
  downloads folder, so a request can't reach anything outside it
- the thumbnail proxy only fetches thumbnails the server itself returned
  (by token), and only from public addresses
- error details stay in the server log; clients get a short, fixed message
"""

import hashlib
import hmac
import ipaddress
import json
import logging
import os
import platform
import re
import secrets
import socket
import ssl
import subprocess
import sys
import threading
import time
import uuid
from dataclasses import replace
from collections import OrderedDict, defaultdict
from datetime import datetime
from functools import wraps
from pathlib import Path
from typing import Any, Dict, Optional, Tuple, Union
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlparse
from urllib.request import HTTPRedirectHandler, HTTPSHandler, Request, build_opener

BASE_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(BASE_DIR))

try:
    import config
    if not config.validate_config():
        print("Warning: Configuration validation failed. Using defaults.")
except ImportError:  # config.py is optional
    class config:  # type: ignore[no-redef]
        DEBUG_MODE = False
        VIDEO_INFO_CACHE_TTL = 300
        MAX_CACHE_SIZE = 100
        MAX_RETRIES = 3
        MAX_URL_LENGTH = 4096
        MAX_FILE_SIZE = 10 * 1024 * 1024 * 1024
        DOWNLOAD_PATH = Path('./downloads')
        FLASK_HOST = '127.0.0.1'
        FLASK_PORT = 5005
        TRUST_PROXY = False
        ALLOW_PRIVATE_URLS = False

logging.basicConfig(
    level=logging.DEBUG if config.DEBUG_MODE else logging.WARNING,
    format='%(asctime)s - %(name)s - %(levelname)s - %(message)s',
)
logger = logging.getLogger(__name__)
if not config.DEBUG_MODE:
    logging.getLogger('werkzeug').setLevel(logging.ERROR)

from flask import Flask, Response, make_response, render_template, request, send_file  # noqa: E402

from youtube_downloader import (  # noqa: E402
    AUDIO_BITRATES, AUDIO_FORMATS, CODECS, CONTAINERS, COOKIE_BROWSERS, FPS_LIMITS, PLAYLIST_LIMIT,
    RATE_LIMITS, SPONSORBLOCK_CATEGORIES, SPONSORBLOCK_MODES, SUBTITLE_MODES,
    DownloadOptions, YouTubeDownloader, can_impersonate, detect_platform, find_ffmpeg, host_is,
    url_host,
)


def _resolve_downloads_dir() -> Path:
    path = Path(getattr(config, 'DOWNLOAD_PATH', './downloads'))
    if not path.is_absolute():
        # Relative to this file, not to the folder the server was started from
        path = BASE_DIR / path
    path.mkdir(parents=True, exist_ok=True)
    return path.resolve()


DOWNLOADS_DIR = _resolve_downloads_dir()
MAX_URL_LENGTH = getattr(config, 'MAX_URL_LENGTH', 4096)
MAX_FILE_SIZE = getattr(config, 'MAX_FILE_SIZE', 10 * 1024 * 1024 * 1024)
CACHE_TTL = getattr(config, 'VIDEO_INFO_CACHE_TTL', 300)
MAX_CACHE_SIZE = getattr(config, 'MAX_CACHE_SIZE', 100)
TRUST_PROXY = bool(getattr(config, 'TRUST_PROXY', False))
ALLOW_PRIVATE_URLS = bool(getattr(config, 'ALLOW_PRIVATE_URLS', False))

ALLOWED_QUALITIES = {'best', '4k', '1440p', '1080p', '720p', '480p', '360p', '240p', '144p'}
QUALITY_ORDER = {'4k': 2160, '1440p': 1440, '1080p': 1080, '720p': 720,
                 '480p': 480, '360p': 360, '240p': 240, '144p': 144}
LANGUAGE_RE = re.compile(r'^[A-Za-z0-9_-]{1,20}$')
DOWNLOAD_ID_RE = re.compile(r'^[0-9a-f-]{36}$')
MAX_COMPLETED = 1000
# Downloads that run at once; the rest wait in the queue
MAX_PARALLEL_DOWNLOADS = max(1, int(os.environ.get('MAX_PARALLEL_DOWNLOADS', '3')))
FORMAT_ID_RE = re.compile(r'^[A-Za-z0-9_.=-]{1,60}$')
PROXY_SCHEMES = ('http', 'https', 'socks4', 'socks4a', 'socks5', 'socks5h')
TERMINAL_STATES = ('completed', 'error', 'cancelled', 'skipped')

app = Flask(__name__, template_folder=str(BASE_DIR / 'templates'))
app.config.update(
    # Sessions aren't used; a per-process key is enough
    SECRET_KEY=os.environ.get('FLASK_SECRET_KEY') or secrets.token_bytes(32),
    MAX_CONTENT_LENGTH=1 * 1024 * 1024,
    JSON_SORT_KEYS=False,
)


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

def log_safe(value: Any, limit: int = 300) -> str:
    """Make a user-supplied value safe to put in a log line (no forged lines)."""
    text = str(value).replace('\r', '\\r').replace('\n', '\\n')
    return text[:limit]


def json_response(payload: Dict[str, Any], status: int = 200) -> Response:
    resp = make_response(json.dumps(payload, ensure_ascii=False), status)
    resp.headers['Content-Type'] = 'application/json; charset=utf-8'
    return resp


def error_response(message: str, status: int, **extra: Any) -> Response:
    return json_response({'error': message, **extra}, status)


BOT_CHECK_MESSAGE = ("YouTube wants to check you're not a bot. Use the sign-in from your browser, "
                     "or wait a while and try again.")

# Fixed, user-facing messages for known yt-dlp / network failures. Exception
# text itself is only logged, never sent to the client.
_ERROR_HINTS = (
    (('private video', 'video is private', 'this video is private'),
     'This video is private.'),
    (('cookie database', 'cookies database', 'failed to decrypt with dpapi', 'unsupported browser'),
     "Couldn't read that browser's sign-in. Close the browser and try again, or pick Firefox."),
    (("confirm you're not a bot", 'confirm you’re not a bot', 'not a bot'),
     BOT_CHECK_MESSAGE),
    (('sign in to confirm your age', 'age-restricted', 'age restricted'),
     'This video is age-restricted. Choose your browser under Settings → Sign in with.'),
    (('sign in to confirm', 'login required', 'requires authentication', 'cookies'),
     'The site requires you to be signed in. Choose your browser under Settings → Sign in with.'),
    (('not available in your country', 'geo restrict', 'geo-restrict', 'blocked in your'),
     'This video is not available in your region.'),
    (('http error 404', 'not found', 'video unavailable', 'video is unavailable', 'has been removed'),
     'Video not found or no longer available.'),
    (('http error 403', 'forbidden'),
     'The site refused the download (403). Try again; if it keeps failing, update yt-dlp.'),
    (('http error 429', 'too many requests', 'rate-limit', 'rate limit'),
     'The site is rate-limiting requests. Wait a few minutes and try again.'),
    (('certificate_verify_failed', 'certificate verify failed', 'ssl'),
     "The site's security certificate could not be checked."),
    (('unsupported url', 'no suitable extractor'),
     'This site or link is not supported.'),
    (('cancelled',),
     'Download cancelled.'),
    (('unable to obtain file audio codec', 'does not contain any stream', 'no audio'),
     'This video has no sound to save as audio.'),
    (('ffmpeg', 'ffprobe'),
     'FFmpeg failed while processing the video.'),
    (('timed out', 'timeout'),
     'The site took too long to respond.'),
    (('sockshttpsconnection', 'sockshttpconnection', 'unable to connect to proxy', 'proxyerror'),
     'Could not connect through the proxy. Check the proxy address or turn it off.'),
    (('name or service not known', 'getaddrinfo failed', 'nodename nor servname',
      'temporary failure in name resolution', 'connection refused', 'network is unreachable',
      'actively refused', 'failed to establish a new connection'),
     'Network error: could not reach the site.'),
)


def public_error(exc: Any, default: str = 'Something went wrong. Check the server log for details.') -> str:
    """Map an exception to a fixed message that is safe to show to the user."""
    text = str(exc).lower()
    for needles, message in _ERROR_HINTS:
        if any(needle in text for needle in needles):
            return message
    return default


def get_client_ip() -> str:
    """Client address for rate limiting. Proxy headers count only with TRUST_PROXY."""
    if TRUST_PROXY:
        forwarded = request.headers.get('X-Forwarded-For', '')
        if forwarded:
            return forwarded.split(',')[0].strip()
    return request.remote_addr or '127.0.0.1'


_rate_limit_data: Dict[str, list] = defaultdict(list)
_rate_limit_lock = threading.Lock()


def rate_limit(max_requests: int = 10, window_seconds: int = 60):
    """Simple per-IP sliding-window rate limit."""
    def decorator(f):
        @wraps(f)
        def wrapped(*args, **kwargs):
            client_ip = get_client_ip()
            now = time.time()
            with _rate_limit_lock:
                hits = [t for t in _rate_limit_data[client_ip] if now - t < window_seconds]
                if len(hits) >= max_requests:
                    _rate_limit_data[client_ip] = hits
                    logger.warning("Rate limit exceeded for %s", log_safe(client_ip))
                    return json_response({
                        'error': 'Too many requests. Please wait a moment.',
                        'retry_after': window_seconds,
                    }, 429)
                hits.append(now)
                _rate_limit_data[client_ip] = hits
                # Forget idle clients so the table doesn't grow forever
                if len(_rate_limit_data) > 1000:
                    for ip in [ip for ip, ts in _rate_limit_data.items()
                               if not ts or now - ts[-1] > window_seconds]:
                        del _rate_limit_data[ip]
            return f(*args, **kwargs)
        return wrapped
    return decorator


# ---------------------------------------------------------------------------
# URL validation (SSRF protection)
# ---------------------------------------------------------------------------

_BLOCKED_SUFFIXES = ('.local', '.internal', '.corp', '.lan', '.localdomain', '.home.arpa')
_BLOCKED_HOSTS = {'localhost', 'metadata.google.internal', 'kubernetes.default', 'consul.service'}


def _ip_is_blocked(ip: Union[ipaddress.IPv4Address, ipaddress.IPv6Address]) -> bool:
    """Addresses a download link must never point at.

    Loopback, link-local (cloud metadata), private LANs and multicast are
    blocked. 198.18.0.0/15 and 100.64.0.0/10 stay allowed: VPN clients with
    "fake IP" DNS hand those out for ordinary public sites.
    """
    if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped:
        ip = ip.ipv4_mapped
    if ip.is_loopback or ip.is_link_local or ip.is_multicast or ip.is_unspecified or ip.is_reserved:
        return True
    if ALLOW_PRIVATE_URLS:
        return False
    private_nets = (
        ipaddress.ip_network('10.0.0.0/8'),
        ipaddress.ip_network('172.16.0.0/12'),
        ipaddress.ip_network('192.168.0.0/16'),
        ipaddress.ip_network('fc00::/7'),
    )
    return any(ip in net for net in private_nets if ip.version == net.version)


def validate_url(url: Any) -> bool:
    """Accept only http(s) links to public hosts (checked after DNS resolution)."""
    if not url or not isinstance(url, str):
        return False
    url = url.strip()
    if len(url) > MAX_URL_LENGTH:
        return False
    try:
        parsed = urlparse(url)
        if parsed.scheme not in ('http', 'https') or not parsed.hostname:
            return False
        if parsed.username or parsed.password:
            return False
        hostname = parsed.hostname.lower().rstrip('.')
        if hostname in _BLOCKED_HOSTS or hostname.endswith(_BLOCKED_SUFFIXES):
            return False
        try:
            port = parsed.port
        except ValueError:
            return False
        # Resolve the name: catches 127.1, 2130706433, and names that point inward
        try:
            infos = socket.getaddrinfo(hostname, port or 443, proto=socket.IPPROTO_TCP)
        except (socket.gaierror, UnicodeError):
            return False
        for info in infos:
            addr = info[4][0].split('%', 1)[0]
            if _ip_is_blocked(ipaddress.ip_address(addr)):
                logger.warning("Blocked URL pointing at a non-public address: %s", log_safe(hostname))
                return False
        return True
    except (ValueError, TypeError):
        return False


def sanitize_output_name(name: Any) -> str:
    """Turn a user-supplied title into a safe file name ('' if nothing is left)."""
    if not name or not isinstance(name, str):
        return ''
    name = ''.join(ch for ch in name if ord(ch) >= 32 and ord(ch) != 127)
    name = name.strip().strip('.').strip()
    name = name.replace('/', '_').replace('\\', '_').replace('..', '_')
    name = re.sub(r'[<>:"|?*]', '_', name)
    name = name.strip().strip('.').strip()
    name = name[:200]
    reserved = {"CON", "PRN", "AUX", "NUL"} | {f"COM{i}" for i in range(1, 10)} | {f"LPT{i}" for i in range(1, 10)}
    base, ext = os.path.splitext(name)
    if base.upper() in reserved:
        name = f"{base}_{ext}"
    return name


def parse_trim(value: Any) -> Optional[float]:
    """Trim point in seconds, or None. Rejects anything that isn't a sane number."""
    if value is None or value == '':
        return None
    try:
        seconds = float(value)
    except (TypeError, ValueError):
        raise ValueError('Invalid trim time')
    if not (0 <= seconds < 7 * 24 * 3600):  # also rejects NaN / inf
        raise ValueError('Invalid trim time')
    return seconds


# ---------------------------------------------------------------------------
# Files in the downloads folder
# ---------------------------------------------------------------------------

def find_download_file(name: Any) -> Optional[str]:
    """Return the path of the file called `name` directly inside DOWNLOADS_DIR.

    The folder is listed and names are compared, so the returned path always
    comes from the folder itself, never from the request.
    """
    if not name or not isinstance(name, str):
        return None
    name = os.path.basename(name.replace('\\', '/'))
    if not name or name.startswith('.'):
        return None
    folded = name.casefold()
    fallback = None
    try:
        with os.scandir(DOWNLOADS_DIR) as entries:
            for entry in entries:
                if not entry.is_file(follow_symlinks=False):
                    continue
                if entry.name == name:
                    return entry.path
                if fallback is None and entry.name.casefold() == folded:
                    fallback = entry.path
    except OSError as e:
        logger.warning("Could not list downloads folder: %s", e)
    return fallback


def send_download(path: str) -> Response:
    """Send a file from the downloads folder as an attachment."""
    size = os.path.getsize(path)
    if size > MAX_FILE_SIZE:
        return error_response('File too large to download', 413)
    if request.method == 'HEAD':
        resp = make_response('', 200)
        resp.headers['Content-Length'] = str(size)
        return resp
    filename = os.path.basename(path)
    ascii_name = filename.encode('ascii', 'ignore').decode('ascii').replace('"', '') or 'download'
    resp = send_file(path, as_attachment=True, download_name=ascii_name, conditional=True)
    resp.headers['Content-Disposition'] = (
        f"attachment; filename=\"{ascii_name}\"; filename*=UTF-8''{quote(filename)}"
    )
    return resp


# ---------------------------------------------------------------------------
# Download state
# ---------------------------------------------------------------------------

_state_lock = threading.RLock()
active_downloads: Dict[str, Dict[str, Any]] = {}
completed_downloads: "OrderedDict[str, Dict[str, Any]]" = OrderedDict()
_cancel_events: Dict[str, threading.Event] = {}


def get_download_state(download_id: str) -> Optional[Dict[str, Any]]:
    with _state_lock:
        state = active_downloads.get(download_id) or completed_downloads.get(download_id)
        return dict(state) if state else None


def _clip_label(seconds: float) -> str:
    """82 -> "1m22s", 3723 -> "1h02m03s": a time that is safe in a file name."""
    total = int(round(seconds))
    hours, rest = divmod(total, 3600)
    minutes, secs = divmod(rest, 60)
    if hours:
        return f"{hours}h{minutes:02d}m{secs:02d}s"
    return f"{minutes}m{secs:02d}s" if minutes else f"{secs}s"


def _remove_leftover_thumbnails(stem: str) -> None:
    """A failed download leaves the cover image it fetched first."""
    for ext in ('.webp', '.jpg', '.jpeg', '.png'):
        try:
            (DOWNLOADS_DIR / f"{stem}{ext}").unlink()
        except OSError:
            pass


_reserved_names: Dict[str, str] = {}  # download_id -> output name in use


def _reserve_output_name(download_id: str, name: str) -> str:
    """A name no running download uses: two downloads never write one file."""
    with _state_lock:
        taken = {n.casefold() for n in _reserved_names.values()}
        candidate, n = name, 2
        while candidate.casefold() in taken:
            candidate = f"{name} ({n})"
            n += 1
        _reserved_names[download_id] = candidate
        return candidate


def finish_download(download_id: str, **updates: Any) -> None:
    """Move a download to completed_downloads with its final status."""
    with _state_lock:
        _reserved_names.pop(download_id, None)
        state = active_downloads.pop(download_id, None) or completed_downloads.get(download_id)
        if state is None:
            return
        state.update(updates)
        state['finished_at'] = datetime.now().isoformat()
        completed_downloads[download_id] = state
        completed_downloads.move_to_end(download_id)
        while len(completed_downloads) > MAX_COMPLETED:
            completed_downloads.popitem(last=False)
        _cancel_events.pop(download_id, None)


def public_state(download_id: str, state: Dict[str, Any]) -> Dict[str, Any]:
    """The fields of a download the browser needs (no local paths)."""
    keys = ('status', 'progress', 'filename', 'error', 'started_at', 'downloaded_bytes',
            'total_bytes', 'audio_only', 'download_notice', 'download_notices', 'requested_quality',
            'speed', 'eta', 'stage')
    data = {k: state.get(k) for k in keys if k in state}
    data['download_id'] = download_id
    return data


class WebDownloader(YouTubeDownloader):
    """One downloader per download: settings of parallel downloads can't mix."""

    def __init__(self, download_id: str, insecure_ssl: bool = False):
        super().__init__(str(DOWNLOADS_DIR), insecure_ssl=insecure_ssl)
        self.download_id = download_id
        self.cancel_event = threading.Event()
        self.on_progress = self._web_progress
        self.on_stage = self._web_stage

    def _web_progress(self, d: Dict[str, Any]) -> None:
        with _state_lock:
            info = active_downloads.get(self.download_id)
            if info is None or info.get('status') == 'cancelling':
                return
            info['status'] = 'downloading'
            info['downloaded_bytes'] = d.get('downloaded_bytes') or 0
            info['speed'] = d.get('speed')
            info['eta'] = d.get('eta')
            info['stage'] = d.get('stage') or ''
            total = d.get('total_bytes') or 0
            if total:
                info['total_bytes'] = total
                # The audio stream starts after the video and adds its size to
                # the total; the bar must not jump back when that happens
                share = min(99.0, info['downloaded_bytes'] / total * 100)
                info['progress'] = max(float(info.get('progress') or 0), share)

    def _web_stage(self, stage: str) -> None:
        with _state_lock:
            info = active_downloads.get(self.download_id)
            if info is None or info.get('status') == 'cancelling':
                return
            info['status'] = 'processing'
            info['stage'] = stage
            info['progress'] = 99


_PARTIAL_SUFFIXES = ('.part', '.ytdl', '.temp', '.tmp', '.orig', '.meta')


def _locate_result(state: Dict[str, Any]) -> Optional[str]:
    """The downloaded file of a finished download, looked up in DOWNLOADS_DIR."""
    for key in ('file_path', 'filename'):
        value = state.get(key)
        if value:
            found = find_download_file(Path(str(value)).name)
            if found:
                return found
    return None


AUDIO_EXTENSIONS = frozenset({'.mp3', '.m4a', '.aac', '.opus', '.ogg', '.oga', '.flac', '.wav'})
VIDEO_EXTENSIONS = frozenset({'.mp4', '.mkv', '.webm', '.mov', '.avi', '.flv', '.m4v', '.ts'})


def _find_by_stem(stem: str, audio_only: Optional[bool] = None) -> Optional[str]:
    """Newest finished file in DOWNLOADS_DIR named "<stem>.<ext>" (or "<stem>_trimmed.<ext>").

    audio_only limits the match to audio or video files, so the MP3 and the video
    of the same title are never mistaken for each other.
    """
    wanted = {stem.casefold(), f"{stem}_trimmed".casefold()}
    allowed = None if audio_only is None else (AUDIO_EXTENSIONS if audio_only else VIDEO_EXTENSIONS)
    best, best_time = None, -1.0
    try:
        with os.scandir(DOWNLOADS_DIR) as entries:
            for entry in entries:
                if not entry.is_file(follow_symlinks=False):
                    continue
                name = entry.name
                if name.endswith(_PARTIAL_SUFFIXES) or YouTubeDownloader._is_format_stream(name):
                    continue
                base, ext = os.path.splitext(name)
                if allowed is not None and ext.lower() not in allowed:
                    continue
                if base.casefold() in wanted:
                    mtime = entry.stat().st_mtime
                    if mtime > best_time:
                        best, best_time = entry.path, mtime
    except OSError:
        return None
    return best


def _newest_download_since(started: float) -> Optional[str]:
    """Fallback when yt-dlp didn't report the final name (e.g. after merging)."""
    newest, newest_time = None, started - 2
    try:
        with os.scandir(DOWNLOADS_DIR) as entries:
            for entry in entries:
                if not entry.is_file(follow_symlinks=False) or entry.name.startswith('.'):
                    continue
                if entry.name.endswith(_PARTIAL_SUFFIXES) or YouTubeDownloader._is_format_stream(entry.name):
                    continue
                mtime = entry.stat().st_mtime
                if mtime >= newest_time:
                    newest, newest_time = entry.path, mtime
    except OSError:
        return None
    return newest


# ---------------------------------------------------------------------------
# Thumbnails
# ---------------------------------------------------------------------------

_thumbnails: "OrderedDict[str, Tuple[str, bool]]" = OrderedDict()
_thumbnails_lock = threading.Lock()


def register_thumbnail(url: str, insecure_ssl: bool) -> str:
    """Remember a thumbnail URL returned by the extractor; return its proxy path."""
    token = hashlib.sha256(url.encode('utf-8')).hexdigest()[:32]
    with _thumbnails_lock:
        _thumbnails[token] = (url, insecure_ssl)
        _thumbnails.move_to_end(token)
        while len(_thumbnails) > 500:
            _thumbnails.popitem(last=False)
    return f'/api/thumbnail/{token}'


class _SafeRedirectHandler(HTTPRedirectHandler):
    """Follow a redirect only to another public http(s) address."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not validate_url(newurl):
            raise HTTPError(req.full_url, code, 'Redirect to a non-public address blocked', headers, fp)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def _thumbnail_referer(url: str) -> str:
    if host_is(url, 'userapi.com', 'vkuserapi.com', 'vk.com', 'vk.ru', 'mycdn.me'):
        return 'https://vk.com/'
    if host_is(url, 'rutube.ru', 'rtbcdn.ru'):
        return 'https://rutube.ru/'
    if host_is(url, 'dzen.ru', 'yandex.net'):
        return 'https://dzen.ru/'
    return ''


# ---------------------------------------------------------------------------
# Video info cache
# ---------------------------------------------------------------------------

_video_info_cache: "OrderedDict[str, Tuple[Dict[str, Any], float]]" = OrderedDict()
_cache_lock = threading.Lock()


def _get_cached_video_info(url: str) -> Optional[Dict[str, Any]]:
    with _cache_lock:
        entry = _video_info_cache.get(url)
        if not entry:
            return None
        info, stamp = entry
        if time.time() - stamp >= CACHE_TTL:
            del _video_info_cache[url]
            return None
        return info


def _cache_video_info(url: str, info: Dict[str, Any]) -> None:
    with _cache_lock:
        _video_info_cache[url] = (info, time.time())
        _video_info_cache.move_to_end(url)
        while len(_video_info_cache) > MAX_CACHE_SIZE:
            _video_info_cache.popitem(last=False)


def _pick_best_thumbnail(info: Dict[str, Any]) -> str:
    direct = info.get('thumbnail')
    if isinstance(direct, str) and direct:
        return direct
    best_url, best_area = '', -1
    for thumb in info.get('thumbnails') or []:
        if isinstance(thumb, str):
            candidate, area = thumb, 0
        elif isinstance(thumb, dict):
            candidate = thumb.get('url') or thumb.get('src') or ''
            area = (thumb.get('width') or 0) * (thumb.get('height') or 0)
        else:
            continue
        if candidate and area > best_area:
            best_url, best_area = candidate, area
    return best_url


def _extract_height(fmt: Dict[str, Any]) -> Optional[int]:
    height = fmt.get('height')
    if isinstance(height, int) and height > 0:
        return height
    res = fmt.get('resolution') or fmt.get('res')
    if isinstance(res, str) and 'x' in res:
        try:
            return int(res.lower().split('x')[1])
        except (ValueError, IndexError):
            pass
    note = fmt.get('format_note') or fmt.get('quality')
    if isinstance(note, str):
        m = re.search(r'(\d{3,4})p', note)
        if m:
            return int(m.group(1))
    return None


def _quality_label(height: int) -> str:
    for minimum, label in ((2000, '4k'), (1350, '1440p'), (1000, '1080p'), (650, '720p'),
                           (420, '480p'), (300, '360p'), (200, '240p'), (100, '144p')):
        if height >= minimum:
            return label
    return ''


def _format_choices(formats: list) -> list:
    """Video formats for "Exact format": [{id, label, audio}], best first."""
    choices = []
    for fmt in formats:
        if not isinstance(fmt, dict) or fmt.get('vcodec') in (None, 'none'):
            continue
        fid = fmt.get('format_id')
        if not isinstance(fid, str) or not FORMAT_ID_RE.match(fid):
            continue
        height = _extract_height(fmt) or 0
        fps = fmt.get('fps') or 0
        size = fmt.get('filesize') or fmt.get('filesize_approx') or 0
        bits = [f"{height}p" if height else str(fmt.get('format_note') or fid)]
        if fps and fps > 30:
            bits[0] += f"{int(fps)}"
        bits.append(str(fmt.get('ext') or ''))
        bits.append(str(fmt.get('vcodec') or '').split('.')[0])
        if fmt.get('dynamic_range') and fmt.get('dynamic_range') != 'SDR':
            bits.append(str(fmt['dynamic_range']))
        if size:
            bits.append(f"{size / 1048576:.0f} MB")
        has_audio = fmt.get('acodec') not in (None, 'none')
        if has_audio:
            bits.append('with sound')
        choices.append({'id': fid, 'label': ' · '.join(b for b in bits if b)[:80],
                        'audio': has_audio, '_key': (height, fps, size)})
    choices.sort(key=lambda c: c.pop('_key'), reverse=True)
    return choices[:60]


def summarize_playlist(info: Dict[str, Any], insecure_ssl: bool) -> Dict[str, Any]:
    """A playlist or channel: its videos as flat entries."""
    entries = []
    for entry in info.get('entries') or []:
        if not isinstance(entry, dict):
            continue
        url = entry.get('webpage_url') or entry.get('url') or ''
        if isinstance(url, str) and not url.startswith(('http://', 'https://')) and entry.get('id') \
                and detect_platform(str(info.get('webpage_url') or '')) == 'youtube':
            url = f"https://www.youtube.com/watch?v={entry['id']}"
        if not isinstance(url, str) or not url.startswith(('http://', 'https://')):
            continue
        thumb = _pick_best_thumbnail(entry)
        entries.append({
            'url': url[:MAX_URL_LENGTH],
            'title': str(entry.get('title') or url)[:300],
            'duration_seconds': entry.get('duration') if isinstance(entry.get('duration'), (int, float)) else None,
            'thumbnail': register_thumbnail(thumb, insecure_ssl) if thumb and len(entries) < 200 else '',
        })
    thumb_url = _pick_best_thumbnail(info) or (entries[0]['thumbnail'] if entries else '')
    return {
        'playlist': True,
        'title': str(info.get('title') or 'Playlist')[:300],
        'uploader': str(info.get('uploader') or info.get('channel') or '')[:200],
        'thumbnail': register_thumbnail(thumb_url, insecure_ssl) if thumb_url.startswith('http') else thumb_url,
        'entries': entries,
        'truncated': len(entries) >= PLAYLIST_LIMIT,
        'sponsorblock': detect_platform(str(info.get('webpage_url') or '')) == 'youtube',
        'ffmpeg': bool(find_ffmpeg()),
    }


def summarize_video_info(info: Dict[str, Any], insecure_ssl: bool) -> Dict[str, Any]:
    qualities = set()
    audio_languages: Dict[str, str] = {}
    has_hdr = False
    high_fps = False
    for fmt in info.get('formats') or []:
        if not isinstance(fmt, dict):
            continue
        height = _extract_height(fmt)
        if height and fmt.get('vcodec') != 'none':
            label = _quality_label(height)
            if label:
                qualities.add(label)
            has_hdr = has_hdr or (fmt.get('dynamic_range') not in (None, 'SDR'))
            high_fps = high_fps or (fmt.get('fps') or 0) > 30
        if fmt.get('acodec') and fmt.get('acodec') != 'none':
            code = fmt.get('language') or fmt.get('lang')
            if isinstance(code, str) and LANGUAGE_RE.match(code):
                audio_languages[code] = str(fmt.get('language_name') or code)[:60]

    thumb_url = _pick_best_thumbnail(info)
    webpage = str(info.get('webpage_url') or info.get('original_url') or '')
    return {
        'title': str(info.get('title') or 'Unknown')[:300],
        'duration': info.get('duration_string') or 'Unknown',
        'duration_seconds': info.get('duration') if isinstance(info.get('duration'), (int, float)) else None,
        'uploader': str(info.get('uploader') or 'Unknown')[:200],
        'view_count': info.get('view_count') or 0,
        # Proxied through this server (tracking protection blocks some CDNs)
        'thumbnail': register_thumbnail(thumb_url, insecure_ssl) if thumb_url else '',
        # The original address, used for history (survives a server restart)
        'thumbnail_source': thumb_url if thumb_url.startswith('https://') else '',
        'available_qualities': sorted(qualities, key=lambda q: QUALITY_ORDER.get(q, 0), reverse=True),
        'available_audio_languages': [{'code': c, 'name': n} for c, n in sorted(audio_languages.items())],
        'subtitles': _subtitle_tracks(info.get('subtitles')),
        'auto_subtitles': _auto_subtitle_tracks(info.get('automatic_captions')),
        'chapters': len(info.get('chapters') or []),
        'sponsorblock': detect_platform(webpage) == 'youtube',
        'ffmpeg': bool(find_ffmpeg()),
        'formats': _format_choices(info.get('formats') or []),
        'has_hdr': has_hdr,
        'high_fps': high_fps,
        'is_live': bool(info.get('is_live')),
    }


def _track_name(code: str, formats: Any) -> str:
    if isinstance(formats, list):
        for fmt in formats:
            if isinstance(fmt, dict) and fmt.get('name'):
                return str(fmt['name'])[:60]
    return code


def _subtitle_tracks(subtitles: Any) -> list:
    """Subtitles written by people: [{code, name}]."""
    if not isinstance(subtitles, dict):
        return []
    tracks = [{'code': code, 'name': _track_name(code, formats)}
              for code, formats in subtitles.items()
              if isinstance(code, str) and LANGUAGE_RE.match(code) and code != 'live_chat']
    return sorted(tracks, key=lambda t: t['name'].casefold())[:40]


# Automatic translations offered besides the original language
AUTO_SUBTITLE_TRANSLATIONS = ('en', 'ru')


def _auto_subtitle_tracks(captions: Any) -> list:
    """Automatic captions: the original language, then a few translations."""
    if not isinstance(captions, dict):
        return []
    tracks = []
    for code, formats in captions.items():
        if isinstance(code, str) and code.endswith('-orig') and LANGUAGE_RE.match(code):
            name = _track_name(code, formats).replace(' (Original)', '')
            tracks.append({'code': code, 'name': name})
    for code in AUTO_SUBTITLE_TRANSLATIONS:
        if code in captions and not any(t['code'] == f'{code}-orig' for t in tracks):
            tracks.append({'code': code, 'name': _track_name(code, captions[code])})
    return tracks


# ---------------------------------------------------------------------------
# Routes
# ---------------------------------------------------------------------------

@app.route('/')
def index():
    return render_template('index.html')


@app.route('/api/thumbnail/<token>', methods=['GET'])
def proxy_thumbnail(token: str):
    """Serve a thumbnail the server returned earlier, fetched from its source."""
    with _thumbnails_lock:
        entry = _thumbnails.get(token)
    if not entry:
        return error_response('Unknown thumbnail', 404)
    url, insecure_ssl = entry
    if not validate_url(url):
        return error_response('Thumbnail address is not allowed', 400)

    headers = {
        'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)',
        'Accept': 'image/avif,image/webp,image/apng,image/*;q=0.8',
    }
    referer = _thumbnail_referer(url)
    if referer:
        headers['Referer'] = referer
    context = ssl._create_unverified_context() if insecure_ssl else ssl.create_default_context()
    opener = build_opener(_SafeRedirectHandler(), HTTPSHandler(context=context))
    max_bytes = 8 * 1024 * 1024
    try:
        with opener.open(Request(url, headers=headers), timeout=15) as remote:
            content_type = (remote.headers.get('Content-Type') or '').split(';')[0].strip().lower()
            data = remote.read(max_bytes + 1)
    except (HTTPError, URLError, OSError, ValueError) as e:
        logger.warning("Thumbnail fetch failed for %s: %s", log_safe(url), log_safe(e))
        return error_response('Could not load thumbnail', 502)

    if len(data) > max_bytes:
        return error_response('Image too large', 413)
    # Never serve anything but images from this origin (an HTML "thumbnail" would be XSS)
    if not content_type.startswith('image/') or content_type == 'image/svg+xml':
        return error_response('Not an image', 415)

    resp = make_response(data)
    resp.headers['Content-Type'] = content_type
    resp.headers['Cache-Control'] = 'private, max-age=3600'
    return resp


@app.route('/api/video_info', methods=['POST'])
@rate_limit(max_requests=15, window_seconds=60)
def get_video_info():
    data = request.get_json(silent=True) or {}
    url = data.get('url')
    url = url.strip() if isinstance(url, str) else ''
    if not url:
        return error_response('URL is required', 400)
    if not validate_url(url):
        return error_response('Invalid or unsupported URL', 400)
    insecure_ssl = bool(data.get('insecure_ssl'))
    local = is_local_request()
    # Only the computer running YTDL may use its browser's sign-in
    cookies_browser = data.get('cookies_browser') if local else None
    if cookies_browser not in COOKIE_BROWSERS:
        cookies_browser = None

    cache_key = f"{int(insecure_ssl)}|{cookies_browser or ''}|{url}"
    cached = _get_cached_video_info(cache_key)
    if cached:
        resp = json_response({**cached, 'local': local, 'impersonate': can_impersonate()})
        resp.headers['X-Cache'] = 'HIT'
        return resp

    result: Dict[str, Any] = {}

    def worker():
        try:
            fetcher = YouTubeDownloader(str(DOWNLOADS_DIR), insecure_ssl=insecure_ssl)
            result['info'] = fetcher.get_video_info(url, playlists=True, cookies_browser=cookies_browser)
        except Exception as e:  # reported below
            result['error'] = e

    thread = threading.Thread(target=worker, daemon=True)
    thread.start()
    thread.join(timeout=getattr(config, 'REQUEST_TIMEOUT', 45))
    if thread.is_alive():
        return error_response('The site took too long to respond. Please try again.', 504)
    if 'error' in result:
        logger.warning("video_info failed for %s: %s", log_safe(url), log_safe(result['error']))
        message = public_error(result['error'], 'Could not get video information.')
        if message == BOT_CHECK_MESSAGE:
            # The page offers the browser sign-in right away (on this computer only)
            return error_response(message, 502, signin=True, local=local, cookies_browser=cookies_browser)
        return error_response(message, 502)
    info = result.get('info')
    if not info:
        return error_response('Could not get video information. Check the link and try again.', 422)

    try:
        if info.get('_type') in ('playlist', 'multi_video'):
            video_info = summarize_playlist(info, insecure_ssl)
            if not video_info['entries']:
                return error_response('This playlist has no videos YTDL can download.', 422)
        else:
            video_info = summarize_video_info(info, insecure_ssl)
    except Exception:
        logger.exception("Could not summarize video info for %s", log_safe(url))
        return error_response('Could not read video information.', 500)
    _cache_video_info(cache_key, video_info)
    return json_response({**video_info, 'local': local, 'impersonate': can_impersonate()})


class BadRequest(ValueError):
    """A download request the server refuses (the message goes to the browser)."""


def is_local_request() -> bool:
    """The page is open on the computer that runs YTDL (not on a phone in the LAN)."""
    return (request.remote_addr or '') in ('127.0.0.1', '::1')


def valid_proxy(value: Any) -> Optional[str]:
    if not isinstance(value, str) or not value.strip():
        return None
    value = value.strip()
    parsed = urlparse(value)
    if (len(value) > 200 or any(c.isspace() for c in value) or
            parsed.scheme not in PROXY_SCHEMES or not parsed.hostname):
        raise BadRequest('Proxy must look like socks5://127.0.0.1:1080 or http://host:port')
    return value


def parse_download_options(data: Dict[str, Any], local: bool) -> Tuple[DownloadOptions, list]:
    """DownloadOptions from a request body, checked value by value."""
    quality = str(data.get('quality') or 'best').strip().lower()
    if quality not in ALLOWED_QUALITIES:
        raise BadRequest('Unknown quality')

    def choice(key: str, allowed: tuple, default: Any) -> Any:
        value = data.get(key)
        if value is None or value == '':
            return default
        value = str(value).strip()
        if value.lower() in {str(a).lower() for a in allowed}:
            return next(a for a in allowed if str(a).lower() == value.lower())
        raise BadRequest(f'Unknown value for {key}')

    def flag(key: str, default: bool = False) -> bool:
        value = data.get(key)
        return default if value is None else bool(value)

    def languages(key: str, limit: int) -> list:
        value = data.get(key) or []
        if (not isinstance(value, list) or len(value) > limit or
                not all(isinstance(c, str) and LANGUAGE_RE.match(c) for c in value)):
            raise BadRequest(f'Invalid {key.replace("_", " ")}')
        return list(dict.fromkeys(value))

    audio_language = data.get('audio_language')
    if audio_language is not None and not (isinstance(audio_language, str) and LANGUAGE_RE.match(audio_language)):
        raise BadRequest('Invalid audio language')
    try:
        trim_start = parse_trim(data.get('trim_start'))
        trim_end = parse_trim(data.get('trim_end'))
    except ValueError:
        raise BadRequest('Invalid trim time')
    if trim_start is not None and trim_end is not None and trim_end <= trim_start:
        raise BadRequest('Trim end must be after trim start')

    format_id = data.get('format_id')
    if format_id is not None and not (isinstance(format_id, str) and FORMAT_ID_RE.match(format_id)):
        raise BadRequest('Invalid format')
    categories = data.get('sponsorblock_categories')
    if categories is None:
        categories = list(DownloadOptions().sponsorblock_categories)
    if not isinstance(categories, list) or not all(c in SPONSORBLOCK_CATEGORIES for c in categories):
        raise BadRequest('Unknown SponsorBlock category')

    notices = []
    cookies_browser = choice('cookies_browser', COOKIE_BROWSERS, None)
    proxy = valid_proxy(data.get('proxy'))
    rate_limit = choice('rate_limit', RATE_LIMITS, '')
    if (cookies_browser or proxy or rate_limit) and not local:
        # Another device must not read this computer's browser cookies or pick its proxy
        notices.append('Browser cookies, proxy and speed limit work only on the computer running YTDL.')
        cookies_browser, proxy, rate_limit = None, None, ''

    insecure_ssl = flag('insecure_ssl')
    if insecure_ssl:
        notices.append('SSL verification disabled for this download.')
    options = DownloadOptions(
        quality=quality, audio_only=flag('audio_only'),
        container=choice('container', CONTAINERS, 'mp4'), codec=choice('codec', CODECS, 'compatible'),
        audio_format=choice('audio_format', AUDIO_FORMATS, 'mp3'),
        audio_bitrate=choice('audio_bitrate', AUDIO_BITRATES, '192'),
        audio_language=audio_language, extra_audio_languages=languages('extra_audio_languages', 6),
        trim_start=trim_start, trim_end=trim_end,
        subtitles=languages('subtitles', 8), auto_subtitles=flag('auto_subtitles'),
        subtitle_mode=choice('subtitle_mode', SUBTITLE_MODES, 'embed'),
        sponsorblock=choice('sponsorblock', SPONSORBLOCK_MODES, 'off'),
        sponsorblock_categories=list(dict.fromkeys(categories)),
        format_id=format_id, format_has_audio=flag('format_has_audio'),
        max_fps=choice('max_fps', FPS_LIMITS, 0), hdr=flag('hdr'),
        split_chapters=flag('split_chapters'), loudness=flag('loudness'),
        live_from_start=flag('live_from_start'), archive=flag('archive'),
        cookies_browser=cookies_browser, proxy=proxy, rate_limit=rate_limit,
        chapters=flag('chapters', True), thumbnail=flag('thumbnail', True),
        metadata=flag('metadata', True), insecure_ssl=insecure_ssl,
    )
    if not find_ffmpeg():
        notices.append('FFmpeg is missing, so the file is the best single file the site offers '
                       '(often 720p or less) and is not converted, cut or tagged.')
    return options, notices


_download_slots = threading.BoundedSemaphore(MAX_PARALLEL_DOWNLOADS)


def launch_download(url: str, options: DownloadOptions, title: Any, notices: list) -> str:
    """Queue one download; it starts as soon as a slot is free. Returns its id."""
    download_id = str(uuid.uuid4())
    notices = list(notices)
    output_name = None
    if isinstance(title, str) and title.strip():
        output_name = sanitize_output_name(title) or None
        if output_name and output_name != title.strip():
            notices.append(f"File name changed to '{output_name}'.")
    if output_name and options.trimmed:
        # A clip never replaces the whole video saved under the same title
        start = _clip_label(options.trim_start or 0)
        end = _clip_label(options.trim_end) if options.trim_end is not None else 'end'
        output_name = f"{output_name} ({start}-{end})"
    if output_name:
        output_name = _reserve_output_name(download_id, output_name)
    options = replace(options, output_name=output_name)
    downloader = WebDownloader(download_id, insecure_ssl=options.insecure_ssl)

    started = time.time()
    with _state_lock:
        active_downloads[download_id] = {
            'status': 'queued',
            'progress': 0,
            'filename': '',
            'stage': '',
            'error': None,
            'started_at': datetime.now().isoformat(),
            'downloaded_bytes': 0,
            'total_bytes': 0,
            'audio_only': options.audio_only,
            'requested_quality': options.quality,
            'download_notice': ' '.join(notices) or None,
            # One message per item, so the page can show each in its own language
            'download_notices': list(notices),
        }
        _cancel_events[download_id] = downloader.cancel_event

    def task():
        # Wait for a free slot; a download cancelled while queued never starts
        while not _download_slots.acquire(timeout=0.5):
            if downloader.cancel_event.is_set():
                finish_download(download_id, status='cancelled', error='Download cancelled.')
                return
        try:
            if downloader.cancel_event.is_set():
                finish_download(download_id, status='cancelled', error='Download cancelled.')
                return
            with _state_lock:
                state = active_downloads.get(download_id)
                if state is not None and state['status'] == 'queued':
                    state['status'] = 'starting'
            run_download(download_id, downloader, url, options, started)
        finally:
            _download_slots.release()

    threading.Thread(target=task, daemon=True, name=f'download-{download_id[:8]}').start()
    return download_id


def run_download(download_id: str, downloader: "WebDownloader", url: str,
                 options: DownloadOptions, started: float) -> None:
    output_name = options.output_name
    try:
        result = downloader.download(url, options)
        if downloader.notes:
            with _state_lock:
                state = active_downloads.get(download_id)
                if state is not None:
                    state['download_notice'] = ' '.join(
                        filter(None, [state.get('download_notice'), *downloader.notes]))
                    state['download_notices'] = [*state.get('download_notices', []), *downloader.notes]
        if downloader.cancel_event.is_set():
            finish_download(download_id, status='cancelled', error='Download cancelled.')
            return
        if downloader.skipped:
            finish_download(download_id, status='skipped', error='Downloaded before, skipped.')
            return
        if result is None:
            if output_name:
                _remove_leftover_thumbnails(output_name)
            finish_download(download_id, status='error',
                            error=public_error(downloader.last_error,
                                               'Download failed. See the log in the YTDL window.'))
            return
        with _state_lock:
            state = dict(active_downloads.get(download_id) or {})
        path = result if os.path.isfile(result) else _locate_result(state)
        if output_name and not path:
            # The name we asked yt-dlp for is the most reliable clue
            path = _find_by_stem(output_name, options.audio_only)
        elif not path:
            path = _newest_download_since(started)
        if not path:
            finish_download(download_id, status='error',
                            error='The download finished but the file was not found.')
            return
        finish_download(download_id, status='completed', progress=100,
                        filename=os.path.basename(path), file_path=path,
                        total_bytes=os.path.getsize(path))
    except Exception as e:
        if downloader.cancel_event.is_set():
            finish_download(download_id, status='cancelled', error='Download cancelled.')
        else:
            logger.exception("Download %s failed for %s", download_id, log_safe(url))
            finish_download(download_id, status='error', error=public_error(e, 'Download failed.'))


@app.route('/api/download', methods=['POST'])
@rate_limit(max_requests=10, window_seconds=60)
def start_download():
    data = request.get_json(silent=True) or {}
    url = data.get('url')
    url = url.strip() if isinstance(url, str) else ''
    if not url:
        return error_response('URL is required', 400)
    if not validate_url(url):
        return error_response('Invalid or unsupported URL', 400)
    try:
        options, notices = parse_download_options(data, is_local_request())
    except BadRequest as e:
        return error_response(str(e), 400)
    download_id = launch_download(url, options, data.get('output_name'), notices)
    return json_response({'download_id': download_id, 'insecure_ssl': options.insecure_ssl})


@app.route('/api/download_batch', methods=['POST'])
@rate_limit(max_requests=5, window_seconds=60)
def start_download_batch():
    """Several videos (a playlist) with the same settings; they run through the queue."""
    data = request.get_json(silent=True) or {}
    items = data.get('items')
    if not isinstance(items, list) or not items:
        return error_response('No videos chosen', 400)
    if len(items) > PLAYLIST_LIMIT:
        return error_response(f'At most {PLAYLIST_LIMIT} videos at once', 400)
    checked_hosts: Dict[str, bool] = {}
    urls = []
    for item in items:
        url = item.get('url') if isinstance(item, dict) else None
        url = url.strip() if isinstance(url, str) else ''
        host = url_host(url)
        if host not in checked_hosts:
            checked_hosts[host] = validate_url(url)  # one DNS check per site
        if not url.startswith(('http://', 'https://')) or not checked_hosts[host]:
            return error_response('Invalid or unsupported URL in the list', 400)
        urls.append((url, item.get('title')))
    try:
        options, notices = parse_download_options(data, is_local_request())
    except BadRequest as e:
        return error_response(str(e), 400)
    # Settings of one video make no sense for a whole list
    options = replace(options, trim_start=None, trim_end=None, format_id=None)
    ids = [launch_download(url, options, title, notices) for url, title in urls]
    return json_response({'download_ids': ids})


@app.route('/api/cancel_download', methods=['POST'])
def cancel_download():
    data = request.get_json(silent=True) or {}
    download_id = data.get('download_id')
    with _state_lock:
        event = _cancel_events.get(download_id) if isinstance(download_id, str) else None
        if event is None:
            return error_response('Unknown or finished download', 404)
        event.set()
        if download_id in active_downloads:
            active_downloads[download_id]['status'] = 'cancelling'
    return json_response({'status': 'cancelling'})


@app.route('/api/progress/<download_id>')
def get_progress(download_id: str):
    state = get_download_state(download_id)
    if state is None:
        return error_response('Download not found', 404)
    return json_response(public_state(download_id, state))


@app.route('/api/progress_sse/<download_id>')
def progress_sse(download_id: str):
    def event_stream():
        last = None
        idle = 0
        while True:
            state = get_download_state(download_id)
            if state is None:
                yield "event: error\ndata: {\"error\": \"Download not found\"}\n\n"
                return
            payload = public_state(download_id, state)
            if payload != last:
                yield f"data: {json.dumps(payload, ensure_ascii=False)}\n\n"
                last = payload
                idle = 0
            else:
                idle += 1
                if idle % 15 == 0:
                    yield ": keep-alive\n\n"
            if payload.get('status') in TERMINAL_STATES:
                return
            time.sleep(0.5)

    resp = Response(event_stream(), mimetype='text/event-stream')
    resp.headers['X-Accel-Buffering'] = 'no'
    return resp


@app.route('/api/download/<download_id>/file', methods=['GET', 'HEAD'])
def download_file(download_id: str):
    state = get_download_state(download_id)
    if state is None:
        return error_response('Download not found', 404)
    path = _locate_result(state)
    if not path:
        return error_response('File not found or no longer available', 404)
    try:
        return send_download(path)
    except OSError:
        logger.exception("Could not send file for download %s", download_id)
        return error_response('Could not read the file', 500)


@app.route('/download_by_filename/<path:filename>', methods=['GET', 'HEAD'])
def download_by_filename(filename: str):
    path = find_download_file(filename)
    if not path:
        return error_response('File not found', 404)
    try:
        return send_download(path)
    except OSError:
        logger.exception("Could not send file %s", log_safe(filename))
        return error_response('Could not read the file', 500)


@app.route('/api/open_file', methods=['POST'])
def open_file():
    """Open a downloaded file with the system's default player (on the server machine)."""
    data = request.get_json(silent=True) or {}
    path = None
    download_id = data.get('download_id')
    if isinstance(download_id, str) and download_id:
        state = get_download_state(download_id)
        if state:
            path = _locate_result(state)
    if not path:
        path = find_download_file(data.get('filename'))
    if not path:
        return error_response('File not found in the downloads folder', 404)

    try:
        system = platform.system()
        if system == 'Windows':
            os.startfile(path)  # type: ignore[attr-defined]
        elif system == 'Darwin':
            subprocess.Popen(['open', path])
        else:
            subprocess.Popen(['xdg-open', path])
    except (OSError, AttributeError):
        logger.exception("Could not open %s", log_safe(path))
        return error_response('Could not open the file on this computer', 500)
    return json_response({'status': 'opened', 'file': os.path.basename(path)})


@app.route('/api/debug_formats', methods=['POST'])
def debug_formats():
    """Format list for troubleshooting. Only with DEBUG_MODE=true."""
    if not config.DEBUG_MODE:
        return error_response('Not found', 404)
    data = request.get_json(silent=True) or {}
    url = data.get('url')
    url = url.strip() if isinstance(url, str) else ''
    if not validate_url(url):
        return error_response('Invalid or unsupported URL', 400)
    formats = YouTubeDownloader(str(DOWNLOADS_DIR)).list_formats(url)
    heights: Dict[str, int] = {}
    for fmt in formats:
        height = _extract_height(fmt)
        if height:
            heights[str(height)] = heights.get(str(height), 0) + 1
    return json_response({
        'format_count': len(formats),
        'heights': dict(sorted(heights.items(), key=lambda kv: int(kv[0]), reverse=True)),
    })


@app.route('/api/completed_downloads', methods=['GET'])
def list_completed_downloads():
    """Completed downloads. Protected by DOWNLOADS_API_TOKEN (X-API-Token header) when set."""
    token = os.environ.get('DOWNLOADS_API_TOKEN') or app.config.get('DOWNLOADS_API_TOKEN')
    if token:
        supplied = request.headers.get('X-API-Token', '')
        if not hmac.compare_digest(supplied.encode(), str(token).encode()):
            return error_response('Unauthorized', 401)
    with _state_lock:
        items = list(completed_downloads.items())
    return json_response({'completed': [
        {
            'download_id': did,
            'filename': info.get('filename'),
            'status': info.get('status', 'completed'),
            'total_bytes': info.get('total_bytes'),
            'timestamp': info.get('finished_at') or info.get('started_at'),
        }
        for did, info in reversed(items)
    ]})


@app.route('/api/health')
def health():
    return json_response({
        'status': 'ok',
        'version': getattr(config, 'APP_VERSION', 'unknown'),
        'ffmpeg': bool(find_ffmpeg()),
        'active_downloads': len(active_downloads),
        # The page shows the browser sign-in, proxy and speed limit only here
        'local': is_local_request(),
        'impersonate': can_impersonate(),
    })


@app.errorhandler(404)
def not_found(_error):
    return error_response('Not found', 404)


@app.errorhandler(405)
def method_not_allowed(_error):
    return error_response('Method not allowed', 405)


@app.errorhandler(413)
def too_large(_error):
    return error_response('Request too large', 413)


@app.errorhandler(500)
def internal_error(_error):
    return error_response('Internal server error', 500)


@app.after_request
def add_security_headers(response):
    response.headers['X-Content-Type-Options'] = 'nosniff'
    response.headers['X-Frame-Options'] = 'DENY'
    response.headers['Referrer-Policy'] = 'no-referrer'
    response.headers['Content-Security-Policy'] = (
        "default-src 'self'; "
        # Everything the page loads is served from /static: no inline code, no CDN
        "script-src 'self'; "
        "style-src 'self'; "
        "img-src 'self' data: https:; "
        "font-src 'self'; "
        "connect-src 'self'; "
        "frame-ancestors 'none'; "
        "base-uri 'self'; "
        "form-action 'self'"
    )
    if not request.path.startswith(('/api/thumbnail/', '/static/')):
        response.headers['Cache-Control'] = 'no-store'
    return response


def _restart_watcher() -> None:
    """Ctrl+R in the console (Windows) or SIGUSR1 (Unix) restarts the server."""
    try:
        if os.name == 'nt':
            import msvcrt
            while True:
                if msvcrt.kbhit() and msvcrt.getch() == b'\x12':
                    print('\n[INFO] Ctrl+R detected, restarting server...')
                    time.sleep(0.2)
                    os.execv(sys.executable, [sys.executable] + sys.argv)
                time.sleep(0.1)
        else:
            import signal

            def _handler(_signum, _frame):
                print('\n[INFO] Restart signal received, restarting server...')
                os.execv(sys.executable, [sys.executable] + sys.argv)
            signal.signal(signal.SIGUSR1, _handler)
    except Exception as e:
        print(f'[WARN] restart watcher stopped: {e}')


def main() -> None:
    host = getattr(config, 'FLASK_HOST', '127.0.0.1')
    port = getattr(config, 'FLASK_PORT', 5005)
    icons = {'Windows': '🪟', 'Linux': '🐧', 'Darwin': '🍏'}
    print()
    print(f"{icons.get(platform.system(), '💻')} Platform: {platform.system()} {platform.release()}")
    print(f"🐍 Python: {sys.version.split()[0]}")
    print(f"📁 Downloads: {DOWNLOADS_DIR}")
    print("🚀 Starting YTDL Web Interface...")
    print(f"📱 Open your browser and go to: http://localhost:{port}")
    if host not in ('127.0.0.1', 'localhost', '::1'):
        print(f"🌐 Listening on {host}: other devices on your network can open it too")
    if not os.environ.get('YTDL_TUI'):  # the control panel has its own Stop
        print("🛑 Press Ctrl+C to stop the server")

    if config.DEBUG_MODE and threading.current_thread() is threading.main_thread():
        threading.Thread(target=_restart_watcher, daemon=True).start()

    if os.environ.get('USE_WAITRESS', '').strip() == '1':
        try:
            from waitress import serve
            serve(app, host=host, port=port, threads=8)
            return
        except ImportError:
            print("⚠️ Waitress is not installed (pip install waitress), using the built-in server")
    # The Werkzeug debugger allows running code, so it stays off even in DEBUG_MODE
    app.run(debug=False, host=host, port=port, threaded=True, use_reloader=False)


if __name__ == '__main__':
    main()
