"""The yt-dlp settings YTDL asks for, checked against yt-dlp's own parser."""
from pathlib import Path

import pytest

import youtube_downloader as yd
from youtube_downloader import DownloadOptions, build_ydl_opts, cli_arguments, format_selector

FFMPEG = '/usr/bin/ffmpeg'
YT = 'https://www.youtube.com/watch?v=x'


def keys(opts):
    return [p['key'] for p in opts['postprocessors']]


@pytest.fixture(autouse=True)
def no_cookies(monkeypatch):
    monkeypatch.setattr(yd, 'cookies_file', lambda: None)


def test_video_up_to_height_compatible_mp4():
    opts = build_ydl_opts(DownloadOptions(quality='1080p'), Path('dl'), FFMPEG, YT)
    assert opts['format'].startswith('bv*[height<=1080]+ba/b[height<=1080]')
    assert opts['format_sort'] == ['res', 'hdr:sdr', 'fps', 'vcodec:h264', 'acodec:aac']
    assert opts['merge_output_format'] == 'mp4/mkv'
    assert opts['ffmpeg_location'] == FFMPEG
    assert opts['concurrent_fragment_downloads'] == yd.config.CONCURRENT_FRAGMENTS == 8
    assert {'FFmpegVideoRemuxer', 'FFmpegMetadata', 'EmbedThumbnail'} <= set(keys(opts))


def test_audio_language_is_preferred_then_any():
    sel = format_selector(DownloadOptions(quality='720p', audio_language='ru'), True)
    assert sel.split('/')[:2] == ['bv*[height<=720]+ba[language^=ru]', 'bv*[height<=720]+ba']


def test_audio_conversion_and_bitrate():
    opts = build_ydl_opts(DownloadOptions(audio_only=True, audio_format='opus', audio_bitrate='128'),
                          Path('dl'), FFMPEG, YT)
    extract = next(p for p in opts['postprocessors'] if p['key'] == 'FFmpegExtractAudio')
    assert extract['preferredcodec'] == 'opus' and extract['preferredquality'] == '128'
    assert 'merge_output_format' not in opts or not opts['merge_output_format']


def test_wav_and_webm_get_no_cover():
    wav = build_ydl_opts(DownloadOptions(audio_only=True, audio_format='wav'), Path('dl'), FFMPEG, YT)
    webm = build_ydl_opts(DownloadOptions(container='webm'), Path('dl'), FFMPEG, YT)
    assert 'EmbedThumbnail' not in keys(wav) and 'EmbedThumbnail' not in keys(webm)


def test_clip_cuts_exact_frames():
    opts = build_ydl_opts(DownloadOptions(trim_start=82, trim_end=204.5), Path('dl'), FFMPEG, YT)
    assert opts['force_keyframes_at_cuts'] is True
    metadata = next(p for p in opts['postprocessors'] if p['key'] == 'FFmpegMetadata')
    assert not metadata['add_chapters']  # the whole video's chapters don't fit a clip
    assert '--download-sections' in cli_arguments(DownloadOptions(trim_start=82, trim_end=204.5), FFMPEG)
    assert '*82-204.5' in cli_arguments(DownloadOptions(trim_start=82, trim_end=204.5), FFMPEG)


def test_subtitles_embedded_or_saved_as_srt():
    embed = build_ydl_opts(DownloadOptions(subtitles=['en', 'ru'], auto_subtitles=True), Path('dl'), FFMPEG, YT)
    assert embed['subtitleslangs'] == ['en', 'ru'] and embed['writeautomaticsub']
    embed_pp = next(p for p in embed['postprocessors'] if p['key'] == 'FFmpegEmbedSubtitle')
    assert embed_pp['already_have_subtitle'] is False  # the files are deleted once inside
    assert embed['writesubtitles']
    srt = build_ydl_opts(DownloadOptions(subtitles=['en'], subtitle_mode='file'), Path('dl'), FFMPEG, YT)
    convert = next(p for p in srt['postprocessors'] if p['key'] == 'FFmpegSubtitlesConvertor')
    assert convert['format'] == 'srt' and 'FFmpegEmbedSubtitle' not in keys(srt)


