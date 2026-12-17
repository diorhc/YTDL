#!/usr/bin/env python3
"""YTDL control panel for the terminal.

Starts and stops the web interface, shows its log and what is installed, and
updates yt-dlp. The launchers (launcher.bat / launcher.sh) only prepare Python
and then run this file.

Uses Textual when it is installed; otherwise a plain numbered menu does the same.
"""

from __future__ import annotations

import hashlib
import importlib.metadata
import os
import platform
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import urllib.request
import webbrowser
import zipfile
from pathlib import Path
from typing import Callable, List, Optional

BASE_DIR = Path(__file__).resolve().parent
IS_WINDOWS = os.name == "nt"
IS_TERMUX = "com.termux" in os.environ.get("PREFIX", "")
EMBEDDED_BIN = BASE_DIR / "python_embedded" / "bin"
# FFmpeg builds, each checked against the SHA-256 its builder publishes
FFMPEG_ZIP_URL = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip"
FFMPEG_LINUX_RELEASE = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/"
FFMPEG_MAC_URL = "https://ffmpeg.martin-riedl.de/redirect/latest/macos/{arch}/release/{tool}.zip"
ANSI_RE = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")

Log = Callable[[str], None]


# ---------------------------------------------------------------------------
# What is installed
# ---------------------------------------------------------------------------

def app_version() -> str:
    try:
        text = (BASE_DIR / "config.py").read_text(encoding="utf-8")
        match = re.search(r"APP_VERSION\s*=\s*['\"]([^'\"]+)", text)
        return match.group(1) if match else ""
    except OSError:
        return ""


def default_port() -> int:
    try:
        return int(os.environ.get("FLASK_PORT", "5005"))
    except ValueError:
        return 5005


def package_version(name: str) -> Optional[str]:
    try:
        return importlib.metadata.version(name)
    except importlib.metadata.PackageNotFoundError:
        return None


def ffmpeg_path() -> Optional[str]:
    """FFmpeg the downloader will use: the copy in this folder, else PATH."""
    bundled = EMBEDDED_BIN / ("ffmpeg.exe" if IS_WINDOWS else "ffmpeg")
    if bundled.is_file():
        return str(bundled)
    return shutil.which("ffmpeg")


def ffmpeg_version(path: Optional[str]) -> Optional[str]:
    if not path:
        return None
    try:
        out = subprocess.run([path, "-version"], capture_output=True, text=True,
                             encoding="utf-8", errors="replace", timeout=10).stdout
    except (OSError, subprocess.SubprocessError):
        return None
    match = re.search(r"ffmpeg version n?(\d+(?:\.\d+)*)", out)
    return match.group(1) if match else "installed"


def lan_address() -> Optional[str]:
    """This computer's address on the local network (no packets are sent)."""
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 9))  # TEST-NET: connect() on UDP only picks a route
            ip = s.getsockname()[0]
    except OSError:
        return None
    return None if ip.startswith("127.") else ip


def qr_cells(url: str) -> Optional[List[List[tuple]]]:
    """QR code of url as terminal rows: each cell is (top_dark, bottom_dark),
    drawn with one half-block character, so 2 modules fit in one line.
    None when segno is not installed."""
    try:
        import segno
    except ImportError:
        return None
    rows = [list(r) for r in segno.make(url, error="l").matrix_iter(scale=1, border=2)]
    if len(rows) % 2:
        rows.append([0] * len(rows[0]))
    return [[(bool(a), bool(b)) for a, b in zip(rows[i], rows[i + 1])]
            for i in range(0, len(rows), 2)]


def qr_ansi(url: str) -> Optional[str]:
    """QR code for a plain terminal, black on white whatever the terminal theme."""
    cells = qr_cells(url)
    if cells is None:
        return None
    lines = []
    for row in cells:
        line = "".join(f"\x1b[{30 if top else 97};{40 if bottom else 107}m▀" for top, bottom in row)
        lines.append("  " + line + "\x1b[0m")
    return "\n".join(lines)


def port_in_use(port: int) -> bool:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.settimeout(0.3)
        return s.connect_ex(("127.0.0.1", port)) == 0


def server_answers(port: int) -> bool:
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/api/health", timeout=1) as r:
            return r.status == 200
    except OSError:
        return False


def clean_line(line: str) -> str:
    return ANSI_RE.sub("", line).rstrip()


# ---------------------------------------------------------------------------
# Actions
# ---------------------------------------------------------------------------

def free_port(start: int, tries: int = 20) -> int:
    """First port from start on that nothing listens on (start itself if free)."""
    for port in range(start, start + tries):
        if not port_in_use(port):
            return port
    return start


