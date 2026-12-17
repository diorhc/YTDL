#!/usr/bin/env bash
# Give Tauri's AppImage a .DirIcon (required by the AppImage spec and by the
# AppImageHub catalog check: "FATAL: .DirIcon is missing"), then re-sign it
# for the updater. Run from v3/ after "tauri build", through
# prepare_signing_key.py so the signing key is in the environment.
set -euo pipefail
shopt -s nullglob

images=(src-tauri/target/release/bundle/appimage/*.AppImage)
if [ ${#images[@]} -eq 0 ]; then
  echo "No AppImage built; nothing to do."
  exit 0
fi

tools="$(mktemp -d)"
trap 'rm -rf "$tools"' EXIT
appimagetool="$tools/appimagetool"

for image in "${images[@]}"; do
  image="$(realpath "$image")"
  work="$(mktemp -d)"
  # --appimage-extract needs no FUSE
  (cd "$work" && "$image" --appimage-extract > /dev/null)
  root="$work/squashfs-root"

  if [ -e "$root/.DirIcon" ]; then
    echo "$(basename "$image"): .DirIcon present"
    rm -rf "$work"
    continue
  fi

  # The icon named in the .desktop file, as the spec asks
  desktop="$(find "$root" -maxdepth 1 -name '*.desktop' | head -n 1)"
  icon_name="$(sed -n 's/^Icon=//p' "$desktop" | head -n 1)"
  icon="$(find "$root" -maxdepth 1 \( -name "$icon_name.png" -o -name "$icon_name.svg" \) | head -n 1)"
  if [ -z "$icon" ]; then
    icon="$(find "$root" -maxdepth 1 -name '*.png' | head -n 1)"
  fi
  if [ -z "$icon" ]; then
    echo "::error::$(basename "$image"): no icon found in the AppImage root"
    exit 1
  fi
  ln -s "$(basename "$icon")" "$root/.DirIcon"
  echo "$(basename "$image"): added .DirIcon -> $(basename "$icon")"

  if [ ! -x "$appimagetool" ]; then
    curl -fsSL -o "$appimagetool" \
      https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$appimagetool"
  fi
  rm -f "$image"
  ARCH=x86_64 "$appimagetool" --appimage-extract-and-run --no-appstream "$root" "$image"
  rm -rf "$work"

  # The old signature covered the old file
  rm -f "$image.sig"
  npx --no-install tauri signer sign "$image"
done
