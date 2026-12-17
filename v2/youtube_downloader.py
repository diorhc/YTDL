#!/usr/bin/env python3
"""
YTDL download engine: a thin layer over yt-dlp and FFmpeg.

yt-dlp picks the streams, downloads them in parallel fragments and runs FFmpeg
for everything after that: merging, audio conversion, clips, subtitles,
SponsorBlock, chapters, cover and tags. The options are written as yt-dlp
command-line arguments and turned into its settings by yt_dlp.parse_options,
so they mean exactly what the yt-dlp documentation says.
"""

import argparse
import logging
import os
import platform
import re
import shutil
import subprocess
import sys
import threading
import time
import zipfile
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional
from urllib.parse import parse_qs, urlparse

import yt_dlp
from yt_dlp.postprocessor.ffmpeg import FFmpegPostProcessor
from yt_dlp.utils import DownloadCancelled

try:
    import config
except ImportError:  # used as a library outside the app folder
    class config:  # type: ignore[no-redef]
        DEBUG_MODE = False
        CONCURRENT_FRAGMENTS = 8

logger = logging.getLogger(__name__)
BASE_DIR = Path(__file__).resolve().parent

QUALITY_HEIGHTS = {'4k': 2160, '1440p': 1440, '1080p': 1080, '720p': 720,
                   '480p': 480, '360p': 360, '240p': 240, '144p': 144}
CONTAINERS = ('mp4', 'mkv', 'webm')
CODECS = ('compatible', 'best')
AUDIO_FORMATS = ('mp3', 'm4a', 'opus', 'flac', 'wav')
AUDIO_BITRATES = ('320', '192', '128')
SUBTITLE_MODES = ('embed', 'file', 'burn')
SPONSORBLOCK_MODES = ('off', 'remove', 'mark')
SPONSORBLOCK_CATEGORIES = ('sponsor', 'selfpromo', 'interaction', 'intro', 'outro',
                           'preview', 'filler', 'music_offtopic')
# What "Cut out" removes unless other categories are chosen
SPONSORBLOCK_DEFAULT = ('sponsor', 'selfpromo', 'interaction')
COOKIE_BROWSERS = ('chrome', 'firefox', 'edge', 'brave', 'opera', 'vivaldi', 'chromium', 'safari')
RATE_LIMITS = ('', '500K', '1M', '2M', '5M', '10M')
FPS_LIMITS = (0, 30, 60)
ARCHIVE_NAME = '.ytdl-archive.txt'
PLAYLIST_LIMIT = 500
DZEN_DOMAINS = ('dzen.ru', 'zen.yandex.ru', 'zen.yandex.com')

# yt-dlp post-processor -> what the browser shows while it runs
STAGES = {
    'Merger': 'Merging video and audio',
    'FFmpegMerger': 'Merging video and audio',
    'FFmpegExtractAudio': 'Converting audio',
    'FFmpegVideoRemuxer': 'Repacking the file',
    'FFmpegSubtitlesConvertor': 'Converting subtitles',
    'FFmpegEmbedSubtitle': 'Adding subtitles',
    'SponsorBlock': 'Asking SponsorBlock',
    'ModifyChapters': 'Cutting sponsor segments',
    'FFmpegMetadata': 'Adding chapters and tags',
    'FFmpegThumbnailsConvertor': 'Preparing the cover',
    'EmbedThumbnail': 'Adding the cover',
    'FFmpegFixupM3u8': 'Fixing the stream',
    'FFmpegFixupM4a': 'Fixing the stream',
    'FFmpegFixupStretched': 'Fixing the stream',
    'FFmpegFixupDuplicateMoov': 'Fixing the stream',
    'FFmpegFixupTimestamp': 'Fixing the stream',
    'FFmpegFixupDuration': 'Fixing the stream',
    'FFmpegSplitChapters': 'Splitting into chapters',
    'Loudness': 'Evening out loudness',
    'BurnSubtitles': 'Burning in subtitles',
}


# --------------------------------------------------------------------------- URLs

def url_host(url: str) -> str:
    """Lower-case host name of a URL ('' if there is none)."""
    try:
        return (urlparse(url.strip()).hostname or '').lower().rstrip('.')
    except (ValueError, AttributeError):
        return ''


def host_is(url: str, *domains: str) -> bool:
    """True if the URL's host is one of `domains` or a subdomain of one.

    Compares the parsed host, not a substring of the URL: "vk.com" in
    "https://evil.example/?vk.com" would match, this doesn't.
    """
    host = url_host(url)
    return any(host == d or host.endswith('.' + d) for d in domains)


def detect_platform(url: str) -> str:
    for name, domains in (
        ('youtube', ('youtube.com', 'youtu.be', 'youtube-nocookie.com')),
        ('vk', ('vk.com', 'vk.ru', 'vkontakte.ru', 'vkvideo.ru')),
        ('dzen', DZEN_DOMAINS),
        ('rutube', ('rutube.ru',)),
        ('instagram', ('instagram.com',)),
        ('tiktok', ('tiktok.com',)),
        ('twitch', ('twitch.tv',)),
        ('vimeo', ('vimeo.com',)),
    ):
        if host_is(url, *domains):
            return name
    return 'unknown'


# --------------------------------------------------------------------------- tools

