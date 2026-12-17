"""Every page language has every text the page and the server can show."""
import json
import re
from pathlib import Path

import pytest

import web_app
import youtube_downloader

LOCALES = Path(__file__).resolve().parent.parent / 'static' / 'locales'
SOURCES = [Path(web_app.__file__), Path(youtube_downloader.__file__)]

# Fixed messages the server sends besides _ERROR_HINTS and STAGES (each must
# still be in the server code, so this list can't drift from it)
OTHER_SERVER_MESSAGES = [
    'Something went wrong. Check the server log for details.',
    'Could not get video information.',
    'Could not get video information. Check the link and try again.',
    'This playlist has no videos YTDL can download.',
    'Could not read video information.',
    'The site took too long to respond. Please try again.',
    'Download failed.',
    'Too many requests. Please wait a moment.',
    'URL is required',
    'Invalid or unsupported URL',
    'No videos chosen',
    'Invalid or unsupported URL in the list',
    'Unknown or finished download',
    'Download not found',
    'File not found or no longer available',
    'File not found in the downloads folder',
    'Could not open the file on this computer',
    'Proxy must look like socks5://127.0.0.1:1080 or http://host:port',
    'Trim end must be after trim start',
    'Browser cookies, proxy and speed limit work only on the computer running YTDL.',
    'SSL verification disabled for this download.',
    'FFmpeg is missing, so the file is the best single file the site offers '
    '(often 720p or less) and is not converted, cut or tagged.',
    'The video has no chapters, so it was saved whole.',
    'Subtitles were not available, so the file has none.',
    'SponsorBlock did not answer, so nothing was cut.',
]


def server_messages():
    messages = [m for _, m in web_app._ERROR_HINTS]
    messages += sorted(set(youtube_downloader.STAGES.values()))
    messages += ['Downloading video', 'Downloading audio']
    return messages + OTHER_SERVER_MESSAGES


def flatten(node, prefix=''):
    out = {}
    for key, value in node.items():
        path = f'{prefix}{key}'
        if isinstance(value, dict):
            out.update(flatten(value, f'{path}.'))
        else:
            out[path] = value
    return out


def placeholders(text):
    return set(re.findall(r'\{\{\s*(\w+)\s*\}\}', text))


def plural_base(key):
    return re.sub(r'_(zero|one|two|few|many|other)$', '', key)


EN = flatten({k: v for k, v in json.loads((LOCALES / 'en.json').read_text('utf-8')).items()})
CODES = sorted(p.stem for p in LOCALES.glob('*.json'))


def test_every_v3_language_is_here():
    assert CODES == sorted([
        'en', 'ar', 'cs', 'de', 'es', 'fa', 'fr', 'hi', 'id', 'it', 'ja', 'ko', 'nl', 'pl',
        'pt-BR', 'ru', 'th', 'tr', 'uk', 'vi', 'zh-CN', 'zh-TW'])


def test_other_server_messages_are_real():
    code = ''.join(p.read_text('utf-8') for p in SOURCES)
    flat = re.sub(r"'\s*\n\s*'", '', code)  # join implicitly concatenated strings
    for message in OTHER_SERVER_MESSAGES:
        assert message in flat, message


def test_page_keys_exist_in_english():
    used = set()
    js = (LOCALES.parent / 'app.js').read_text('utf-8')
    used |= set(re.findall(r'\bt\("([a-zA-Z.]+)"', js))
    html = (LOCALES.parent.parent / 'templates' / 'index.html').read_text('utf-8')
    for attr in re.findall(r'data-i18n(?:-attr)?="([^"]+)"', html):
        used |= {part.split(':')[-1] for part in attr.split(';')}
    used |= {f'steps.{k}' for k in ('read', 'choose', 'save')}
    used |= {f'sponsor.{k}' for k in ('sponsor', 'selfpromo', 'interaction', 'intro', 'outro',
                                       'preview', 'filler', 'music_offtopic')}
    used |= {'playlist.videos', 'playlist.videosMore', 'app.title'}
    bases = {plural_base(k) for k in EN}
    assert not sorted(k for k in used if k not in bases)


@pytest.mark.parametrize('code', [c for c in CODES if c != 'en'])
def test_language_is_complete(code):
    data = json.loads((LOCALES / f'{code}.json').read_text('utf-8'))
    server = data.pop('server', {})
    flat = flatten(data)
    have = {plural_base(k) for k in flat}
    missing = sorted({plural_base(k) for k in EN} - have)
    assert not missing, missing
    for key, text in flat.items():
        base = plural_base(key)
        english = [v for k, v in EN.items() if plural_base(k) == base]
        assert english, f'{key} is not an English key'
        allowed = set().union(*(placeholders(v) for v in english)) | {'count'}
        assert placeholders(text) <= allowed, key
        assert text.strip(), key
    absent = [m for m in server_messages() if m not in server]
    assert not absent, absent
    assert all(isinstance(v, str) and v.strip() for v in server.values())
