#!/data/data/com.termux/files/usr/bin/bash
# YTDL for Android (Termux). Installs what is missing, then opens the control
# panel (tui.py). Run: bash launcher_termux.sh
set -eu
cd "$(dirname "$0")"

missing=""
command -v python >/dev/null 2>&1 || missing="$missing python"
command -v ffmpeg >/dev/null 2>&1 || missing="$missing ffmpeg"
# YouTube needs a JavaScript runtime; Deno has no Android build, Node does
command -v node >/dev/null 2>&1 || missing="$missing nodejs"
if [ -n "$missing" ]; then
    echo "Installing:$missing"
    pkg install -y $missing
fi

if [ ! -d "$HOME/storage" ]; then
    echo "Allow storage access to save downloads where the gallery can see them."
    termux-setup-storage || true
fi
# Save to the phone's Download folder (seen by the gallery and file manager)
if [ -z "$DOWNLOAD_PATH" ] && [ -d "$HOME/storage/downloads" ]; then
    export DOWNLOAD_PATH="$HOME/storage/downloads/YTDL"
fi

marker="$HOME/.cache/ytdl-requirements.installed"
if ! cmp -s requirements.txt "$marker"; then
    echo "Installing packages..."
    # Never upgrade pip itself on Termux (use: pkg upgrade python-pip)
    python -m pip install -q --disable-pip-version-check -r requirements.txt ||
        python -m pip install -q --disable-pip-version-check Flask waitress yt-dlp yt-dlp-ejs colorama textual segno
    mkdir -p "$(dirname "$marker")"
    cp requirements.txt "$marker"
fi

exec python tui.py "$@"