_FFMPEG: Optional[List[Optional[str]]] = None
_FFMPEG_LOCK = threading.Lock()


def find_ffmpeg() -> Optional[str]:
    """Full path of a working ffmpeg: the bundled one first, then PATH."""
    global _FFMPEG
    with _FFMPEG_LOCK:
        if _FFMPEG is None:
            exe = 'ffmpeg.exe' if os.name == 'nt' else 'ffmpeg'
            candidates = [BASE_DIR / 'python_embedded' / 'bin' / exe, shutil.which('ffmpeg')]
            if platform.system() == 'Darwin':
                candidates += ['/opt/homebrew/bin/ffmpeg', '/usr/local/bin/ffmpeg']
            found = None
            for candidate in candidates:
                if candidate and os.path.isfile(candidate):
                    try:
                        ok = subprocess.run([str(candidate), '-version'], capture_output=True,
                                            timeout=10).returncode == 0
                    except (OSError, subprocess.SubprocessError):
                        ok = False
                    if ok:
                        found = str(candidate)
                        break
            _FFMPEG = [found]
        return _FFMPEG[0]


_JS_RUNTIMES: Optional[Dict[str, Dict[str, str]]] = None


def js_runtimes() -> Dict[str, Dict[str, str]]:
    """JavaScript runtimes for yt-dlp (YouTube needs one to list every format).

    Deno installed with pip lives in Scripts/ or bin/, which is not on PATH when
    the app runs from the embedded Python or a .venv, so its path is passed on.
    """
    global _JS_RUNTIMES
    if _JS_RUNTIMES is None:
        found: Dict[str, Dict[str, str]] = {}
        try:
            from deno import find_deno_bin  # pip package "deno"
            path = find_deno_bin()
            if path and os.path.isfile(path):
                found['deno'] = {'path': str(path)}
        except Exception:
            pass
        if 'deno' not in found and shutil.which('deno'):
            found['deno'] = {}
        if shutil.which('node'):
            found['node'] = {}  # e.g. Termux: pkg install nodejs
        _JS_RUNTIMES = found
    return _JS_RUNTIMES


def ydl_client(opts: Dict[str, Any]) -> "yt_dlp.YoutubeDL":
    """yt_dlp.YoutubeDL with the JavaScript runtimes found on this machine."""
    if js_runtimes():
        opts = {**opts, 'js_runtimes': js_runtimes()}
    return yt_dlp.YoutubeDL(opts)


def youtube_video_link(url: str) -> bool:
    """A YouTube link to one video, even when it also carries ?list=."""
    if not host_is(url, 'youtube.com', 'youtu.be', 'youtube-nocookie.com'):
        return False
    try:
        parsed = urlparse(url.strip())
    except ValueError:
        return False
    if host_is(url, 'youtu.be'):
        return len(parsed.path.strip('/')) >= 6
    return bool(parse_qs(parsed.query).get('v')) or bool(
        re.match(r'^/(shorts|live|embed)/[\w-]{6,}', parsed.path))


def cookies_file() -> Optional[str]:
    path = BASE_DIR / 'cookies.txt'
    return str(path) if path.is_file() else None


def can_impersonate() -> bool:
    """curl_cffi lets yt-dlp connect like a real Chrome (sites behind Cloudflare)."""
    try:
        import importlib.util
        return importlib.util.find_spec('curl_cffi') is not None
    except (ImportError, ValueError):
        return False


def platform_headers(url: str) -> Dict[str, str]:
    """Referers some Russian sites check before they hand out the video."""
    if host_is(url, *DZEN_DOMAINS):
        return {'Referer': 'https://dzen.ru/', 'Origin': 'https://dzen.ru'}
    if host_is(url, 'rutube.ru'):
        return {'Referer': 'https://rutube.ru/'}
    return {}


# --------------------------------------------------------------------------- options

@dataclass
class DownloadOptions:
    """Everything one download can ask yt-dlp and FFmpeg for."""
    quality: str = 'best'                  # 'best' or a QUALITY_HEIGHTS key
    audio_only: bool = False
    container: str = 'mp4'                 # CONTAINERS
    codec: str = 'compatible'              # H.264/AAC that plays everywhere, or the best (AV1/VP9)
    audio_format: str = 'mp3'              # AUDIO_FORMATS, for audio_only
    audio_bitrate: str = '192'             # kbit/s of lossy audio
    audio_language: Optional[str] = None
    trim_start: Optional[float] = None
    trim_end: Optional[float] = None
    subtitles: List[str] = field(default_factory=list)
    auto_subtitles: bool = False           # also YouTube's automatic captions
    subtitle_mode: str = 'embed'           # into the video, or .srt files next to it
    sponsorblock: str = 'off'              # SPONSORBLOCK_MODES, YouTube only
    sponsorblock_categories: List[str] = field(default_factory=lambda: list(SPONSORBLOCK_DEFAULT))
    extra_audio_languages: List[str] = field(default_factory=list)  # more tracks in one file
    format_id: Optional[str] = None        # an exact yt-dlp format instead of quality
    format_has_audio: bool = False
    max_fps: int = 0                       # 0: highest
    hdr: bool = False
    split_chapters: bool = False           # one file per chapter, packed in a ZIP
    loudness: bool = False                 # even out loudness (audio downloads)
    live_from_start: bool = False
    archive: bool = False                  # skip videos downloaded before
    cookies_browser: Optional[str] = None  # COOKIE_BROWSERS
    proxy: Optional[str] = None
    rate_limit: str = ''                   # RATE_LIMITS
    impersonate: bool = False
    chapters: bool = True
    thumbnail: bool = True
    metadata: bool = True
    output_name: Optional[str] = None
    insecure_ssl: bool = False

    @property
    def trimmed(self) -> bool:
        return self.trim_start is not None or self.trim_end is not None


