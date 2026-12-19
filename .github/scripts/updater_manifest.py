"""Build the Tauri updater manifest for a GitHub release.

Usage: updater_manifest.py <assets_dir> <tag> <version> <repo>
       updater_manifest.py --check-key <tauri.conf.json> <file.sig>...

--check-key compares the key ID inside each signature with the key ID of
plugins.updater.pubkey, so a wrong signing key fails the build instead of
shipping updates every installed app rejects.

Reads every signed bundle in <assets_dir> (a file plus its ".sig"), and writes
latest.json there. It also writes the same manifest under the names installed
apps ask for: plugins.updater.endpoints is
  https://github.com/<repo>/releases/latest/download/{{target}}-{{arch}}.json
so 3.1 asks for windows-x86_64.json, linux-x86_64.json or darwin-aarch64.json.

Keys follow the updater plugin: "<os>-<arch>-<installer>" is tried first, then
"<os>-<arch>". The plain key points at the default installer for that system.

Android has no updater plugin: the app reads android.json (app_update.rs), with
the link, size and SHA-256 of the APK for each CPU. Its APKs are signed with the
Android key, so they have no ".sig".
"""

import base64
import datetime
import hashlib
import json
import os
import re
import sys

# (filename pattern, os, installer, is the default for that os)
KINDS = [
    (r"-setup\.exe$", "windows", "nsis", True),
    (r"\.msi$", "windows", "msi", False),
    (r"\.AppImage$", "linux", "appimage", True),
    (r"\.deb$", "linux", "deb", False),
    (r"\.rpm$", "linux", "rpm", False),
    (r"\.app\.tar\.gz$", "darwin", "app", True),
]

ARCHES = [
    (r"(x64|x86_64|amd64)", "x86_64"),
    (r"(aarch64|arm64)", "aarch64"),
    (r"(x86|i686|i386)", "i686"),
]


def arch_of(name: str) -> str | None:
    for pattern, arch in ARCHES:
        if re.search(rf"[_.\-]{pattern}[_.\-]", name):
            return arch
    return None


def build(assets_dir: str, tag: str, version: str, repo: str, notes: str = "") -> dict:
    platforms: dict[str, dict[str, str]] = {}
    for name in sorted(os.listdir(assets_dir)):
        sig_path = os.path.join(assets_dir, name + ".sig")
        if name.endswith(".sig") or not os.path.isfile(sig_path):
            continue
        kind = next((k for k in KINDS if re.search(k[0], name)), None)
        arch = arch_of(name)
        if kind is None or arch is None:
            print(f"skip (unknown kind or arch): {name}", file=sys.stderr)
            continue
        _, system, installer, default = kind
        with open(sig_path, encoding="utf-8") as f:
            signature = f.read().strip()
        entry = {
            "signature": signature,
            "url": f"https://github.com/{repo}/releases/download/{tag}/{name}",
        }
        platforms[f"{system}-{arch}-{installer}"] = entry
        if default:
            platforms[f"{system}-{arch}"] = entry
    return {
        "version": version,
        "notes": notes or f"https://github.com/{repo}/releases/tag/{tag}",
        "pub_date": datetime.datetime.now(datetime.timezone.utc)
        .replace(microsecond=0)
        .isoformat()
        .replace("+00:00", "Z"),
        "platforms": platforms,
    }


# CPU as Rust names it (std::env::consts::ARCH) -> APK name ending
ANDROID_APKS = {
    "aarch64": "arm64-v8a",
    "arm": "armeabi-v7a",
    "x86_64": "universal",
    "x86": "universal",
}


def build_android(assets_dir: str, tag: str, version: str, repo: str) -> dict:
    platforms = {}
    for arch, abi in ANDROID_APKS.items():
        name = f"YTDL_{version}_{abi}.apk"
        with open(os.path.join(assets_dir, name), "rb") as f:
            data = f.read()
        platforms[arch] = {
            "url": f"https://github.com/{repo}/releases/download/{tag}/{name}",
            "sha256": hashlib.sha256(data).hexdigest(),
            "size": len(data),
        }
    return {"version": version, "platforms": platforms}


def key_id(minisign_b64: str) -> str:
    """Key ID of a Tauri pubkey or .sig (base64 of a minisign text file).

    The second line is base64 of: 2-byte algorithm, 8-byte key ID, key or
    signature. The ID is printed reversed in minisign's own comments.
    """
    text = base64.b64decode(minisign_b64.strip()).decode("utf-8")
    raw = base64.b64decode(text.splitlines()[1].strip())
    return raw[2:10][::-1].hex().upper()


def check_key(conf_path: str, sig_paths: list[str]) -> int:
    with open(conf_path, encoding="utf-8") as f:
        expected = key_id(json.load(f)["plugins"]["updater"]["pubkey"])
    bad = 0
    for path in sig_paths:
        with open(path, encoding="utf-8") as f:
            got = key_id(f.read())
        if got != expected:
            bad += 1
            print(f"::error::{os.path.basename(path)} is signed with key {got}, "
                  f"but the app trusts key {expected} (plugins.updater.pubkey). "
                  "Installed apps would reject this update.")
        else:
            print(f"ok {os.path.basename(path)}: key {got}")
    return 1 if bad or not sig_paths else 0


def main() -> int:
    if len(sys.argv) >= 3 and sys.argv[1] == "--check-key":
        return check_key(sys.argv[2], sys.argv[3:])
    if len(sys.argv) != 5:
        print(__doc__, file=sys.stderr)
        return 2
    assets_dir, tag, version, repo = sys.argv[1:]
    manifest = build(assets_dir, tag, version, repo)
    if not manifest["platforms"]:
        print("::error::No signed bundles found: was TAURI_SIGNING_PRIVATE_KEY set "
              "and createUpdaterArtifacts enabled?", file=sys.stderr)
        return 1
    text = json.dumps(manifest, indent=2)
    names = {"latest.json"}
    # One file per "<os>-<arch>" that installed apps request.
    names.update(f"{key}.json" for key in manifest["platforms"] if key.count("-") == 1)
    for out in sorted(names):
        with open(os.path.join(assets_dir, out), "w", encoding="utf-8") as f:
            f.write(text)
        print(f"wrote {out}")
    print(text)
    # A missing APK stops the release here: phones would not see the update
    android = json.dumps(build_android(assets_dir, tag, version, repo), indent=2)
    with open(os.path.join(assets_dir, "android.json"), "w", encoding="utf-8") as f:
        f.write(android)
    print(android)
    return 0


if __name__ == "__main__":
    sys.exit(main())