def _tie_to_this_process(proc: subprocess.Popen):
    """Windows: the child dies with this process, even when the window is closed.

    Without this, closing the terminal with X left the web server running in
    the background and holding the port. Returns the job handle (keep it alive).
    """
    if not IS_WINDOWS:
        return None  # closing a Unix terminal sends SIGHUP to the whole group
    try:
        import ctypes
        from ctypes import wintypes

        class IoCounters(ctypes.Structure):
            _fields_ = [(n, ctypes.c_ulonglong) for n in (
                "r_ops", "w_ops", "o_ops", "r_bytes", "w_bytes", "o_bytes")]

        class BasicLimits(ctypes.Structure):
            _fields_ = [("per_process_time", ctypes.c_int64), ("per_job_time", ctypes.c_int64),
                        ("flags", wintypes.DWORD), ("min_ws", ctypes.c_size_t),
                        ("max_ws", ctypes.c_size_t), ("active_limit", wintypes.DWORD),
                        ("affinity", ctypes.c_size_t), ("priority", wintypes.DWORD),
                        ("scheduling", wintypes.DWORD)]

        class ExtendedLimits(ctypes.Structure):
            _fields_ = [("basic", BasicLimits), ("io", IoCounters),
                        ("process_memory", ctypes.c_size_t), ("job_memory", ctypes.c_size_t),
                        ("peak_process_memory", ctypes.c_size_t), ("peak_job_memory", ctypes.c_size_t)]

        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.CreateJobObjectW.restype = wintypes.HANDLE
        job = kernel32.CreateJobObjectW(None, None)
        if not job:
            return None
        limits = ExtendedLimits()
        limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        kernel32.SetInformationJobObject(wintypes.HANDLE(job), 9, ctypes.byref(limits),
                                         ctypes.sizeof(limits))
        kernel32.AssignProcessToJobObject(wintypes.HANDLE(job), wintypes.HANDLE(int(proc._handle)))
        return job
    except (OSError, AttributeError, ValueError):
        return None


class Server:
    """The web interface as a child process, with its output sent to a callback."""

    def __init__(self, on_line: Log, on_exit: Callable[[int, bool], None]):
        self.on_line = on_line
        self.on_exit = on_exit
        self.proc: Optional[subprocess.Popen] = None
        self.job = None
        self.port = default_port()
        self.lan = False

    @property
    def running(self) -> bool:
        return self.proc is not None and self.proc.poll() is None

    def urls(self) -> List[str]:
        urls = [f"http://localhost:{self.port}"]
        if self.lan:
            ip = lan_address()
            if ip:
                urls.append(f"http://{ip}:{self.port}")
        return urls

    def start(self) -> None:
        if self.running:
            return
        env = dict(os.environ)
        env.update({
            "FLASK_HOST": "0.0.0.0" if self.lan else "127.0.0.1",
            "FLASK_PORT": str(self.port),
            "USE_WAITRESS": "1",
            "YTDL_TUI": "1",
            "PYTHONIOENCODING": "utf-8",
            "PYTHONUNBUFFERED": "1",
        })
        flags = subprocess.CREATE_NO_WINDOW if IS_WINDOWS else 0
        self.proc = subprocess.Popen(
            [sys.executable, "-u", str(BASE_DIR / "web_app.py")],
            cwd=str(BASE_DIR), env=env, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, encoding="utf-8", errors="replace", creationflags=flags,
        )
        self.job = _tie_to_this_process(self.proc)
        threading.Thread(target=self._pump, args=(self.proc,), daemon=True).start()

    def _pump(self, proc: subprocess.Popen) -> None:
        assert proc.stdout is not None
        for line in proc.stdout:
            text = clean_line(line)
            if text:
                self.on_line(text)
        code = proc.wait()
        # stop() clears self.proc first, so a different value means it was asked to stop
        self.on_exit(code, proc is not self.proc)

    def stop(self) -> None:
        proc, self.proc = self.proc, None
        if proc is None or proc.poll() is not None:
            return
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()


def run_command(args: List[str], log: Log) -> int:
    """Runs a command (pip and the like) and sends its output to log."""
    log("$ " + " ".join(args))
    flags = subprocess.CREATE_NO_WINDOW if IS_WINDOWS else 0
    try:
        proc = subprocess.Popen(args, cwd=str(BASE_DIR), stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                encoding="utf-8", errors="replace", creationflags=flags)
    except OSError as e:
        log(f"Could not start: {e}")
        return 1
    assert proc.stdout is not None
    for line in proc.stdout:
        text = clean_line(line)
        if text:
            log(text)
    return proc.wait()