def format_selector(o: DownloadOptions, ffmpeg: bool) -> str:
    """yt-dlp -f: best video up to the chosen height plus the chosen audio track(s)."""
    lang = f'[language^={o.audio_language}]' if o.audio_language else ''
    if o.audio_only:
        return f'ba{lang}/ba/b' if lang else 'ba/b'
    if o.format_id:
        if o.format_has_audio or not ffmpeg:
            return f'{o.format_id}/b'
        return f'{o.format_id}+ba{lang}/{o.format_id}+ba/{o.format_id}' if lang else \
            f'{o.format_id}+ba/{o.format_id}'
    height = QUALITY_HEIGHTS.get(o.quality)
    h = f'[height<={height}]' if height else ''
    if o.max_fps:
        h += f'[fps<={o.max_fps}]'
    if not ffmpeg:
        # Separate video and audio streams need FFmpeg to be joined
        return f'b{h}{lang}/b{h}/b' if lang else f'b{h}/b'
    parts = []
    extra = [x for x in o.extra_audio_languages if x != o.audio_language]
    if extra:
        tracks = ''.join(f'+ba[language^={x}]' for x in [o.audio_language, *extra] if x)
        if not o.audio_language:
            tracks = '+ba' + tracks
        # A video-only stream first: with one that has sound (e.g. format 18)
        # its track comes on top and the languages no longer line up
        parts += [f'bv{h}{tracks}', f'bv*{h}{tracks}']
    if lang:
        parts.append(f'bv*{h}+ba{lang}')
    parts += [f'bv*{h}+ba', f'b{h}', 'bv*+ba', 'b']
    return '/'.join(parts)


def format_sort(o: DownloadOptions) -> List[str]:
    """yt-dlp -S: which of the formats that fit wins."""
    if o.audio_only:
        return {'m4a': ['acodec:aac'], 'opus': ['acodec:opus']}.get(o.audio_format, [])
    # HDR before fps: at low resolutions YouTube often has SDR only at 30 fps,
    # and an HDR 60 fps stream would win and look washed out on SDR screens
    hdr = 'hdr:12' if o.hdr else 'hdr:sdr'
    if o.container == 'webm':
        return ['res', hdr, 'fps', 'vcodec:vp9', 'acodec:opus']
    if o.codec == 'compatible' and not o.hdr:
        # H.264 has no HDR, so HDR switches the codec to the best one
        return ['res', hdr, 'fps', 'vcodec:h264', 'acodec:aac']
    return ['res', hdr, 'fps']


def time_text(seconds: float) -> str:
    return f'{seconds:.3f}'.rstrip('0').rstrip('.')


# --remux-video rules for MP4: source>target, the last one is the fallback
MP4_REMUX_RULES = 'mp4>mp4/m4v>mp4/mov>mp4/webm>mp4/mkv>mkv/mkv'


