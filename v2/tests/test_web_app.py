"""Tests for the v2 web app: file access, URL checks, input validation, errors.

No network: DNS lookups and yt-dlp are replaced with fakes.
Run from the v2 folder:  python -m pytest -q
"""

import socket
import sys
import threading
from pathlib import Path

import pytest

V2_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(V2_DIR))


@pytest.fixture(scope='session')
def web(downloads_dir):
    import web_app
    assert web_app.DOWNLOADS_DIR == downloads_dir.resolve()
    return web_app


@pytest.fixture
def client(web):
    web._rate_limit_data.clear()
    return web.app.test_client()


FAKE_DNS = {
    'www.youtube.com': '142.250.74.110',
    'youtube.com': '142.250.74.110',
    'vk.com': '87.240.132.78',
    'i.ytimg.com': '142.250.74.118',
    'inward.example.com': '127.0.0.1',
    'lan.example.com': '192.168.1.10',
    'metadata.example.com': '169.254.169.254',
    'fakeip.example.com': '198.18.0.5',
    'v6local.example.com': '::1',
}


@pytest.fixture(autouse=True)
def fake_dns(monkeypatch):
    def getaddrinfo(host, port, *args, **kwargs):
        host = str(host)
        try:
            import ipaddress
            ip = ipaddress.ip_address(host)
            addr = str(ip)
        except ValueError:
            if host not in FAKE_DNS:
                raise socket.gaierror('not found')
            addr = FAKE_DNS[host]
        family = socket.AF_INET6 if ':' in addr else socket.AF_INET
        return [(family, socket.SOCK_STREAM, 6, '', (addr, port or 0))]
    monkeypatch.setattr(socket, 'getaddrinfo', getaddrinfo)


@pytest.fixture
def media(downloads_dir):
    path = downloads_dir / 'Clip One.mp4'
    path.write_bytes(b'0123456789')
    yield path
    path.unlink(missing_ok=True)


# --- URL validation (SSRF) ---------------------------------------------------

@pytest.mark.parametrize('url', [
    'https://www.youtube.com/watch?v=x',
    'https://vk.com/video1_2',
    'https://fakeip.example.com/v',  # VPN "fake IP" range stays allowed
])
def test_public_urls_are_allowed(web, url):
    assert web.validate_url(url)


@pytest.mark.parametrize('url', [
    'http://127.0.0.1/',
    'http://localhost:5005/',
    'http://inward.example.com/',
    'http://lan.example.com/',
    'http://metadata.example.com/latest/meta-data',
    'http://v6local.example.com/',
    'http://[::1]/',
    'http://169.254.169.254/',
    'http://foo.local/',
    'file:///etc/passwd',
    'ftp://www.youtube.com/',
    'https://user:pw@www.youtube.com/',
    'https://unresolvable.example.org/',
    'https://www.youtube.com:99999/',
    '',
    None,
    'https://www.youtube.com/' + 'a' * 5000,
])
def test_unsafe_urls_are_refused(web, url):
    assert not web.validate_url(url)


def test_private_urls_allowed_when_configured(web, monkeypatch):
    monkeypatch.setattr(web, 'ALLOW_PRIVATE_URLS', True)
    assert web.validate_url('http://lan.example.com/')
    # Loopback and cloud metadata stay blocked even then
    assert not web.validate_url('http://inward.example.com/')
    assert not web.validate_url('http://metadata.example.com/')


def test_host_matching_is_not_a_substring_check():
    from youtube_downloader import YouTubeDownloader, host_is
    assert host_is('https://m.vk.com/video', 'vk.com')
    assert not host_is('https://evil.example/?vk.com', 'vk.com')
    assert not host_is('https://notvk.com/', 'vk.com')
    detect = YouTubeDownloader._detect_platform
    assert detect(None, 'https://youtu.be/x') == 'youtube'
    assert detect(None, 'https://evil.example/youtube.com') == 'unknown'


# --- Files ---------------------------------------------------------------------

def test_download_by_filename(client, media):
    resp = client.get('/download_by_filename/Clip%20One.mp4')
    assert resp.status_code == 200
    assert resp.data == b'0123456789'
    assert "filename*=UTF-8''Clip%20One.mp4" in resp.headers['Content-Disposition']
    assert 'Access-Control-Allow-Origin' not in resp.headers


