#!/usr/bin/env bash
# YTDL for Linux and macOS: on the first start downloads a private Python,
# the packages and FFmpeg into this folder, then opens the control panel
# (tui.py). Nothing is installed outside this folder.
set -euo pipefail
cd "$(dirname "$0")"

if [[ "${PREFIX:-}" == *com.termux* ]]; then
    exec bash ./launcher_termux.sh "$@"
fi

# Portable CPython builds (python-build-standalone, the ones uv uses).
# The SHA-256 of each file is pinned here, from the release's SHA256SUMS.
PBS_RELEASE="20261215"
PBS_PYTHON="3.13.18"
PYDIR="$PWD/python_embedded"

python_build() {
    # Prints "<file> <sha256>" for this system, nothing where there is no build
    local libc=""
    # The Linux builds need glibc; Alpine and other musl systems use the fallback
    if [[ "$(uname -s)" == Linux && "$(ldd --version 2>&1 || true)" == *musl* ]]; then
        libc="musl"
    fi
    case "$(uname -s)/$(uname -m)/$libc" in
        Linux/x86_64/)
            echo "x86_64-unknown-linux-gnu f047c0214cc4e037b2189b0d48be9e499bb51d8342fe981d4584b2e1414f9740" ;;
        Linux/aarch64/ | Linux/arm64/)
            echo "aarch64-unknown-linux-gnu afa942232391bfac4d2be350fc27cb5d9cff324ec3f1e6c512d7d3d9d59d8737" ;;
        Darwin/x86_64/)
            echo "x86_64-apple-darwin 7acd7e68e2acfc14a3ef90b9b542083a098cd2a34372827cc3169482b7516391" ;;
        Darwin/arm64/)
            echo "aarch64-apple-darwin 181427362c2020b901e316118aecf7f1c8960a5cba34981c597e2dde35b01793" ;;
    esac
}

fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 3 -s -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        echo "  Neither curl nor wget is installed." >&2
        return 1
    fi
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

install_python() {
    local build triple expected file tmp
    build="$(python_build)"
    [[ -n "$build" ]] || return 1
    triple="${build% *}"
    expected="${build#* }"
    file="cpython-${PBS_PYTHON}+${PBS_RELEASE}-${triple}-install_only.tar.gz"
    echo
    echo "  Preparing YTDL. The first start downloads Python and takes a few minutes."
    echo
    echo "  [1/3] Downloading Python ${PBS_PYTHON}..."
    tmp="$(mktemp -d)"
    if ! fetch "https://github.com/astral-sh/python-build-standalone/releases/download/${PBS_RELEASE}/${file//+/%2B}" "$tmp/python.tar.gz"; then
        rm -rf "$tmp"
        return 1
    fi
    if [[ "$(sha256_of "$tmp/python.tar.gz")" != "$expected" ]]; then
        echo "  Checksum mismatch: the download is damaged or was changed."
        rm -rf "$tmp"
        return 1
    fi
    if ! tar -xzf "$tmp/python.tar.gz" -C "$tmp"; then
        rm -rf "$tmp"
        return 1
    fi
    rm -rf "$PYDIR"
    mv "$tmp/python" "$PYDIR"
    rm -rf "$tmp"
    if ! "$PYDIR/bin/python3" -m pip --version >/dev/null 2>&1 &&
        ! "$PYDIR/bin/python3" -m ensurepip -q; then
        rm -rf "$PYDIR"
        return 1
    fi
}

system_python_venv() {
    # Fallback where no portable build exists (musl, 32-bit) or the download failed
    local candidate py=""
    for candidate in python3 python; do
        if command -v "$candidate" >/dev/null 2>&1 &&
            "$candidate" -c 'import sys; sys.exit(sys.version_info < (3, 9))' 2>/dev/null; then
            py="$candidate"
            break
        fi
    done
    if [[ -z "$py" ]]; then
        echo "YTDL could not download Python and found none on this system (3.9 or newer)."
        echo "  macOS:          brew install python"
        echo "  Debian/Ubuntu:  sudo apt install python3 python3-venv"
        echo "  Fedora:         sudo dnf install python3"
        exit 1
    fi
    if [[ ! -x .venv/bin/python ]] && ! "$py" -m venv .venv; then
        rm -rf .venv
        echo "Could not create a virtual environment."
        echo "  Debian/Ubuntu:  sudo apt install python3-venv"
        exit 1
    fi
}

if [[ -x "$PYDIR/bin/python3" ]]; then
    PY="$PYDIR/bin/python3"
elif install_python; then
    PY="$PYDIR/bin/python3"
else
    [[ -n "$(python_build)" ]] && echo "  Python could not be downloaded; trying the one on this system."
    system_python_venv
    PY="$PWD/.venv/bin/python"
fi
STATE="$(dirname "$(dirname "$PY")")"

if ! cmp -s requirements.txt "$STATE/requirements.installed"; then
    echo "  [2/3] Installing packages..."
    "$PY" -m pip install -q --disable-pip-version-check --no-warn-script-location -r requirements.txt
    cp requirements.txt "$STATE/requirements.installed"
    # Deno lets yt-dlp read YouTube's player code (more formats, fewer 403 errors)
    "$PY" -m pip install -q --disable-pip-version-check --no-warn-script-location deno ||
        echo "  Deno could not be installed; YouTube may offer fewer formats."
    # FFmpeg gives HD quality and MP3; the control panel can also install it later
    echo "  [3/3] FFmpeg..."
    "$PY" tui.py --install-ffmpeg || true
fi

exec "$PY" tui.py "$@"