def cli_arguments(o: DownloadOptions, ffmpeg: Optional[str], url: str = '') -> List[str]:
    """The yt-dlp command line for these options (without the URL)."""
    args = [
        '--no-playlist', '--no-mtime', '--force-overwrites',
        '--concurrent-fragments', str(config.CONCURRENT_FRAGMENTS),
        '--retries', '10', '--fragment-retries', '10',
        '--file-access-retries', '5', '--extractor-retries', '3',
        '-f', format_selector(o, bool(ffmpeg)),
    ]
    sort = format_sort(o)
    if sort:
        args += ['-S', ','.join(sort)]
    if o.insecure_ssl:
        args.append('--no-check-certificates')
    if o.cookies_browser:
        args += ['--cookies-from-browser', o.cookies_browser]
    elif cookies_file():
        args += ['--cookies', cookies_file()]
    if o.proxy:
        args += ['--proxy', o.proxy]
    if o.rate_limit:
        args += ['--limit-rate', o.rate_limit]
    if o.impersonate and can_impersonate():
        args += ['--impersonate', 'chrome']
    if o.live_from_start:
        args.append('--live-from-start')
    if ffmpeg:
        args += ['--ffmpeg-location', ffmpeg]

    is_youtube = detect_platform(url) == 'youtube' if url else True
    if o.audio_only:
        if ffmpeg:
            args += ['-x', '--audio-format', o.audio_format]
            if o.audio_format in ('mp3', 'm4a', 'opus'):
                args += ['--audio-quality', f'{o.audio_bitrate}K']
    elif ffmpeg:
        if len([x for x in o.extra_audio_languages if x != o.audio_language]) > 0 and not o.format_id:
            args.append('--audio-multistreams')
        args += ['--merge-output-format', {'mp4': 'mp4/mkv', 'webm': 'webm/mkv'}.get(o.container, 'mkv')]
        # A single-file format is repacked too; a merge that had to fall back
        # to MKV (codecs MP4 can't hold) stays MKV, and so does anything else
        # MP4 can't take without re-encoding (OGG/Theora, FLV, ...)
        if o.container == 'mp4':
            args += ['--remux-video', MP4_REMUX_RULES]
        elif o.container == 'mkv':
            args += ['--remux-video', 'mkv']

    if not ffmpeg:
        if o.subtitles and not o.audio_only:
            args += ['--write-subs', '--sub-langs', ','.join(o.subtitles)]
            if o.auto_subtitles:
                args.append('--write-auto-subs')
        return args

    if o.trimmed:
        start = time_text(o.trim_start or 0)
        end = time_text(o.trim_end) if o.trim_end is not None else 'inf'
        # Cut on the exact frames, not the nearest keyframes (re-encodes the edges)
        args += ['--download-sections', f'*{start}-{end}', '--force-keyframes-at-cuts']

    if o.subtitles and not o.audio_only:
        # --write-subs is needed for the subtitles people wrote (with only
        # --write-auto-subs yt-dlp skips them); build_ydl_opts still has the
        # files deleted once they are inside the video
        args += ['--write-subs', '--sub-langs', ','.join(o.subtitles)]
        if o.auto_subtitles:
            args.append('--write-auto-subs')
        if o.subtitle_mode == 'embed':
            args.append('--embed-subs')
        else:
            # .srt files; for "burn" BurnSubtitlesPP draws them into the picture
            args += ['--convert-subs', 'srt']

    # SponsorBlock times are for the whole video, so not for a clip
    if o.sponsorblock != 'off' and is_youtube and not o.trimmed:
        categories = ','.join(c for c in o.sponsorblock_categories if c in SPONSORBLOCK_CATEGORIES)
        if o.sponsorblock == 'remove':
            args += ['--sponsorblock-remove', categories or ','.join(SPONSORBLOCK_DEFAULT)]
        else:
            args += ['--sponsorblock-mark', categories or 'all']

    if o.metadata:
        args.append('--embed-metadata')
    # Chapter times are for the whole video, so a clip gets none
    args.append('--embed-chapters' if o.chapters and not o.trimmed else '--no-embed-chapters')
    if o.split_chapters and not o.trimmed:
        args.append('--split-chapters')
    # Containers that can carry a cover image
    can_hold_cover = o.audio_format != 'wav' if o.audio_only else o.container != 'webm'
    if o.thumbnail and can_hold_cover:
        args.append('--embed-thumbnail')
    return args


def output_template(download_dir: Path, output_name: Optional[str]) -> str:
    """Where yt-dlp writes. The extension is always yt-dlp's own."""
    if output_name:
        safe = re.sub(r'[<>:"/\\|?*]', '_', output_name)
        # "%" starts a yt-dlp template field: a title like "100%(x)s" must stay literal
        safe = safe.replace('%', '%%')
        return str(download_dir / f'{safe}.%(ext)s')
    return str(download_dir / '%(title).200B.%(ext)s')


def chapter_dir(download_dir: Path, output_name: Optional[str]) -> Path:
    safe = re.sub(r'[<>:"/\\|?*%]', '_', output_name) if output_name else 'video'
    return download_dir / '.chapters' / safe


def build_ydl_opts(o: DownloadOptions, download_dir: Path, ffmpeg: Optional[str],
                   url: str = '') -> Dict[str, Any]:
    """yt-dlp settings for one download, made by yt-dlp's own option parser."""
    opts = yt_dlp.parse_options(cli_arguments(o, ffmpeg, url)).ydl_opts
    opts['outtmpl'] = {'default': output_template(download_dir, o.output_name)}
    if o.archive:
        opts['download_archive'] = str(download_dir / ARCHIVE_NAME)
    if o.split_chapters:
        opts['outtmpl']['chapter'] = str(chapter_dir(download_dir, o.output_name) /
                                         '%(section_number)03d %(section_title).120B.%(ext)s')
    for pp in opts.get('postprocessors') or []:
        if pp.get('key') == 'FFmpegEmbedSubtitle':
            pp['already_have_subtitle'] = False  # no .vtt files left next to the video
    headers = platform_headers(url)
    if headers:
        opts['http_headers'] = {**(opts.get('http_headers') or {}), **headers}
    return opts


# --------------------------------------------------------------------------- FFmpeg steps
# Two things yt-dlp has no option for. They run inside yt-dlp's own chain of
# post-processors, before tags and cover are added.

AUDIO_ENCODERS = {
    'mp3': ['-c:a', 'libmp3lame', '-ar', '44100'],
    'm4a': ['-c:a', 'aac', '-ar', '48000'],
    'opus': ['-c:a', 'libopus', '-ar', '48000'],
    'ogg': ['-c:a', 'libvorbis', '-ar', '48000'],
    'flac': ['-c:a', 'flac', '-ar', '48000'],
    'wav': ['-c:a', 'pcm_s16le', '-ar', '48000'],
}