def pip(*args: str) -> List[str]:
    return [sys.executable, "-m", "pip", *args, "--disable-pip-version-check"]


def update_ytdlp(log: Log) -> bool:
    # The extras: yt-dlp-ejs (YouTube's scripts) and curl_cffi (browser impersonation)
    extras = "yt-dlp[default]" if IS_TERMUX else "yt-dlp[default,curl-cffi]"
    ok = run_command(pip("install", "--upgrade", extras), log) == 0
    log(f"yt-dlp {package_version('yt-dlp') or '?'}" if ok else "Update failed. Check your internet connection.")
    return ok


def install_requirements(log: Log) -> bool:
    ok = run_command(pip("install", "-r", str(BASE_DIR / "requirements.txt")), log) == 0
    log("Packages are installed." if ok else "Some packages failed to install. See the messages above.")
    install_js_runtime(log)
    return ok


def js_runtime() -> Optional[str]:
    """"deno 2.9.9", "node v22" or None: what yt-dlp can run YouTube's scripts with."""
    deno = None
    try:
        from deno import find_deno_bin  # pip package "deno"
        deno = find_deno_bin()
    except Exception:
        deno = shutil.which("deno")
    if deno and os.path.isfile(deno):
        return f"deno {package_version('deno') or ''}".strip()
    if shutil.which("node"):
        return "node"
    return None


def install_js_runtime(log: Log) -> bool:
    """Deno for yt-dlp. Without it YouTube lists fewer formats and refuses more often."""
    if IS_TERMUX:
        if not shutil.which("node"):
            log("For YouTube, also run: pkg install nodejs")
        return bool(shutil.which("node"))
    log("Installing Deno for YouTube (about 40 MB)…")
    ok = run_command(pip("install", "--upgrade", "deno"), log) == 0
    log("Deno is installed." if ok else "Deno could not be installed; YouTube may offer fewer formats.")
    return ok


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def ffmpeg_platform() -> Optional[str]:
    """Which FFmpeg build this system can download, or None (Termux, 32-bit, musl)."""
    if IS_TERMUX:
        return None
    if IS_WINDOWS:
        return "windows"
    machine = platform.machine().lower()
    if sys.platform == "darwin":
        return {"arm64": "macos-arm64", "x86_64": "macos-amd64"}.get(machine)
    if sys.platform.startswith("linux") and platform.libc_ver()[0] == "glibc":
        return {"x86_64": "linux64", "amd64": "linux64",
                "aarch64": "linuxarm64", "arm64": "linuxarm64"}.get(machine)
    return None


def _request(url: str, method: str = "GET") -> urllib.request.Request:
    # Some download servers refuse Python's default User-Agent
    return urllib.request.Request(url, method=method, headers={"User-Agent": "YTDL"})


def _fetch_text(url: str) -> str:
    with urllib.request.urlopen(_request(url), timeout=30) as r:
        return r.read().decode("utf-8", "replace")