def test_sponsorblock_only_on_youtube_and_not_for_clips():
    cut = build_ydl_opts(DownloadOptions(sponsorblock='remove'), Path('dl'), FFMPEG, YT)
    assert 'SponsorBlock' in keys(cut) and 'ModifyChapters' in keys(cut)
    other = build_ydl_opts(DownloadOptions(sponsorblock='remove'), Path('dl'), FFMPEG, 'https://vk.com/video1')
    clip = build_ydl_opts(DownloadOptions(sponsorblock='mark', trim_start=1, trim_end=5), Path('dl'), FFMPEG, YT)
    assert 'SponsorBlock' not in keys(other) and 'SponsorBlock' not in keys(clip)


def test_without_ffmpeg_only_single_files():
    opts = build_ydl_opts(DownloadOptions(quality='1080p', sponsorblock='remove', trim_start=1, trim_end=3),
                          Path('dl'), None, YT)
    assert opts['format'] == 'b[height<=1080]/b'
    assert not [k for k in keys(opts) if k != 'FFmpegConcat']
    assert not opts.get('force_keyframes_at_cuts')


def test_platform_referer(monkeypatch):
    opts = build_ydl_opts(DownloadOptions(), Path('dl'), FFMPEG, 'https://dzen.ru/video/watch/1')
    assert opts['http_headers']['Referer'] == 'https://dzen.ru/'


def test_download_retries_403_then_reports(monkeypatch, tmp_path):
    calls = []

    class FakeYdl:
        def __init__(self, opts):
            pass

        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def extract_info(self, url, download):
            calls.append(url)
            raise yd.yt_dlp.utils.DownloadError('ERROR: unable to download video data: HTTP Error 403: Forbidden')

    monkeypatch.setattr(yd, 'ydl_client', FakeYdl)
    monkeypatch.setattr(yd, 'find_ffmpeg', lambda: None)
    monkeypatch.setattr(yd.time, 'sleep', lambda s: None)
    d = yd.YouTubeDownloader(str(tmp_path))
    assert d.download(YT) is None
    assert len(calls) == 3 and '403' in d.last_error


def test_subtitle_failure_falls_back_to_no_subtitles(monkeypatch, tmp_path):
    seen = []
    result = tmp_path / 'v.mp4'
    result.write_bytes(b'x')

    class FakeYdl:
        def __init__(self, opts):
            seen.append(opts.get('subtitleslangs'))

        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def extract_info(self, url, download):
            if len(seen) == 1:
                raise yd.yt_dlp.utils.DownloadError('Unable to download video subtitles for en: HTTP 429')
            return {'requested_downloads': [{'filepath': str(result)}]}

    monkeypatch.setattr(yd, 'ydl_client', FakeYdl)
    monkeypatch.setattr(yd, 'find_ffmpeg', lambda: None)
    d = yd.YouTubeDownloader(str(tmp_path))
    assert d.download(YT, DownloadOptions(subtitles=['en'])) == str(result)
    assert seen == [['en'], []] and d.notes


def test_exact_format_and_extra_audio_tracks():
    assert format_selector(DownloadOptions(format_id='137'), True) == '137+ba/137'
    assert format_selector(DownloadOptions(format_id='18', format_has_audio=True), True) == '18/b'
    o = DownloadOptions(quality='1080p', audio_language='en', extra_audio_languages=['ru', 'de'])
    assert format_selector(o, True).startswith(
        'bv[height<=1080]+ba[language^=en]+ba[language^=ru]+ba[language^=de]/'
        'bv*[height<=1080]+ba[language^=en]+ba[language^=ru]+ba[language^=de]/')
    assert build_ydl_opts(o, Path('dl'), FFMPEG, YT)['allow_multiple_audio_streams'] is True


def test_fps_limit_and_hdr():
    assert '[fps<=30]' in format_selector(DownloadOptions(quality='4k', max_fps=30), True)
    hdr = build_ydl_opts(DownloadOptions(hdr=True), Path('dl'), FFMPEG, YT)
    assert hdr['format_sort'] == ['res', 'hdr:12', 'fps']  # HDR needs VP9.2/AV1, not H.264


def test_network_options(tmp_path):
    o = DownloadOptions(cookies_browser='firefox', proxy='socks5://127.0.0.1:1080', rate_limit='2M',
                        live_from_start=True, archive=True)
    opts = build_ydl_opts(o, tmp_path, FFMPEG, YT)
    assert opts['cookiesfrombrowser'][0] == 'firefox'
    assert opts['proxy'] == 'socks5://127.0.0.1:1080'
    assert opts['ratelimit'] == 2 * 1024 * 1024
    assert opts['live_from_start'] is True
    assert opts['download_archive'] == str(tmp_path / yd.ARCHIVE_NAME)