class LoudnessPP(FFmpegPostProcessor):
    """EBU R128 loudness normalisation (ffmpeg loudnorm) of an audio file."""

    def __init__(self, downloader=None, bitrate: str = '192'):
        super().__init__(downloader)
        self.bitrate = bitrate

    @classmethod
    def pp_key(cls):
        return 'Loudness'

    def run(self, info):
        path = info['filepath']
        ext = Path(path).suffix.lstrip('.').lower()
        encoder = AUDIO_ENCODERS.get(ext)
        if not encoder:
            self.report_warning(f'Loudness: {ext} files are left as they are')
            return [], info
        opts = ['-vn', '-map_metadata', '0', '-af', 'loudnorm=I=-16:TP=-1.5:LRA=11', *encoder]
        if ext in ('mp3', 'm4a', 'opus', 'ogg'):
            opts += ['-b:a', f'{self.bitrate}k']
        temp = str(Path(path).with_name(f'{Path(path).stem}.loud.{ext}'))
        self.to_screen(f'Evening out loudness of "{Path(path).name}"')
        self.run_ffmpeg(path, temp, opts)
        os.replace(temp, path)
        return [], info


class BurnSubtitlesPP(FFmpegPostProcessor):
    """Draws the first subtitle track into the picture (re-encodes the video)."""

    @classmethod
    def pp_key(cls):
        return 'BurnSubtitles'

    def run(self, info):
        subs = info.get('requested_subtitles') or {}
        files = [s['filepath'] for s in subs.values() if s and s.get('filepath') and os.path.isfile(s['filepath'])]
        if not files:
            self.report_warning('No subtitles to burn in')
            return [], info
        path = Path(info['filepath'])
        # The subtitles filter can't take Windows paths with drive colons,
        # so ffmpeg runs in the folder and reads a plain file name
        plain = path.parent / '.ytdl-burn.srt'
        shutil.copyfile(files[0], plain)
        if path.suffix.lower() == '.webm':
            video = ['-c:v', 'libvpx-vp9', '-crf', '32', '-b:v', '0', '-row-mt', '1',
                     '-deadline', 'good', '-cpu-used', '4']
        else:
            video = ['-c:v', 'libx264', '-crf', '20', '-preset', 'veryfast', '-pix_fmt', 'yuv420p']
        temp = path.with_name(f'{path.stem}.burn{path.suffix}')
        cmd = [self.executable, '-y', '-loglevel', 'error', '-i', path.name,
               '-vf', f'subtitles={plain.name}', '-map', '0:v:0', '-map', '0:a?',
               *video, '-c:a', 'copy', temp.name]
        self.to_screen(f'Burning subtitles into "{path.name}"')
        try:
            result = subprocess.run(cmd, cwd=str(path.parent), capture_output=True, text=True,
                                    encoding='utf-8', errors='replace')
            if result.returncode != 0:
                raise yt_dlp.utils.PostProcessingError(
                    'Could not burn in subtitles: ' + (result.stderr.strip().splitlines() or ['ffmpeg failed'])[-1])
            os.replace(temp, path)
        finally:
            for leftover in (plain, temp):
                try:
                    leftover.unlink()
                except OSError:
                    pass
        return files, info


def insert_post_processor(ydl: "yt_dlp.YoutubeDL", pp: Any) -> None:
    """Put `pp` after the conversion steps but before tags and cover are added."""
    chain = ydl._pps['post_process']
    later = ('FFmpegMetadataPP', 'EmbedThumbnailPP', 'FFmpegEmbedSubtitlePP',
             'FFmpegConcatPP', 'MoveFilesAfterDownloadPP', 'FFmpegSplitChaptersPP')
    index = next((i for i, p in enumerate(chain) if type(p).__name__ in later), len(chain))
    chain.insert(index, pp)
    pp.set_downloader(ydl)
    for hook in ydl._postprocessor_hooks:
        pp.add_progress_hook(hook)


def pack_chapters(info: Dict[str, Any], download_dir: Path, output_name: Optional[str]) -> Optional[str]:
    """Chapter files of --split-chapters, packed into "<name> - chapters.zip"."""
    folder = chapter_dir(download_dir, output_name)
    files = sorted(p for p in folder.glob('*') if p.is_file()) if folder.is_dir() else []
    if not files:
        return None
    stem = re.sub(r'[<>:"/\\|?*]', '_', output_name or str(info.get('title') or 'video'))
    target = download_dir / f'{stem} - chapters.zip'
    with zipfile.ZipFile(target, 'w', zipfile.ZIP_STORED) as archive:
        for item in files:
            archive.write(item, item.name)
    shutil.rmtree(folder, ignore_errors=True)
    return str(target)


# --------------------------------------------------------------------------- engine

class _YdlLogger:
    """yt-dlp messages go to the console (the YTDL window shows them)."""

    def __init__(self, owner: "YouTubeDownloader"):
        self.owner = owner

    def debug(self, msg: str) -> None:
        if msg.startswith('[debug] ') and not config.DEBUG_MODE:
            return
        if 'has already been recorded in the archive' in msg:
            self.owner.skipped = True
        print(msg, flush=True)

    info = debug

    def warning(self, msg: str) -> None:
        if 'No supported JavaScript runtime' in msg and not config.DEBUG_MODE:
            return
        print(f'WARNING: {msg}', flush=True)

    def error(self, msg: str) -> None:
        self.owner.last_error = msg
        print(msg, flush=True)