def test_filename_match_is_case_insensitive(client, media):
    assert client.get('/download_by_filename/clip%20one.MP4').status_code == 200


@pytest.mark.parametrize('name', [
    '../secret.txt', '..%2Fsecret.txt', '%2E%2E/secret.txt', 'Clip', 'One.mp4', '.hidden',
])
def test_no_traversal_or_partial_match(client, media, downloads_dir, name):
    (downloads_dir.parent / 'secret.txt').write_text('secret')
    resp = client.get(f'/download_by_filename/{name}')
    assert resp.status_code == 404
    assert b'secret' not in resp.data


def test_symlinks_are_not_served(web, downloads_dir, tmp_path):
    target = tmp_path / 'outside.txt'
    target.write_text('outside')
    link = downloads_dir / 'link.txt'
    try:
        link.symlink_to(target)
    except (OSError, NotImplementedError):
        pytest.skip('symlinks not available')
    try:
        assert web.find_download_file('link.txt') is None
    finally:
        link.unlink()


def test_file_by_download_id(web, client, media):
    did = '00000000-0000-0000-0000-000000000001'
    with web._state_lock:
        web.completed_downloads[did] = {'status': 'completed', 'filename': media.name,
                                        'file_path': str(media)}
    try:
        assert client.get(f'/api/download/{did}/file').data == b'0123456789'
        # A stored path outside the folder only contributes its file name
        with web._state_lock:
            web.completed_downloads[did]['file_path'] = '/etc/passwd'
            web.completed_downloads[did]['filename'] = 'passwd'
        assert client.get(f'/api/download/{did}/file').status_code == 404
    finally:
        web.completed_downloads.pop(did, None)


def test_open_file_rejects_paths_and_form_posts(web, client, media, monkeypatch):
    opened = []
    monkeypatch.setattr(web.os, 'startfile', opened.append, raising=False)
    monkeypatch.setattr(web.subprocess, 'Popen', lambda args, **kw: opened.append(args[-1]))
    assert client.post('/api/open_file', json={'file_path': str(media)}).status_code == 404
    assert client.post('/api/open_file', json={'filename': '../../Windows/win.ini'}).status_code == 404
    # text/plain (what a cross-site form can send) is not read as JSON
    resp = client.post('/api/open_file', data='{"filename": "Clip One.mp4"}', content_type='text/plain')
    assert resp.status_code == 404
    assert opened == []
    assert client.post('/api/open_file', json={'filename': 'Clip One.mp4'}).status_code == 200
    assert opened == [str(media)]


# --- Input validation ------------------------------------------------------------

@pytest.mark.parametrize('body,message', [
    ({}, 'URL is required'),
    ({'url': 'http://127.0.0.1/'}, 'Invalid or unsupported URL'),
    ({'url': 'https://www.youtube.com/watch?v=x', 'quality': '1080p; rm -rf /'}, 'Unknown quality'),
    ({'url': 'https://www.youtube.com/watch?v=x', 'trim_start': 'nan'}, 'Invalid trim time'),
    ({'url': 'https://www.youtube.com/watch?v=x', 'trim_start': -5}, 'Invalid trim time'),
    ({'url': 'https://www.youtube.com/watch?v=x', 'trim_start': 10, 'trim_end': 5},
     'Trim end must be after trim start'),
    ({'url': 'https://www.youtube.com/watch?v=x', 'audio_language': 'en"><script>'}, 'Invalid audio language'),
])
def test_download_input_validation(client, body, message):
    resp = client.post('/api/download', json=body)
    assert resp.status_code == 400
    assert resp.get_json()['error'] == message


def test_sanitize_output_name(web):
    assert web.sanitize_output_name('a/../b:c?*"') == 'a___b_c___'
    assert web.sanitize_output_name('CON.mp4') == 'CON_.mp4'
    assert web.sanitize_output_name('  ..  ') == ''
    assert web.sanitize_output_name('tab\there\x00') == 'tabhere'
    assert len(web.sanitize_output_name('x' * 500)) == 200