def _download(url: str, target: Path, log: Log) -> str:
    """Saves `url` to `target` with progress in tens of percent; returns the final URL."""
    with urllib.request.urlopen(_request(url), timeout=60) as r, open(target, "wb") as out:
        total = int(r.headers.get("Content-Length") or 0)
        done, last = 0, -1
        for chunk in iter(lambda: r.read(1 << 20), b""):
            out.write(chunk)
            done += len(chunk)
            if total:
                step = min(100, done * 100 // total) // 10
                if step != last:
                    last = step
                    log(f"  {step * 10}%")
        return r.geturl()


def _checksum(text: str, name: str = "") -> Optional[str]:
    """The SHA-256 for `name` in a checksum file (any hash when `name` is empty)."""
    for line in text.splitlines():
        match = re.match(r"\s*([0-9a-fA-F]{64})\b\s*\*?(\S*)", line)
        if match and (not name or match.group(2).lstrip("*") == name):
            return match.group(1).lower()
    return None


def _linux_ffmpeg_asset(sums: str, arch: str) -> Optional[tuple]:
    """(name, sha256) of the newest stable GPL build for `arch` in checksums.sha256."""
    best = None
    pattern = re.compile(rf"ffmpeg-n(\d+)\.(\d+)-latest-{arch}-gpl-[\d.]+\.tar\.xz")
    for line in sums.splitlines():
        parts = line.split()
        if len(parts) == 2 and re.fullmatch(r"[0-9a-fA-F]{64}", parts[0]):
            match = pattern.fullmatch(parts[1].lstrip("*"))
            if match:
                version = (int(match.group(1)), int(match.group(2)))
                if best is None or version > best[0]:
                    best = (version, parts[1].lstrip("*"), parts[0].lower())
    return (best[1], best[2]) if best else None


def _ffmpeg_archives(target: str, tmp: Path, log: Log) -> Optional[List[Path]]:
    """Downloads the archives for `target` and checks each one's SHA-256."""
    downloads = []  # (url, file name, sha256 or None to read it from "<final url>.sha256")
    if target == "windows":
        downloads.append((FFMPEG_ZIP_URL, "ffmpeg.zip", _checksum(_fetch_text(FFMPEG_ZIP_URL + ".sha256"))))
    elif target.startswith("linux"):
        asset = _linux_ffmpeg_asset(_fetch_text(FFMPEG_LINUX_RELEASE + "checksums.sha256"), target)
        if not asset:
            log("No FFmpeg build was found for this system. Nothing was installed.")
            return None
        downloads.append((FFMPEG_LINUX_RELEASE + asset[0], asset[0], asset[1]))
    else:
        arch = target.split("-", 1)[1]
        for tool in ("ffmpeg", "ffprobe"):
            downloads.append((FFMPEG_MAC_URL.format(arch=arch, tool=tool), f"{tool}.zip", None))

    archives = []
    for url, name, expected in downloads:
        log(f"Downloading {name}…")
        path = tmp / name
        final = _download(url, path, log)
        if expected is None:
            expected = _checksum(_fetch_text(final + ".sha256"))
        if not expected:
            log("The FFmpeg checksum could not be read. Nothing was installed.")
            return None
        if _sha256(path) != expected:
            log("Checksum mismatch: the download is damaged or was changed. Nothing was installed.")
            return None
        archives.append(path)
    return archives


def _extract_ffmpeg(archive: Path) -> int:
    """Copies ffmpeg and ffprobe out of a .zip or .tar.xz into EMBEDDED_BIN."""
    wanted = {"ffmpeg.exe", "ffprobe.exe"} if IS_WINDOWS else {"ffmpeg", "ffprobe"}
    EMBEDDED_BIN.mkdir(parents=True, exist_ok=True)
    found = 0

    def save(base: str, src) -> None:
        target = EMBEDDED_BIN / base
        with open(target, "wb") as dst:
            shutil.copyfileobj(src, dst)
        target.chmod(0o755)

    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as z:
            for name in z.namelist():
                base = name.rsplit("/", 1)[-1]
                if base.lower() in wanted and not name.endswith("/"):
                    with z.open(name) as src:
                        save(base.lower(), src)
                    found += 1
    else:
        with tarfile.open(archive, "r:*") as t:
            for member in t:
                base = member.name.rsplit("/", 1)[-1]
                if member.isfile() and base in wanted:
                    src = t.extractfile(member)
                    if src:
                        save(base, src)
                        found += 1
    return found


def can_install_ffmpeg() -> bool:
    return ffmpeg_platform() is not None


def install_ffmpeg(log: Log) -> bool:
    """Downloads FFmpeg and FFprobe into python_embedded/bin, checked against their SHA-256."""
    target = ffmpeg_platform()
    if target is None:
        log("Install FFmpeg with your package manager: " + ffmpeg_hint())
        return False
    log("Downloading FFmpeg (60–100 MB)…")
    with tempfile.TemporaryDirectory(prefix="ytdl-ffmpeg-") as tmp:
        try:
            archives = _ffmpeg_archives(target, Path(tmp), log)
            if not archives:
                return False
            found = sum(_extract_ffmpeg(a) for a in archives)
        except (OSError, ValueError, tarfile.TarError, zipfile.BadZipFile) as e:
            log(f"Download failed: {e}")
            return False
    log("FFmpeg is installed." if found else "FFmpeg was not found in the archive.")
    return found > 0


def ffmpeg_hint() -> str:
    if IS_TERMUX:
        return "pkg install ffmpeg"
    if sys.platform == "darwin":
        return "brew install ffmpeg"
    if can_install_ffmpeg():
        return "choose Install FFmpeg"
    return "sudo apt install ffmpeg (or your distribution's package manager)"


def open_browser(url: str, log: Log) -> None:
    if IS_TERMUX and shutil.which("termux-open-url"):
        subprocess.Popen(["termux-open-url", url])
        return
    if not webbrowser.open(url):
        log(f"Open {url} in your browser.")


# ---------------------------------------------------------------------------
# Plain menu (no Textual)
# ---------------------------------------------------------------------------

def plain_menu(textual_missing: bool = False) -> None:
    print(f"\n  YTDL {app_version()}  ·  terminal menu")
    if textual_missing:
        print("  (Choose 3 to install the full interface.)")
    server = Server(on_line=print, on_exit=lambda code, asked: print("[web interface stopped]"))
    try:
        while True:
            state = "running at " + ", ".join(server.urls()) if server.running else "stopped"
            print(f"\n  Web interface: {state}")
            print("  1  Start web interface" if not server.running else "  1  Stop web interface")
            print("  2  Update yt-dlp")
            print("  3  Install / repair packages")
            if can_install_ffmpeg() and not ffmpeg_path():
                print("  4  Install FFmpeg")
            print(f"  5  Phone access: {'on' if server.lan else 'off'}")
            print("  0  Quit")
            try:
                choice = input("\n  > ").strip()
            except EOFError:
                break
            if choice == "1":
                if server.running:
                    server.stop()
                else:
                    if port_in_use(server.port):
                        server.port = free_port(server.port + 1)
                        print(f"  The usual port is busy; using {server.port}.")
                    server.start()
                    for _ in range(40):
                        if server_answers(server.port):
                            urls = server.urls()
                            open_browser(urls[0], print)
                            if server.lan and len(urls) > 1:
                                code = qr_ansi(urls[1])
                                print(f"\n  On your phone (same Wi-Fi) open {urls[1]}"
                                      + (" or scan:\n" + code if code else ""))
                            break
                        time.sleep(0.25)
            elif choice == "2":
                update_ytdlp(print)
            elif choice == "3":
                install_requirements(print)
            elif choice == "4" and can_install_ffmpeg():
                install_ffmpeg(print)
            elif choice == "5":
                server.lan = not server.lan
                print("  Phone access on: devices on this Wi-Fi can open YTDL (turn it off on public "
                      "networks)." if server.lan else "  Phone access off: only this computer can open YTDL.")
                if server.running:
                    print("  Start the web interface again (1, 1) to apply it.")
            elif choice == "0":
                break
    except KeyboardInterrupt:
        pass
    finally:
        server.stop()


# ---------------------------------------------------------------------------
# Textual interface
# ---------------------------------------------------------------------------

def textual_main() -> bool:
    try:
        from rich.console import Group
        from rich.rule import Rule
        from rich.table import Table
        from rich.text import Text
        from textual import on, work
        from textual.app import App, ComposeResult
        from textual.binding import Binding
        from textual.containers import Horizontal
        from textual.theme import Theme
        from textual.widgets import Footer, OptionList, RichLog, Static
        from textual.widgets.option_list import Option
    except ImportError:
        return False

    ytdl_dark = Theme(
        name="ytdl",
        primary="#ff5a36",
        secondary="#aaa59c",
        accent="#ff5a36",
        foreground="#f2efe9",
        background="#131211",
        surface="#1b1a18",
        panel="#2a2825",
        success="#6cc893",
        warning="#e8b44c",
        error="#ff8a75",
        dark=True,
        variables={"footer-key-foreground": "#ff5a36", "block-cursor-text-style": "bold"},
    )

    MUTED = "#8d877e"
    ACCENT = "#ff5a36"
    LEVEL_COLOURS = {"info": "#d6d1c9", "ok": "#6cc893", "warn": "#e8b44c", "error": "#ff8a75"}
    SPINNER = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
    MENU_WIDTH = 40
    LABEL_WIDTH = MENU_WIDTH - 11  # borders, paddings, the arrow and the key

    class YtdlApp(App):
        TITLE = "YTDL"
        CSS = """
        Screen { layout: vertical; }
        #top { height: 3; margin: 0 2; padding: 1 0 0 0; border-bottom: solid $panel; }
        #brand { width: 1fr; }
        #state { width: auto; }
        #alert { display: none; height: auto; margin: 1 2 0 2; padding: 0 1;
            border: round $warning; color: $warning; }
        #alert.on { display: block; }
        #middle { height: auto; padding: 1 2 0 2; }
        #menu, #info, #log, #phone { border-title-color: $text-muted; scrollbar-background: $surface;
            scrollbar-color: $panel; scrollbar-color-hover: $secondary; }
        #menu { width: """ + str(MENU_WIDTH) + """; height: auto; max-height: 14; border: round $panel;
            padding: 0 1; background: $background; }
        #menu:focus { border: round $panel-lighten-2; }
        #menu > .option-list--option-highlighted { background: #2a2825; color: #ffffff; text-style: none; }
        #menu:focus > .option-list--option-highlighted { background: #34312d; }
        #menu > .option-list--option-hover { background: #1f1d1b; }
        #info { width: 1fr; height: auto; border: round $panel; padding: 0 2; margin-left: 1; }
        #bottom { height: 1fr; padding: 1 2 0 2; }
        #log { width: 1fr; border: round $panel; padding: 0 1; scrollbar-size-vertical: 1;
            background: #0f0e0d; }
        #log:focus { border: round $panel-lighten-2; }
        #phone { display: none; width: auto; height: auto; border: round $panel; padding: 0 1;
            margin-left: 1; border-subtitle-color: #ff5a36; border-subtitle-style: bold; }
        #phone.on { display: block; }
        """
        BINDINGS = [
            Binding("s", "toggle_server", "Start/stop"),
            Binding("o", "open", "Open"),
            Binding("p", "phone", "Phone"),
            Binding("u", "update", "Update"),
            Binding("r", "repair", "Repair", show=False),
            Binding("f", "ffmpeg", "FFmpeg", show=False),
            Binding("q", "quit", "Quit"),
        ]

        def __init__(self) -> None:
            super().__init__()
            self.server = Server(on_line=self._from_thread_log, on_exit=self._from_thread_exit)
            self.busy: Optional[str] = None
            self.spin = 0
            self.spin_timer = None
            self.opened_once = False
            self.ffmpeg: Optional[str] = None
            self.items: List[tuple] = []

        # ---------- layout

        def compose(self) -> ComposeResult:
            with Horizontal(id="top"):
                yield Static(id="brand")
                yield Static(id="state")
            yield Static(id="alert")
            with Horizontal(id="middle"):
                yield OptionList(id="menu")
                yield Static(id="info")
                yield Static(id="phone")
            with Horizontal(id="bottom"):
                yield RichLog(id="log", wrap=True, markup=False, highlight=False, max_lines=2000, min_width=20)
            yield Footer()

        def on_mount(self) -> None:
            self.register_theme(ytdl_dark)
            self.theme = "ytdl"
            brand = Text()
            brand.append("by ", style=f"italic {MUTED}")
            brand.append("YTDL", style="bold")
            version = app_version()
            if version:
                brand.append(f"  {version}", style=MUTED)
            self.query_one("#brand", Static).update(brand)
            self.query_one("#log", RichLog).border_title = "Log"
            self.query_one("#info", Static).border_title = "This computer"
            self.query_one("#menu", OptionList).border_title = "Menu"
            self.build_menu()
            self.show_state()
            self.refresh_info()
            self.log_line("Choose Start to open the web interface in your browser.")
            if port_in_use(self.server.port):
                other = "Another YTDL" if server_answers(self.server.port) else "Another program"
                self.show_alert(f"⚠ {other} is using port {self.server.port}. Start takes the next free port.")
            self.query_one("#menu", OptionList).focus()

        # ---------- menu

        def menu_items(self) -> List[tuple]:
            items = [
                ("toggle", "Stop web interface" if self.server.running else "Start web interface", "s"),
                ("open", "Open in browser", "o"),
                ("phone", f"Phone access: {'on' if self.server.lan else 'off'}", "p"),
                ("update", "Update yt-dlp", "u"),
                ("repair", "Install / repair packages", "r"),
            ]
            if can_install_ffmpeg() and not self.ffmpeg:
                items.append(("ffmpeg", "Install FFmpeg", "f"))
            items.append(("quit", "Quit", "q"))
            return items

        def prompt(self, index: int, highlighted: Optional[int]) -> Text:
            key, label, letter = self.items[index]
            if self.busy == key:
                label = f"{SPINNER[self.spin % len(SPINNER)]} {label}…"
            selected = index == highlighted
            text = Text("→ " if selected else "  ", style=ACCENT)
            text.append(label[:LABEL_WIDTH].ljust(LABEL_WIDTH), style="#ffffff" if selected else "#d6d1c9")
            text.append(f" {letter}", style=MUTED)
            return text

        def build_menu(self) -> None:
            menu = self.query_one("#menu", OptionList)
            highlighted = menu.highlighted or 0
            self.items = self.menu_items()
            highlighted = min(highlighted, len(self.items) - 1)
            menu.clear_options()
            menu.add_options([Option(self.prompt(i, highlighted), id=item[0])
                              for i, item in enumerate(self.items)])
            menu.highlighted = highlighted

        def paint_menu(self) -> None:
            menu = self.query_one("#menu", OptionList)
            if menu.option_count != len(self.items):
                return
            for i in range(len(self.items)):
                menu.replace_option_prompt_at_index(i, self.prompt(i, menu.highlighted))

        @on(OptionList.OptionHighlighted, "#menu")
        def highlighted(self) -> None:
            self.paint_menu()

        # ---------- state

        @work(thread=True, exclusive=True, group="info")
        def refresh_info(self) -> None:
            ff = ffmpeg_path()
            info = {
                "python": platform.python_version(),
                "ffmpeg": ff,
                "ffmpeg_version": ffmpeg_version(ff),
                "ytdlp": package_version("yt-dlp"),
                "flask": package_version("flask"),
                "js": js_runtime(),
            }
            self.call_from_thread(self._show_info, info)

        def _show_info(self, info: dict) -> None:
            self.ffmpeg = info["ffmpeg"]
            rows = [
                ("Python", info["python"], None),
                ("Flask", info["flask"], "choose Install / repair"),
                ("yt-dlp", info["ytdlp"], "choose Install / repair"),
                ("FFmpeg", info["ffmpeg"] and info["ffmpeg_version"], ffmpeg_hint()),
                ("JS", info["js"], "choose Install / repair (YouTube needs it)"),
            ]
            table = Table.grid(expand=True, padding=(0, 1))
            table.add_column(no_wrap=True)
            table.add_column(justify="right", overflow="fold")
            for name, value, fix in rows:
                dot = Text("● ", style="#6cc893" if value else "#ff8a75")
                table.add_row(dot + Text(name), Text(value or f"missing: {fix}",
                                                     style="#d6d1c9" if value else "#ff8a75"))
            files = Text("Files → ", style=MUTED)
            files.append(str(BASE_DIR / "downloads"), style="#d6d1c9")
            self.info_lines = [f"{name} {value or 'missing'}" for name, value, _ in rows]
            self.query_one("#info", Static).update(Group(table, Rule(style="#2a2825"), files))
            self.build_menu()
            self.show_state()

        def show_state(self) -> None:
            state = self.query_one("#state", Static)
            if self.server.running:
                state.update(Text(f" ● Running :{self.server.port} ", style=f"bold {ACCENT} on #3a1f17"))
            else:
                state.update(Text(" ○ Stopped ", style=f"{MUTED} on #242220"))
            self.show_phone()

        def show_alert(self, text: Optional[str]) -> None:
            alert = self.query_one("#alert", Static)
            alert.update(text or "")
            alert.set_class(bool(text), "on")

        def show_phone(self, ready: bool = False) -> None:
            panel = self.query_one("#phone", Static)
            urls = self.server.urls() if self.server.running else []
            if not (self.server.lan and len(urls) > 1):
                panel.remove_class("on")
                return
            if not ready and not panel.has_class("on"):
                return  # shown once the server answers
            cells = qr_cells(urls[1])
            body = Text()
            if cells:
                for i, row in enumerate(cells):
                    for top, bottom in row:
                        body.append("▀", style=f"{'#000000' if top else '#ffffff'} on "
                                              f"{'#000000' if bottom else '#ffffff'}")
                    if i < len(cells) - 1:
                        body.append("\n")
            else:
                body.append("Open this address on a phone\non the same Wi-Fi.", style=MUTED)
            panel.border_title = "Scan on the same Wi-Fi" if cells else "Phone"
            panel.border_subtitle = urls[1]
            panel.update(body)
            panel.add_class("on")

        def log_line(self, text: str, level: str = "info") -> None:
            stamp = time.strftime("%H:%M:%S")
            line = Text(f"{stamp}  ", style="#6e6961")
            line.append(text, style=LEVEL_COLOURS.get(level, LEVEL_COLOURS["info"]))
            self.query_one("#log", RichLog).write(line)

        def _from_thread_log(self, text: str) -> None:
            try:
                self.call_from_thread(self.log_line, text)
            except RuntimeError:
                pass  # app is closing

        def _from_thread_exit(self, code: int, asked: bool) -> None:
            try:
                self.call_from_thread(self._server_exited, code, asked)
            except RuntimeError:
                pass

        def _server_exited(self, code: int, asked: bool) -> None:
            if asked or code == 0:
                self.log_line("The web interface stopped.")
            else:
                self.log_line(f"The web interface stopped unexpectedly (code {code}). See the messages above.",
                              "error")
            self.build_menu()
            self.show_state()

        # ---------- actions

        @on(OptionList.OptionSelected, "#menu")
        def chosen(self, event: OptionList.OptionSelected) -> None:
            action = {
                "toggle": self.action_toggle_server,
                "open": self.action_open,
                "phone": self.action_phone,
                "update": self.action_update,
                "repair": self.action_repair,
                "ffmpeg": self.action_ffmpeg,
                "quit": self.action_quit,
            }.get(event.option.id or "")
            if action:
                action()

        def action_toggle_server(self) -> None:
            if self.server.running:
                self.server.stop()
                return
            self.show_alert(None)
            if port_in_use(self.server.port):
                busy = self.server.port
                self.server.port = free_port(busy + 1)
                if self.server.port == busy:
                    self.show_alert(f"⚠ Ports {busy}-{busy + 20} are all busy. Close other YTDL windows.")
                    return
                other = "another YTDL window" if server_answers(busy) else "another program"
                self.show_alert(f"⚠ Port {busy} is used by {other}; using {self.server.port} instead.")
            self.log_line("Starting the web interface…")
            self.server.start()
            self.build_menu()
            self.show_state()
            self.wait_until_ready()

        @work(thread=True, exclusive=True, group="ready")
        def wait_until_ready(self) -> None:
            for _ in range(80):
                if not self.server.running:
                    return
                if server_answers(self.server.port):
                    self.call_from_thread(self._server_ready)
                    return
                time.sleep(0.25)
            self.call_from_thread(self.log_line, "The web interface is taking long to start…", "warn")

        def _server_ready(self) -> None:
            urls = self.server.urls()
            self.log_line("Ready: " + "   ".join(urls), "ok")
            if self.server.lan and len(urls) > 1:
                self.show_phone(ready=True)
                self.log_line("On your phone, connect to the same Wi-Fi and "
                              + ("scan the code." if qr_cells(urls[1]) else "open the second address."))
            if not self.opened_once:
                self.opened_once = True
                open_browser(urls[0], self.log_line)

        def action_open(self) -> None:
            if not (self.server.running or port_in_use(self.server.port)):
                self.action_toggle_server()
                return
            open_browser(self.server.urls()[0], self.log_line)

        def action_phone(self) -> None:
            self.server.lan = not self.server.lan
            if self.server.lan:
                ip = lan_address()
                if ip:
                    self.log_line(f"Phone access on: http://{ip}:{self.server.port} for devices on this "
                                  f"Wi-Fi (turn it off on public networks).")
                else:
                    self.log_line("Phone access on, but no network address was found.", "warn")
            else:
                self.log_line("Phone access off: only this computer can open YTDL.")
            if self.server.running:
                self.server.stop()
                self.opened_once = True  # don't open another tab on restart
                self.action_toggle_server()
            self.build_menu()
            self.show_state()

        def _run_task(self, key: str, label: str, task: Callable[[Log], bool]) -> None:
            if self.busy:
                self.log_line("Wait for the current task to finish.", "warn")
                return
            self.busy = key
            self.spin = 0
            self.spin_timer = self.set_interval(0.1, self._spin)
            self.paint_menu()
            self.log_line(label)
            self._task_worker(task)

        def _spin(self) -> None:
            self.spin += 1
            self.paint_menu()

        def _task_done(self, ok: bool) -> None:
            self.busy = None
            if self.spin_timer:
                self.spin_timer.stop()
                self.spin_timer = None
            self.log_line("Done." if ok else "The task failed. See the messages above.", "ok" if ok else "error")
            self.refresh_info()
            if self.server.running:
                self.log_line("Restart the web interface (s, s) to use the update.")

        @work(thread=True, exclusive=True, group="task")
        def _task_worker(self, task: Callable[[Log], bool]) -> None:
            ok = False
            try:
                ok = bool(task(self._from_thread_log))
            finally:
                self.call_from_thread(self._task_done, ok)

        def action_update(self) -> None:
            self._run_task("update", "Updating yt-dlp…", update_ytdlp)

        def action_repair(self) -> None:
            self._run_task("repair", "Installing packages from requirements.txt…", install_requirements)

        def action_ffmpeg(self) -> None:
            if can_install_ffmpeg() and not self.ffmpeg:
                self._run_task("ffmpeg", "Installing FFmpeg…", install_ffmpeg)

        async def action_quit(self) -> None:
            self.server.stop()
            self.exit()

        def on_unmount(self) -> None:
            self.server.stop()

    YtdlApp().run()
    return True


def main() -> None:
    if "--install-ffmpeg" in sys.argv:  # used by the launchers on the first start
        if can_install_ffmpeg() and not ffmpeg_path():
            print("  Installing FFmpeg...")
            install_ffmpeg(lambda line: print("  " + line))
        return
    if "--plain" in sys.argv or not sys.stdout.isatty():
        plain_menu()
    elif not textual_main():
        plain_menu(textual_missing=True)


if __name__ == "__main__":
    main()