class YouTubeDownloader:
    """Downloads one URL at a time with the given options."""

    def __init__(self, download_path: str = './downloads', insecure_ssl: bool = False):
        self.download_path = Path(download_path)
        self.download_path.mkdir(parents=True, exist_ok=True)
        self.insecure_ssl = insecure_ssl
        self.cancel_event: Optional[threading.Event] = None
        # Text of the last yt-dlp error, for a short message in the browser
        self.last_error: str = ''
        # Things that changed on the way, e.g. subtitles that could not be fetched
        self.notes: List[str] = []
        self.on_progress: Optional[Callable[[Dict[str, Any]], None]] = None
        self.on_stage: Optional[Callable[[str], None]] = None
        self._streams: Dict[str, List[float]] = {}
        # True when the archive says this video was downloaded before
        self.skipped = False

    # Kept as a method for older callers and tests
    def _detect_platform(self, url: str) -> str:
        return detect_platform(url)

    @property
    def ffmpeg_path(self) -> Optional[str]:
        return find_ffmpeg()

    def _is_cancelled(self) -> bool:
        return bool(self.cancel_event and self.cancel_event.is_set())

    @staticmethod
    def _is_format_stream(name: str) -> bool:
        """A temporary single stream of a merge (Title.f137.mp4) or a temp file."""
        return bool(re.search(r'\.(f\d+(-\d+)?|temp)\.[A-Za-z0-9]+$', name))

    # ----------------------------------------------------------------- info

    def _base_opts(self, url: str) -> Dict[str, Any]:
        opts: Dict[str, Any] = {
            'quiet': True, 'no_warnings': not config.DEBUG_MODE, 'noplaylist': True,
            'socket_timeout': 30, 'extractor_retries': 3,
        }
        if self.insecure_ssl:
            opts['nocheckcertificate'] = True
        if cookies_file():
            opts['cookiefile'] = cookies_file()
        headers = platform_headers(url)
        if headers:
            opts['http_headers'] = headers
        return opts

    def get_video_info(self, url: str, playlists: bool = False,
                       cookies_browser: Optional[str] = None) -> Optional[Dict[str, Any]]:
        """yt-dlp's information about the video, or None. Errors are raised.

        With playlists=True a playlist or channel comes back as a playlist with
        flat entries (title, address, duration) instead of its first video. A
        video link that also names a list (a Mix, a playlist it was opened from)
        stays one video, as it does on YouTube itself.
        """
        opts = self._base_opts(url)
        if cookies_browser in COOKIE_BROWSERS:
            opts.pop('cookiefile', None)
            opts['cookiesfrombrowser'] = (cookies_browser,)
        if playlists and youtube_video_link(url):
            playlists = False
        if playlists:
            opts['extract_flat'] = 'in_playlist'
            opts['playlistend'] = PLAYLIST_LIMIT
        with ydl_client(opts) as ydl:
            info = ydl.extract_info(url, download=False)
            if playlists and info and info.get('_type') in ('playlist', 'multi_video'):
                entries = [e for e in info.get('entries') or [] if e]
                # A channel lists its tabs (Videos, Shorts...): open the first one
                if entries and all(e.get('_type') == 'url' and e.get('ie_key') == 'YoutubeTab'
                                   for e in entries):
                    info = ydl.extract_info(entries[0]['url'], download=False)
                return ydl_sanitize(info) if info else None
        if info and info.get('_type') in ('playlist', 'multi_video'):
            entries = [e for e in info.get('entries') or [] if e]
            info = entries[0] if entries else None
        return ydl_sanitize(info) if info else None

    # ----------------------------------------------------------------- hooks

    def _progress_hook(self, d: Dict[str, Any]) -> None:
        if self._is_cancelled():
            raise DownloadCancelled('Download cancelled')
        status = d.get('status')
        if status == 'downloading':
            key = d.get('tmpfilename') or d.get('filename') or ''
            total = d.get('total_bytes') or d.get('total_bytes_estimate') or 0
            self._streams[key] = [float(d.get('downloaded_bytes') or 0), float(total)]
            done = sum(v[0] for v in self._streams.values())
            size = sum(v[1] for v in self._streams.values())
            info = d.get('info_dict') or {}
            kind = 'audio' if info.get('vcodec') == 'none' else 'video'
            if self.on_progress:
                self.on_progress({
                    'status': 'downloading', 'downloaded_bytes': done, 'total_bytes': size,
                    'speed': d.get('speed'), 'eta': d.get('eta'),
                    'stage': f'Downloading {kind}' if len(self._streams) > 1 or kind == 'audio' else '',
                })
        elif status == 'finished':
            key = d.get('tmpfilename') or d.get('filename') or ''
            if key in self._streams:
                self._streams[key][0] = self._streams[key][1] or self._streams[key][0]
            print(f"[download] Finished {Path(d.get('filename') or '').name}", flush=True)

    def _postprocessor_hook(self, d: Dict[str, Any]) -> None:
        if self._is_cancelled():
            raise DownloadCancelled('Download cancelled')
        if d.get('status') == 'started':
            stage = STAGES.get(str(d.get('postprocessor') or ''))
            if stage and self.on_stage:
                self.on_stage(stage)

    # ----------------------------------------------------------------- download

    def download(self, url: str, options: Optional[DownloadOptions] = None) -> Optional[str]:
        """Download `url`; returns the path of the finished file, or None."""
        o = options or DownloadOptions()
        if self.insecure_ssl and not o.insecure_ssl:
            o = replace(o, insecure_ssl=True)
        url = (url or '').strip()
        if not url.startswith(('http://', 'https://')):
            self.last_error = 'URL must start with http:// or https://'
            return None
        ffmpeg = find_ffmpeg()
        print(f'Downloading {url}', flush=True)
        print('  ' + describe(o, bool(ffmpeg)), flush=True)

        attempts = 3
        for attempt in range(attempts):
            if self._is_cancelled():
                return None
            self._streams = {}
            opts = build_ydl_opts(o, self.download_path, ffmpeg, url)
            opts.update({
                # The yt-dlp command line only reports errors after the download
                # and goes on; here they must fail the download (and be retried)
                'ignoreerrors': False,
                'quiet': True, 'noprogress': True, 'logger': _YdlLogger(self),
                'progress_hooks': [self._progress_hook],
                'postprocessor_hooks': [self._postprocessor_hook],
            })
            try:
                with ydl_client(opts) as ydl:
                    if ffmpeg and o.audio_only and o.loudness:
                        insert_post_processor(ydl, LoudnessPP(ydl, o.audio_bitrate))
                    if ffmpeg and o.subtitles and o.subtitle_mode == 'burn' and not o.audio_only:
                        insert_post_processor(ydl, BurnSubtitlesPP(ydl))
                    info = ydl.extract_info(url, download=True)
                if self.skipped:
                    self.last_error = 'already downloaded'
                    print('Already downloaded before (archive); skipped.', flush=True)
                    return None
                path = self._result_path(info)
                if path and o.split_chapters and not o.trimmed:
                    packed = pack_chapters(info, self.download_path, o.output_name)
                    if packed:
                        path = packed
                    else:
                        self.notes.append('The video has no chapters, so it was saved whole.')
                if path:
                    print(f'Saved {Path(path).name}', flush=True)
                    return path
                self.last_error = 'The download finished but the file was not found.'
                return None
            except DownloadCancelled:
                self.last_error = 'cancelled'
                return None
            except Exception as e:  # yt-dlp raises DownloadError and friends
                if self._is_cancelled():
                    self.last_error = 'cancelled'
                    return None
                text = str(e)
                self.last_error = text
                if o.subtitles and 'subtitle' in text.lower():
                    print('Subtitles could not be downloaded; trying again without them.', flush=True)
                    self.notes.append('Subtitles were not available, so the file has none.')
                    o = replace(o, subtitles=[], auto_subtitles=False)
                    continue
                if o.sponsorblock != 'off' and 'sponsorblock' in text.lower():
                    print('SponsorBlock did not answer; trying again without it.', flush=True)
                    self.notes.append('SponsorBlock did not answer, so nothing was cut.')
                    o = replace(o, sponsorblock='off')
                    continue
                if (not o.impersonate and can_impersonate() and attempt < attempts - 1 and
                        ('impersonat' in text.lower() or 'cloudflare' in text.lower() or
                         ('HTTP Error 403' in text and detect_platform(url) != 'youtube'))):
                    print('The site blocks scripts; trying again as a Chrome browser.', flush=True)
                    o = replace(o, impersonate=True)
                    continue
                if 'HTTP Error 403' in text and attempt < attempts - 1:
                    # YouTube sometimes refuses one stream address; a new
                    # extraction gets fresh addresses and usually works
                    print(f'The site refused the stream (403), trying again '
                          f'(attempt {attempt + 2}/{attempts})...', flush=True)
                    time.sleep(2 + attempt * 2)
                    continue
                return None
        return None

    def download_video(self, url: str, quality: str = 'best', audio_only: bool = False,
                       output_name: Optional[str] = None) -> bool:
        """Short form used by older callers."""
        return self.download(url, DownloadOptions(quality=quality, audio_only=audio_only,
                                                  output_name=output_name)) is not None

    @staticmethod
    def _result_path(info: Optional[Dict[str, Any]]) -> Optional[str]:
        if not info:
            return None
        for item in info.get('requested_downloads') or []:
            path = item.get('filepath') or item.get('_filename')
            if path and os.path.isfile(path):
                return path
        path = info.get('filepath') or info.get('_filename')
        return path if path and os.path.isfile(path) else None

    def list_formats(self, url: str) -> List[Dict[str, Any]]:
        info = self.get_video_info(url) or {}
        return [f for f in info.get('formats') or [] if isinstance(f, dict)]