def test_output_template_escapes_percent(downloads_dir):
    from youtube_downloader import output_template
    assert output_template(downloads_dir, '100%(id)s').endswith('100%%(id)s.%(ext)s')


def test_format_stream_detection():
    from youtube_downloader import YouTubeDownloader
    assert YouTubeDownloader._is_format_stream('Title.f251.webm')
    assert YouTubeDownloader._is_format_stream('Title.f137.mp4')
    assert YouTubeDownloader._is_format_stream('Title.temp.mp3')
    assert not YouTubeDownloader._is_format_stream('Title.mp4')
    assert not YouTubeDownloader._is_format_stream('My f1 movie.mkv')


# --- Errors and logs -----------------------------------------------------------

def test_errors_do_not_leak_details(web):
    assert web.public_error(Exception('ERROR: [youtube] abc: Private video')) == 'This video is private.'
    assert web.public_error('ERROR: [youtube] aaaaaaaaaaa: This video is unavailable') == \
        'Video not found or no longer available.'
    assert 'proxy' in web.public_error(
        "ERROR: SocksHTTPSConnection(host='www.youtube.com', port=443): Failed to establish a new connection: "
        "[WinError 10061] No connection could be made because the target machine actively refused it")
    leaked = web.public_error(Exception(r'C:\Users\me\secret\file.py line 3: boom'))
    assert 'secret' not in leaked and 'C:' not in leaked


def test_log_safe_prevents_forged_lines(web):
    assert '\n' not in web.log_safe('a\nFAKE: admin logged in\r\n')


def test_video_info_hides_exception_text(web, client, monkeypatch):
    def boom(self, url, **kw):
        raise RuntimeError(r'Traceback: C:\Users\me\secret.py: HTTP Error 404: Not Found')
    monkeypatch.setattr(web.YouTubeDownloader, 'get_video_info', boom)
    resp = client.post('/api/video_info', json={'url': 'https://www.youtube.com/watch?v=zz404'})
    assert resp.status_code == 502
    assert resp.get_json() == {'error': 'Video not found or no longer available.'}


def test_video_info_summary_and_thumbnail_token(web, client, monkeypatch):
    info = {
        'title': '<img src=x onerror=alert(1)>', 'duration': 19, 'duration_string': '19',
        'thumbnail': 'https://i.ytimg.com/vi/x/hq.jpg',
        'formats': [
            {'height': 1080, 'vcodec': 'avc1', 'acodec': 'none'},
            {'height': 360, 'vcodec': 'avc1', 'acodec': 'mp4a', 'language': 'en', 'language_name': 'English'},
            {'vcodec': 'none', 'acodec': 'opus', 'language': 'bad lang!'},
        ],
    }
    monkeypatch.setattr(web.YouTubeDownloader, 'get_video_info', lambda self, url, **kw: info)
    data = client.post('/api/video_info', json={'url': 'https://www.youtube.com/watch?v=ok1'}).get_json()
    assert data['available_qualities'] == ['1080p', '360p']
    assert data['available_audio_languages'] == [{'code': 'en', 'name': 'English'}]
    assert data['thumbnail'].startswith('/api/thumbnail/')
    assert data['thumbnail_source'] == info['thumbnail']
    # The proxy no longer takes arbitrary URLs
    assert client.get('/api/thumbnail?url=http://127.0.0.1/').status_code == 404
    assert client.get('/api/thumbnail/0123456789abcdef').status_code == 404


def test_debug_endpoint_off_by_default(client):
    assert client.post('/api/debug_formats', json={'url': 'https://www.youtube.com/'}).status_code == 404


def test_completed_downloads_token(web, client, monkeypatch):
    monkeypatch.setenv('DOWNLOADS_API_TOKEN', 's3cret')
    assert client.get('/api/completed_downloads').status_code == 401
    assert client.get('/api/completed_downloads?token=s3cret').status_code == 401  # header only
    assert client.get('/api/completed_downloads', headers={'X-API-Token': 's3cret'}).status_code == 200


def test_rate_limit_ignores_spoofed_forwarded_for(web, client):
    for i in range(10):
        client.post('/api/download', json={}, headers={'X-Forwarded-For': f'10.0.0.{i}'})
    resp = client.post('/api/download', json={}, headers={'X-Forwarded-For': '10.0.0.99'})
    assert resp.status_code == 429


