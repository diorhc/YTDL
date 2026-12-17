<div align="center">

# YTDL v2

**A video downloader you open in a browser. Runs on Windows, Linux, macOS and Android (Termux) without installation.**

[← Back to YTDL](../README.md)

</div>

---

## Install

Download the archive from [**Releases**](https://github.com/diorhc/YTDL/releases): look for the newest release whose name starts with **v2**. The archive has no top folder, so unpack it into a folder of its own.

### Windows

1. Download `YTDL-v2-windows.zip` and unpack it into a new folder, e.g. `C:\YTDL`.
2. Run `launcher.bat`. The first start takes a few minutes: it downloads a private Python, the packages and FFmpeg into that folder. Nothing is installed into Windows.
3. In the control panel press `s` (**Start web interface**). The browser opens [localhost:5005](http://localhost:5005).

### Linux and macOS

```bash
mkdir ~/YTDL && tar -xzf YTDL-v2-unix.tar.gz -C ~/YTDL
cd ~/YTDL
./launcher.sh
```

Like on Windows, the first start downloads a private Python, the packages and FFmpeg into that folder (a few minutes, no `sudo`, nothing installed into the system). Each download is checked against its SHA-256. Works on Linux x86-64 and ARM64 with glibc, and on Intel and Apple Silicon Macs; you only need `curl` or `wget`.

On other systems (Alpine and other musl-based distros, 32-bit) the launcher uses the system's Python 3.9+ instead, and you install FFmpeg yourself:

| System | Command |
| --- | --- |
| Debian, Ubuntu | `sudo apt install python3 python3-venv ffmpeg` |
| Fedora | `sudo dnf install python3 ffmpeg` |
| Alpine | `sudo apk add python3 ffmpeg` |

### Android (Termux)

1. Install [**Termux from F-Droid**](https://f-droid.org/packages/com.termux/). The Google Play version is outdated and doesn't work.
2. In Termux:

```bash
pkg update -y && pkg upgrade -y
pkg install -y wget
mkdir ~/YTDL && cd ~/YTDL
wget https://github.com/diorhc/YTDL/releases/download/v2.2.0/YTDL-v2-unix.tar.gz
tar -xzf YTDL-v2-unix.tar.gz
bash launcher_termux.sh
```

The launcher installs Python, FFmpeg and Node.js with `pkg` (Node.js is what YouTube needs on Android), then asks once for storage access. Downloads go to the phone's **Download/YTDL** folder, where the gallery and file manager see them.

Don't upgrade pip with `pip install --upgrade pip` in Termux: it breaks Termux's Python. Use `pkg upgrade python-pip`.

## Control panel

The launchers open a control panel in the terminal:

| Key | Action |
| --- | --- |
| `s` | Start or stop the web interface; its log shows in the same window |
| `o` | Open it in the browser |
| `p` | Phone access: open it to your Wi-Fi and show the address and a QR code |
| `u` | Update yt-dlp |
| `r` | Install or repair packages |
| `f` | Install FFmpeg (Windows, Linux, macOS) |
| `q` | Quit |

Start the panel with `--plain` for a simple text menu.

## Using it

Paste a link and press a quality or an audio format: the download starts at once. The line under the link shows which site was recognised and how the file will be saved. Finished files are in the `downloads` folder (Download/YTDL on Android), and the browser can save a copy too.

**Format and extras** under the buttons offers everything yt-dlp and FFmpeg can do. Your choices are remembered.

| Option | What it does |
| --- | --- |
| Video file | MP4, MKV or WebM |
| Video codec | **Plays everywhere**: H.264 + AAC. **Best quality**: AV1/VP9, sharper at the same size |
| Frame rate, HDR | Limit to 60 or 30 fps; keep HDR when the video has it |
| Exact format | A specific format from yt-dlp's list instead of the quality buttons |
| Audio | MP3, M4A, Opus, FLAC, WAV at 320/192/128 kbit/s; loudness levelling (EBU R128) |
| Audio tracks | Pick the language, or put several languages into one file |
| Subtitles | Chosen languages and YouTube's automatic ones: inside the video, as `.srt`, or burned into the picture |
| SponsorBlock | Cut out or mark as chapters the categories you choose (YouTube) |
| Add and keep | Chapters, cover and tags; one file per chapter (ZIP); skip videos you already have |

Also: download only a part (**Trim**, exact frames), record a live stream from the start, history, progress by stage.

**Playlists and channels.** A playlist or channel link lists up to 500 videos to tick. They download through a queue, 3 at a time.

**Settings** (the sliders button at the top): interface language (22 languages), **sign in with a browser** (its cookies, for "not a bot" checks, age-restricted and members-only videos), proxy and speed limit. They can only be changed on the computer that runs YTDL, not from a phone.

Sites that block scripts (Cloudflare, HTTP 403) are retried automatically as a real Chrome browser.

## Command line

```bash
python youtube_downloader.py "https://youtu.be/VIDEO_ID"                        # best quality
python youtube_downloader.py URL -q 1080p --container mkv --codec best
python youtube_downloader.py URL --audio-only --audio-format opus --audio-bitrate 128
python youtube_downloader.py URL --trim-start 1:30 --trim-end 5:45
python youtube_downloader.py URL --subs en --auto-subs --sponsorblock remove
python youtube_downloader.py URL --list-formats
python youtube_downloader.py --capabilities                                     # FFmpeg, JavaScript engine, yt-dlp version
```

Use the Python the launcher prepared: `python_embedded\python.exe` on Windows, `python_embedded/bin/python3` on Linux and macOS, `python` on Termux.

| Option | Meaning |
| --- | --- |
| `-q`, `--quality` | `best`, `4k`, `1440p`, `1080p`, `720p`, `480p`, `360p`, `240p`, `144p` |
| `-o`, `--output` | File name without extension |
| `-d`, `--download-path` | Download folder |
| `--container` | `mp4` (default), `mkv`, `webm` |
| `--codec` | `compatible` (H.264/AAC) or `best` (AV1/VP9) |
| `--audio-only`, `--audio-format`, `--audio-bitrate` | Audio only: `mp3`, `m4a`, `opus`, `flac`, `wav`; `320`, `192`, `128` |
| `--audio-language` | Audio track language (`en`, `ru`) |
| `--trim-start`, `--trim-end` | A part of the video: seconds or `H:MM:SS` |
| `--subs`, `--auto-subs`, `--subs-file` | Subtitle languages, automatic subtitles, a `.srt` file instead of embedding |
| `--sponsorblock` | `off`, `remove`, `mark` |
| `--no-chapters`, `--no-thumbnail`, `--no-metadata` | Don't add chapters, cover or tags |
| `--insecure-ssl` | Don't check SSL certificates |

## Configuration

Environment variables, all optional:

| Variable | Default | Meaning |
| --- | --- | --- |
| `FLASK_HOST` | `127.0.0.1` | Address to listen on. `0.0.0.0` opens it to your network (the panel's `p` does this for you) |
| `FLASK_PORT` | `5005` | Port |
| `DOWNLOAD_PATH` | `downloads` | Download folder |
| `DEFAULT_QUALITY` | `best` | Default quality |
| `MAX_PARALLEL_DOWNLOADS` | `3` | Downloads at once |
| `CONCURRENT_FRAGMENTS` | `8` | DASH/HLS fragments downloaded at once (1–32) |
| `INSECURE_SSL` | `false` | Don't check SSL certificates |
| `ALLOW_PRIVATE_URLS` | `false` | Allow links to addresses in your local network (10.x, 192.168.x) |
| `TRUST_PROXY` | `false` | Trust `X-Forwarded-For`, only behind your own reverse proxy |
| `USE_WAITRESS` | `0` | `1` serves with Waitress instead of Flask's server (the panel always does) |
| `FLASK_SECRET_KEY` | random | Flask secret key |
| `DEBUG_MODE` | `false` | Debug mode |

## Troubleshooting

| Problem | What to do |
| --- | --- |
| Downloads fail or YouTube shows few qualities | Update yt-dlp: `u` in the panel |
| "Sign in to confirm you're not a bot", age-restricted video | Settings → sign in with your browser |
| Only 360p, no sound, trimming doesn't work | FFmpeg is missing: `f` in the panel (Termux: `pkg install ffmpeg`) |
| `ModuleNotFoundError` | `r` in the panel (install or repair packages) |
| The web interface doesn't start | Port 5005 is busy: set `FLASK_PORT` |
| SSL certificate errors | Start with `INSECURE_SSL=true` (only on a network you trust) |
| `Permission denied` on Linux or macOS | `chmod +x launcher.sh` |
| `Could not create a virtual environment` | `sudo apt install python3-venv` |

## Security

The server listens only on `127.0.0.1` unless you open it to the network. Files are served only from the downloads folder, links to local and private addresses are refused, and error details never reach the browser. See [SECURITY.md](SECURITY.md).

## Development

```bash
pip install -r requirements-dev.txt pyflakes
python -m pytest -q
python -m pyflakes web_app.py youtube_downloader.py config.py tui.py tests
```

| File | What it is |
| --- | --- |
| `youtube_downloader.py` | Download engine (yt-dlp, FFmpeg) and the command line |
| `web_app.py` | Flask web server and API |
| `config.py` | Settings from environment variables |
| `tui.py` | Terminal control panel (Textual) |
| `templates/`, `static/` | Web interface: HTML, CSS, JS, Onest font, Motion; nothing loads from other sites |
| `launcher.bat`, `launcher.sh`, `launcher_termux.sh` | Launchers |
| `tests/` | Tests |

Releases are built by GitHub Actions when a `v2.*` tag is pushed (`.github/workflows/release-v2.yml`).