def ydl_sanitize(info: Dict[str, Any]) -> Dict[str, Any]:
    """Plain JSON-safe copy of yt-dlp's info (drops internal objects)."""
    return yt_dlp.YoutubeDL.sanitize_info(info)


def describe(o: DownloadOptions, ffmpeg: bool) -> str:
    """One line about what will be made, for the log."""
    if o.audio_only:
        what = o.audio_format.upper() if ffmpeg else 'audio (original format, no FFmpeg)'
    else:
        what = f"{o.quality} {o.container.upper() if ffmpeg else ''} {o.codec if ffmpeg else 'single file'}"
    bits = [what.strip()]
    if o.audio_language:
        bits.append(f'audio {o.audio_language}')
    if o.trimmed:
        bits.append(f'clip {time_text(o.trim_start or 0)}-{time_text(o.trim_end) if o.trim_end else "end"}s')
    if o.subtitles:
        bits.append(f"subtitles {','.join(o.subtitles)} ({o.subtitle_mode})")
    if o.sponsorblock != 'off':
        bits.append(f'SponsorBlock {o.sponsorblock}')
    for on, text in ((o.format_id, f'format {o.format_id}'), (o.extra_audio_languages, 'several audio tracks'),
                     (o.max_fps, f'up to {o.max_fps} fps'), (o.hdr, 'HDR'),
                     (o.loudness and o.audio_only, 'even loudness'),
                     (o.split_chapters, 'one file per chapter'), (o.live_from_start, 'live from start'),
                     (o.archive, 'skip repeats'), (o.cookies_browser, f'cookies from {o.cookies_browser}'),
                     (o.proxy, 'proxy'), (o.rate_limit, f'limit {o.rate_limit}/s')):
        if on:
            bits.append(text)
    return ' · '.join(bits)