def test_sponsorblock_categories_and_split_chapters(tmp_path):
    o = DownloadOptions(sponsorblock='remove', sponsorblock_categories=['intro', 'outro', 'bogus'],
                        split_chapters=True, output_name='Album')
    opts = build_ydl_opts(o, tmp_path, FFMPEG, YT)
    sb = next(p for p in opts['postprocessors'] if p['key'] == 'SponsorBlock')
    assert set(sb['categories']) == {'intro', 'outro'}
    assert 'FFmpegSplitChapters' in keys(opts)
    assert opts['outtmpl']['chapter'].startswith(str(tmp_path / '.chapters' / 'Album'))


def test_chapter_files_are_packed_into_a_zip(tmp_path):
    import zipfile
    folder = yd.chapter_dir(tmp_path, 'Album')
    folder.mkdir(parents=True)
    for name in ('001 Intro.mp3', '002 Song.mp3'):
        (folder / name).write_bytes(b'x')
    path = yd.pack_chapters({}, tmp_path, 'Album')
    assert path.endswith('Album - chapters.zip')
    assert zipfile.ZipFile(path).namelist() == ['001 Intro.mp3', '002 Song.mp3']
    assert not folder.exists()


def test_own_steps_go_before_tags_and_cover(tmp_path):
    opts = build_ydl_opts(DownloadOptions(audio_only=True, loudness=True), tmp_path, FFMPEG, YT)
    with yd.yt_dlp.YoutubeDL(opts) as ydl:
        yd.insert_post_processor(ydl, yd.LoudnessPP(ydl, '192'))
        names = [type(p).__name__ for p in ydl._pps['post_process']]
    assert names.index('LoudnessPP') == names.index('FFmpegExtractAudioPP') + 1
    assert names.index('LoudnessPP') < names.index('FFmpegMetadataPP') < names.index('EmbedThumbnailPP')


def test_errors_after_the_download_fail_it(monkeypatch, tmp_path):
    seen = {}

    class FakeYdl:
        def __init__(self, opts):
            seen.update(opts)

        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def extract_info(self, url, download):
            raise yd.yt_dlp.utils.DownloadError('Postprocessing: unable to obtain file audio codec with ffprobe')

    monkeypatch.setattr(yd, 'ydl_client', FakeYdl)
    d = yd.YouTubeDownloader(str(tmp_path))
    assert d.download(YT, DownloadOptions(audio_only=True)) is None
    assert seen['ignoreerrors'] is False


def test_video_link_with_a_list_stays_one_video():
    assert yd.youtube_video_link('https://youtu.be/hBqBn73oj68?list=RD6MCiaKFkhfg')
    assert yd.youtube_video_link('https://www.youtube.com/watch?v=hBqBn73oj68&list=PL1')
    assert yd.youtube_video_link('https://www.youtube.com/shorts/abcdef123')
    assert not yd.youtube_video_link('https://www.youtube.com/playlist?list=PL1')
    assert not yd.youtube_video_link('https://www.youtube.com/@jawed')
    assert not yd.youtube_video_link('https://example.com/watch?v=abc')


def test_video_info_uses_browser_sign_in_and_skips_mix(monkeypatch, tmp_path):
    seen = {}

    class FakeYdl:
        def __init__(self, opts):
            seen.update(opts)

        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def extract_info(self, url, download):
            return {'id': 'hBqBn73oj68', 'title': 'T'}

    monkeypatch.setattr(yd, 'ydl_client', FakeYdl)
    d = yd.YouTubeDownloader(str(tmp_path))
    d.get_video_info('https://youtu.be/hBqBn73oj68?list=RD6MCiaKFkhfg', playlists=True, cookies_browser='firefox')
    assert seen['cookiesfrombrowser'] == ('firefox',) and 'cookiefile' not in seen
    assert 'extract_flat' not in seen and seen['noplaylist'] is True


def test_mp4_remux_keeps_what_mp4_cannot_hold_as_mkv():
    opts = build_ydl_opts(DownloadOptions(), Path('dl'), FFMPEG, YT)
    remux = next(p for p in opts['postprocessors'] if p['key'] == 'FFmpegVideoRemuxer')
    assert remux['preferedformat'] == 'mp4>mp4/m4v>mp4/mov>mp4/webm>mp4/mkv>mkv/mkv'
