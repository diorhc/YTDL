"""Tests for the terminal control panel (tui.py). No network, no real FFmpeg."""

import hashlib
import io
import sys
import tarfile
import zipfile
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import tui  # noqa: E402


def test_clean_line_strips_colour_codes():
    assert tui.clean_line("\x1b[32mReady\x1b[0m  \n") == "Ready"


@pytest.mark.parametrize("banner, expected", [
    ("ffmpeg version 7.1-essentials_build-www.gyan.dev Copyright", "7.1"),
    ("ffmpeg version n6.0.1 Copyright", "6.0.1"),
    ("ffmpeg version N-112345-gabc Copyright", "installed"),
])
def test_ffmpeg_version_is_short(monkeypatch, banner, expected):
    class Done:
        stdout = banner
    monkeypatch.setattr(tui.subprocess, "run", lambda *a, **k: Done())
    assert tui.ffmpeg_version("ffmpeg") == expected


def test_ffmpeg_version_without_ffmpeg():
    assert tui.ffmpeg_version(None) is None


def test_app_version_comes_from_config():
    assert tui.app_version()  # e.g. "2.2.0"


def _fake_ffmpeg_zip() -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("ffmpeg-7.1-essentials_build/bin/ffmpeg.exe", b"MZ fake ffmpeg")
        z.writestr("ffmpeg-7.1-essentials_build/bin/ffprobe.exe", b"MZ fake ffprobe")
        z.writestr("ffmpeg-7.1-essentials_build/README.txt", b"readme")
    return buf.getvalue()


def _patch_download(monkeypatch, tmp_path, files: dict, sums: dict, target="windows"):
    """files: name in the URL -> bytes; sums: URL -> text of a checksum file."""
    monkeypatch.setattr(tui, "ffmpeg_platform", lambda: target)
    monkeypatch.setattr(tui, "IS_WINDOWS", target == "windows")
    monkeypatch.setattr(tui, "EMBEDDED_BIN", tmp_path / "bin")
    monkeypatch.setattr(tui, "_fetch_text", lambda url: sums[url])

    def download(url, path, log):
        path.write_bytes(files[url.rsplit("/", 1)[-1]])
        return url
    monkeypatch.setattr(tui, "_download", download)


def _tar_xz(members: dict) -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:xz") as t:
        for name, data in members.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            t.addfile(info, io.BytesIO(data))
    return buf.getvalue()


def _zip(members: dict) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        for name, data in members.items():
            z.writestr(name, data)
    return buf.getvalue()


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def test_ffmpeg_install_checks_the_checksum(monkeypatch, tmp_path):
    payload = _fake_ffmpeg_zip()
    _patch_download(monkeypatch, tmp_path, {"ffmpeg-release-essentials.zip": payload},
                    {tui.FFMPEG_ZIP_URL + ".sha256": f"{_sha(payload)} *ffmpeg.zip"})
    lines = []
    assert tui.install_ffmpeg(lines.append)
    assert (tmp_path / "bin" / "ffmpeg.exe").read_bytes() == b"MZ fake ffmpeg"
    assert (tmp_path / "bin" / "ffprobe.exe").exists()
    assert not (tmp_path / "bin" / "README.txt").exists()


def test_ffmpeg_install_refuses_a_changed_download(monkeypatch, tmp_path):
    _patch_download(monkeypatch, tmp_path, {"ffmpeg-release-essentials.zip": _fake_ffmpeg_zip()},
                    {tui.FFMPEG_ZIP_URL + ".sha256": "0" * 64})
    lines = []
    assert not tui.install_ffmpeg(lines.append)
    assert not (tmp_path / "bin" / "ffmpeg.exe").exists()
    assert any("Checksum mismatch" in line for line in lines)


def test_linux_ffmpeg_takes_the_newest_stable_build(monkeypatch, tmp_path):
    old = _tar_xz({"ffmpeg-n8.1-latest-linux64-gpl-8.1/bin/ffmpeg": b"old"})
    new = _tar_xz({"ffmpeg-n9.1-latest-linux64-gpl-9.1/bin/ffmpeg": b"ELF ffmpeg",
                   "ffmpeg-n9.1-latest-linux64-gpl-9.1/bin/ffprobe": b"ELF ffprobe",
                   "ffmpeg-n9.1-latest-linux64-gpl-9.1/bin/ffplay": b"ELF ffplay"})
    sums = "\n".join([
        f"{_sha(old)}  ffmpeg-n8.1-latest-linux64-gpl-8.1.tar.xz",
        f"{_sha(new)}  ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz",
        f"{'1' * 64}  ffmpeg-master-latest-linux64-gpl.tar.xz",
        f"{'2' * 64}  ffmpeg-n9.1-latest-linuxarm64-gpl-9.1.tar.xz",
    ])
    _patch_download(monkeypatch, tmp_path,
                    {"ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz": new},
                    {tui.FFMPEG_LINUX_RELEASE + "checksums.sha256": sums}, target="linux64")
    assert tui.install_ffmpeg(lambda line: None)
    assert (tmp_path / "bin" / "ffmpeg").read_bytes() == b"ELF ffmpeg"
    assert (tmp_path / "bin" / "ffprobe").exists()
    assert not (tmp_path / "bin" / "ffplay").exists()