# --------------------------------------------------------------------------- CLI

def parse_time(value: Optional[str]) -> Optional[float]:
    """"90", "1:30" or "0:01:30" -> seconds."""
    if value is None or value == '':
        return None
    seconds = 0.0
    for part in str(value).split(':'):
        seconds = seconds * 60 + float(part)
    return seconds


def main() -> None:
    parser = argparse.ArgumentParser(description='YTDL: download video and audio with yt-dlp and FFmpeg')
    parser.add_argument('url', nargs='?', help='Video URL')
    parser.add_argument('-q', '--quality', default='best', choices=['best', *QUALITY_HEIGHTS])
    parser.add_argument('-o', '--output', help='File name without extension')
    parser.add_argument('-d', '--download-path', default='./downloads')
    parser.add_argument('--audio-only', action='store_true', help='Download audio only')
    parser.add_argument('--audio-format', default='mp3', choices=AUDIO_FORMATS)
    parser.add_argument('--audio-bitrate', default='192', choices=AUDIO_BITRATES)
    parser.add_argument('--audio-language', help='Audio track language, e.g. en or ru')
    parser.add_argument('--container', default='mp4', choices=CONTAINERS)
    parser.add_argument('--codec', default='compatible', choices=CODECS,
                        help='compatible: H.264/AAC that plays everywhere; best: AV1/VP9')
    parser.add_argument('--trim-start', help='Clip start: seconds or H:MM:SS')
    parser.add_argument('--trim-end', help='Clip end: seconds or H:MM:SS')
    parser.add_argument('--subs', default='', help='Subtitle languages, e.g. en,ru')
    parser.add_argument('--auto-subs', action='store_true', help='Also automatic captions')
    parser.add_argument('--subs-file', action='store_true', help='Save subtitles as .srt instead of embedding')
    parser.add_argument('--sponsorblock', default='off', choices=SPONSORBLOCK_MODES)
    parser.add_argument('--no-chapters', action='store_true')
    parser.add_argument('--no-thumbnail', action='store_true')
    parser.add_argument('--no-metadata', action='store_true')
    parser.add_argument('--insecure-ssl', action='store_true', help='Do not check SSL certificates')
    parser.add_argument('--list-formats', action='store_true')
    parser.add_argument('--capabilities', action='store_true', help='Show FFmpeg and JavaScript runtime')
    args = parser.parse_args()

    if args.capabilities:
        print(f"FFmpeg:     {find_ffmpeg() or 'missing (only single-file formats, no conversion)'}")
        print(f"JavaScript: {', '.join(js_runtimes()) or 'missing (YouTube offers fewer formats)'}")
        print(f'yt-dlp:     {yt_dlp.version.__version__}')
        return
    if not args.url:
        parser.error('URL is required unless using --capabilities')

    downloader = YouTubeDownloader(args.download_path, insecure_ssl=args.insecure_ssl)
    if args.list_formats:
        for f in downloader.list_formats(args.url):
            print(f"{f.get('format_id'):>12}  {f.get('ext', ''):5} {f.get('resolution', ''):>10}  "
                  f"{f.get('vcodec', '')[:12]:12} {f.get('acodec', '')[:10]:10} {f.get('format_note', '')}")
        return

    options = DownloadOptions(
        quality=args.quality, audio_only=args.audio_only, container=args.container,
        codec=args.codec, audio_format=args.audio_format, audio_bitrate=args.audio_bitrate,
        audio_language=args.audio_language, trim_start=parse_time(args.trim_start),
        trim_end=parse_time(args.trim_end),
        subtitles=[s for s in args.subs.split(',') if s.strip()], auto_subtitles=args.auto_subs,
        subtitle_mode='file' if args.subs_file else 'embed', sponsorblock=args.sponsorblock,
        chapters=not args.no_chapters, thumbnail=not args.no_thumbnail,
        metadata=not args.no_metadata, output_name=args.output,
    )
    path = downloader.download(args.url, options)
    if path:
        print(f'Done: {path}')
    else:
        print(f'Download failed: {downloader.last_error}')
        sys.exit(1)


if __name__ == '__main__':
    main()