def test_security_headers(client):
    resp = client.get('/api/health')
    assert resp.headers['X-Content-Type-Options'] == 'nosniff'
    csp = resp.headers['Content-Security-Policy']
    assert "frame-ancestors 'none'" in csp
    # The page is served from /static only: no inline scripts, no CDN
    assert "script-src 'self';" in csp and 'unsafe-inline' not in csp


# --- Download flow ---------------------------------------------------------------

def test_parallel_downloads_keep_their_own_settings(web, client, downloads_dir, monkeypatch):
    seen = {}
    gate = threading.Barrier(2, timeout=10)

    def fake_download(self, url, o):
        gate.wait()  # both downloads are running at the same time
        name = o.output_name.split(' (')[0]
        seen[name] = (o.quality, o.audio_only, o.trim_start, o.audio_format)
        path = downloads_dir / f"{o.output_name}.{o.audio_format if o.audio_only else o.container}"
        path.write_bytes(b'data')
        return str(path)

    monkeypatch.setattr(web.WebDownloader, 'download', fake_download)
    monkeypatch.setattr(web, 'find_ffmpeg', lambda: 'ffmpeg')
    a = client.post('/api/download', json={'url': 'https://www.youtube.com/watch?v=a', 'quality': '720p',
                                           'output_name': 'First', 'trim_start': 5, 'trim_end': 9,
                                           'container': 'mkv'}).get_json()['download_id']
    b = client.post('/api/download', json={'url': 'https://www.youtube.com/watch?v=b', 'audio_only': True,
                                           'audio_format': 'flac', 'output_name': 'Second'}).get_json()['download_id']
    for did in (a, b):
        for _ in range(100):
            state = client.get(f'/api/progress/{did}').get_json()
            if state['status'] in ('completed', 'error'):
                break
            threading.Event().wait(0.05)
        assert state['status'] == 'completed', state
    assert seen == {'First': ('720p', False, 5.0, 'mp3'), 'Second': ('best', True, None, 'flac')}
    assert client.get(f'/api/progress/{a}').get_json()['filename'] == 'First (5s-9s).mkv'
    assert client.get(f'/api/progress/{b}').get_json()['filename'] == 'Second.flac'
    assert 'file_path' not in client.get(f'/api/progress/{a}').get_json()


def test_cancel_download(web, client, monkeypatch):
    started = threading.Event()

    def slow_download(self, url, options):
        started.set()
        assert self.cancel_event.wait(10)
        return None

    monkeypatch.setattr(web.WebDownloader, 'download', slow_download)
    monkeypatch.setattr(web, 'find_ffmpeg', lambda: 'ffmpeg')
    did = client.post('/api/download', json={'url': 'https://www.youtube.com/watch?v=c'}).get_json()['download_id']
    assert started.wait(5)
    assert client.post('/api/cancel_download', json={'download_id': did}).get_json() == {'status': 'cancelling'}
    for _ in range(100):
        state = client.get(f'/api/progress/{did}').get_json()
        if state['status'] == 'cancelled':
            break
        threading.Event().wait(0.05)
    assert state['status'] == 'cancelled'
    assert client.post('/api/cancel_download', json={'download_id': did}).status_code == 404


def test_page_loads_only_local_assets(client):
    html = client.get('/').get_data(as_text=True)
    assert '/static/app.js' in html and '/static/vendor/motion.js' in html
    assert 'https://' not in html.split('<body>')[0]  # no CDN in <head>
    assert '<script>' not in html and 'onclick=' not in html
    for path in ('/static/app.js', '/static/app.css', '/static/vendor/motion.js',
                 '/static/fonts/onest-latin-wght-normal.woff2'):
        assert client.get(path).status_code == 200, path


def test_video_and_mp3_of_one_title_are_not_mixed_up(web, downloads_dir):
    """Regression: a video download picked up the MP3 of the same title."""
    (downloads_dir / 'Same Title.mp3').write_bytes(b'audio')
    (downloads_dir / 'Same Title.mkv').write_bytes(b'video')
    try:
        assert web._find_by_stem('Same Title', audio_only=True).endswith('.mp3')
        assert web._find_by_stem('Same Title', audio_only=False).endswith('.mkv')
    finally:
        for name in ('Same Title.mp3', 'Same Title.mkv'):
            (downloads_dir / name).unlink()