def test_macos_ffmpeg_checks_each_zip(monkeypatch, tmp_path):
    ffmpeg, ffprobe = _zip({"ffmpeg": b"Mach-O ffmpeg"}), _zip({"ffprobe": b"Mach-O ffprobe"})
    urls = {tool: tui.FFMPEG_MAC_URL.format(arch="arm64", tool=tool) for tool in ("ffmpeg", "ffprobe")}
    sums = {urls["ffmpeg"] + ".sha256": f"{_sha(ffmpeg)}  ffmpeg.zip",
            urls["ffprobe"] + ".sha256": f"{_sha(ffprobe)}  ffprobe.zip"}
    _patch_download(monkeypatch, tmp_path, {"ffmpeg.zip": ffmpeg, "ffprobe.zip": ffprobe},
                    sums, target="macos-arm64")
    assert tui.install_ffmpeg(lambda line: None)
    assert (tmp_path / "bin" / "ffprobe").read_bytes() == b"Mach-O ffprobe"

    sums[urls["ffprobe"] + ".sha256"] = "0" * 64
    (tmp_path / "bin" / "ffmpeg").unlink()
    assert not tui.install_ffmpeg(lambda line: None)


def test_no_ffmpeg_download_where_there_is_no_build(monkeypatch):
    monkeypatch.setattr(tui, "IS_TERMUX", True)
    assert tui.ffmpeg_platform() is None
    assert not tui.can_install_ffmpeg()


def test_server_urls_follow_phone_access(monkeypatch):
    monkeypatch.setattr(tui, "lan_address", lambda: "192.168.1.20")
    server = tui.Server(on_line=lambda s: None, on_exit=lambda c, a: None)
    server.port = 5005
    assert server.urls() == ["http://localhost:5005"]
    server.lan = True
    assert server.urls() == ["http://localhost:5005", "http://192.168.1.20:5005"]


def test_server_start_sets_host_and_reports_exit(monkeypatch):
    calls = {}

    class FakeProc:
        stdout = io.StringIO("\x1b[1mStarting\x1b[0m\n\nReady\n")

        def poll(self):
            return None

        def wait(self, timeout=None):
            return 0

    def popen(args, **kwargs):
        calls["env"] = kwargs["env"]
        return FakeProc()

    monkeypatch.setattr(tui.subprocess, "Popen", popen)
    lines, exits = [], []
    server = tui.Server(on_line=lines.append, on_exit=lambda code, asked: exits.append((code, asked)))
    server.lan = True
    server.start()
    server._pump(server.proc)  # what the reader thread does
    assert calls["env"]["FLASK_HOST"] == "0.0.0.0"
    assert calls["env"]["YTDL_TUI"] == "1"
    assert lines[-2:] == ["Starting", "Ready"]
    assert exits[-1] == (0, False)


def test_textual_app_starts_and_shows_status(monkeypatch):
    pytest.importorskip("textual")
    import asyncio

    from textual.app import App

    apps = []
    monkeypatch.setattr(App, "run", lambda self, *a, **k: apps.append(self))
    assert tui.textual_main()
    app = apps[0]

    async def drive():
        async with app.run_test(size=(100, 30)) as pilot:
            await pilot.pause(1)
            menu = app.query_one("#menu")
            prompts = [str(menu.get_option_at_index(i).prompt) for i in range(menu.option_count)]
            assert "Start web interface" in prompts[0]
            assert any("Quit" in p for p in prompts)
            assert any(line.startswith("Python") for line in app.info_lines)

    asyncio.run(drive())


def test_free_port_skips_busy_ports(monkeypatch):
    busy = {5005, 5006}
    monkeypatch.setattr(tui, "port_in_use", lambda port: port in busy)
    assert tui.free_port(5005) == 5007
    assert tui.free_port(5010) == 5010


def test_js_runtime_falls_back_to_node(monkeypatch):
    import builtins
    real_import = builtins.__import__

    def no_deno(name, *args, **kwargs):
        if name == "deno":
            raise ImportError
        return real_import(name, *args, **kwargs)

    monkeypatch.setattr(builtins, "__import__", no_deno)
    monkeypatch.setattr(tui.shutil, "which", lambda cmd: "/usr/bin/node" if cmd == "node" else None)
    assert tui.js_runtime() == "node"
    monkeypatch.setattr(tui.shutil, "which", lambda cmd: None)
    assert tui.js_runtime() is None


def test_qr_code_matches_the_address():
    segno = pytest.importorskip("segno")
    url = "http://192.168.1.10:5000"
    cells = tui.qr_cells(url)
    modules = [list(r) for r in segno.make(url, error="l").matrix_iter(scale=1, border=2)]
    # Two module rows per line; unpacking them gives the matrix back.
    rebuilt = []
    for row in cells:
        rebuilt.append([int(top) for top, _ in row])
        rebuilt.append([int(bottom) for _, bottom in row])
    assert rebuilt[:len(modules)] == [[int(bool(m)) for m in r] for r in modules]
    assert all(len(row) == len(modules[0]) for row in cells)
    assert "\x1b[" in tui.qr_ansi(url)


def test_qr_code_is_optional(monkeypatch):
    monkeypatch.setitem(sys.modules, "segno", None)
    assert tui.qr_cells("http://x") is None
    assert tui.qr_ansi("http://x") is None