def test_running_downloads_never_share_a_file_name(web):
    first = web._reserve_output_name('id-1', 'Song')
    second = web._reserve_output_name('id-2', 'song')
    try:
        assert first == 'Song' and second == 'song (2)'
        web.finish_download('id-1')  # unknown id: only releases the name
        assert web._reserve_output_name('id-3', 'Song') == 'Song'
    finally:
        for key in ('id-1', 'id-2', 'id-3'):
            web._reserved_names.pop(key, None)


@pytest.mark.parametrize('seconds, label', [(5, '5s'), (82, '1m22s'), (204, '3m24s'), (3723, '1h02m03s')])
def test_clip_label_is_file_name_safe(web, seconds, label):
    assert web._clip_label(seconds) == label


def test_a_403_is_explained_in_the_browser(web):
    message = web.public_error('ERROR: unable to download video data: HTTP Error 403: Forbidden')
    assert '403' in message and 'yt-dlp' in message


def test_failed_mp3_leaves_no_cover_behind(web, downloads_dir):
    cover = downloads_dir / 'Lost Song.webp'
    cover.write_bytes(b'img')
    web._remove_leftover_thumbnails('Lost Song')
    assert not cover.exists()


@pytest.mark.parametrize('body', [
    {'container': 'avi'}, {'codec': 'h266'}, {'audio_format': 'wma'}, {'audio_bitrate': '999'},
    {'subtitle_mode': 'overlay'}, {'sponsorblock': 'all'}, {'subtitles': 'en'},
    {'subtitles': ['en; rm -rf']}, {'subtitles': ['a'] * 9},
])
def test_download_rejects_unknown_options(client, body):
    resp = client.post('/api/download', json={'url': 'https://www.youtube.com/watch?v=x', **body})
    assert resp.status_code == 400


def test_video_info_lists_subtitles_and_tools(web, client, monkeypatch):
    info = {
        'title': 'T', 'webpage_url': 'https://www.youtube.com/watch?v=s1', 'formats': [],
        'chapters': [{'start_time': 0}, {'start_time': 60}],
        'subtitles': {'ru': [{'name': 'Russian'}], 'live_chat': [{}], 'en': [{'name': 'English'}]},
        'automatic_captions': {'de-orig': [{'name': 'German (Original)'}], 'en': [{'name': 'English'}],
                               'fr': [{'name': 'French'}]},
    }
    monkeypatch.setattr(web.YouTubeDownloader, 'get_video_info', lambda self, url, **kw: info)
    monkeypatch.setattr(web, 'find_ffmpeg', lambda: 'ffmpeg')
    data = client.post('/api/video_info', json={'url': 'https://www.youtube.com/watch?v=s1'}).get_json()
    assert data['subtitles'] == [{'code': 'en', 'name': 'English'}, {'code': 'ru', 'name': 'Russian'}]
    assert data['auto_subtitles'] == [{'code': 'de-orig', 'name': 'German'}, {'code': 'en', 'name': 'English'}]
    assert data['chapters'] == 2 and data['sponsorblock'] is True and data['ffmpeg'] is True


def test_playlist_is_listed_with_its_videos(web, client, monkeypatch):
    info = {
        '_type': 'playlist', 'title': 'Mix', 'webpage_url': 'https://www.youtube.com/playlist?list=PL1',
        'entries': [{'id': 'aaa', 'url': 'aaa', 'title': 'One', 'duration': 61},
                    {'id': 'bbb', 'url': 'https://www.youtube.com/watch?v=bbb', 'title': 'Two'},
                    {'url': 'javascript:alert(1)'}],
    }
    monkeypatch.setattr(web.YouTubeDownloader, 'get_video_info', lambda self, url, **kw: info)
    data = client.post('/api/video_info', json={'url': 'https://www.youtube.com/playlist?list=PL1'}).get_json()
    assert data['playlist'] is True and data['title'] == 'Mix'
    assert [e['url'] for e in data['entries']] == ['https://www.youtube.com/watch?v=aaa',
                                                   'https://www.youtube.com/watch?v=bbb']
    assert data['entries'][0]['duration_seconds'] == 61
    assert data['local'] is True  # the test client counts as this computer


def test_batch_download_queues_every_video(web, client, downloads_dir, monkeypatch):
    names = []

    def fake_download(self, url, o):
        names.append(o.output_name)
        assert o.trim_start is None and o.audio_format == 'opus'
        path = downloads_dir / f'{o.output_name}.opus'
        path.write_bytes(b'x')
        return str(path)

    monkeypatch.setattr(web.WebDownloader, 'download', fake_download)
    resp = client.post('/api/download_batch', json={
        'items': [{'url': 'https://www.youtube.com/watch?v=a1', 'title': 'Track A'},
                  {'url': 'https://www.youtube.com/watch?v=a2', 'title': 'Track B'}],
        'audio_only': True, 'audio_format': 'opus', 'trim_start': 3})
    ids = resp.get_json()['download_ids']
    for did in ids:
        for _ in range(100):
            if client.get(f'/api/progress/{did}').get_json()['status'] in ('completed', 'error'):
                break
            threading.Event().wait(0.05)
        assert client.get(f'/api/progress/{did}').get_json()['status'] == 'completed'
    assert sorted(names) == ['Track A', 'Track B']


def test_batch_refuses_private_addresses(client):
    resp = client.post('/api/download_batch', json={'items': [{'url': 'http://127.0.0.1/x'}]})
    assert resp.status_code == 400


def test_network_settings_only_from_this_computer(web):
    with web.app.test_request_context(environ_base={'REMOTE_ADDR': '192.168.1.20'}):
        options, notices = web.parse_download_options(
            {'cookies_browser': 'firefox', 'proxy': 'socks5://127.0.0.1:1080', 'rate_limit': '2M'},
            web.is_local_request())
    assert options.cookies_browser is None and options.proxy is None and options.rate_limit == ''
    assert any('only on the computer' in n for n in notices)
    with web.app.test_request_context():
        options, _ = web.parse_download_options(
            {'cookies_browser': 'firefox', 'proxy': 'socks5://127.0.0.1:1080'}, True)
    assert options.cookies_browser == 'firefox' and options.proxy == 'socks5://127.0.0.1:1080'


@pytest.mark.parametrize('body', [
    {'proxy': 'ftp://x'}, {'proxy': 'http://a b'}, {'format_id': '137+251'}, {'format_id': 'bv*[height>1]'},
    {'max_fps': 45}, {'cookies_browser': 'netscape'}, {'sponsorblock_categories': ['ads']},
    {'rate_limit': '99G'}, {'extra_audio_languages': ['x!']},
])
def test_new_options_are_checked(client, body):
    resp = client.post('/api/download', json={'url': 'https://www.youtube.com/watch?v=x', **body})
    assert resp.status_code == 400


def test_bot_check_offers_browser_sign_in(web, client, monkeypatch):
    seen = []

    def fake_info(self, url, **kw):
        seen.append(kw.get('cookies_browser'))
        raise RuntimeError("ERROR: [youtube] x: Sign in to confirm you’re not a bot. Use --cookies-from-browser")

    monkeypatch.setattr(web.YouTubeDownloader, 'get_video_info', fake_info)
    url = 'https://www.youtube.com/watch?v=botcheck01'
    resp = client.post('/api/video_info', json={'url': url, 'cookies_browser': 'firefox'})
    data = resp.get_json()
    assert resp.status_code == 502 and data['signin'] is True and data['local'] is True
    assert data['cookies_browser'] == 'firefox' and 'not a bot' in data['error']
    # A phone on the network can't use this computer's browser sign-in
    remote = client.post('/api/video_info', json={'url': url, 'cookies_browser': 'firefox'},
                         environ_base={'REMOTE_ADDR': '192.168.1.20'}).get_json()
    assert remote['local'] is False
    client.post('/api/video_info', json={'url': url, 'cookies_browser': 'netscape'})
    assert seen == ['firefox', None, None]
