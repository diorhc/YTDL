"""Run "tauri build" (or any command) with a usable updater signing key.

    python prepare_signing_key.py -- npm run tauri:build -- --config ...

Reads TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD from the
environment and runs the command with the values the build should use. The key
and password are passed only to that child process: they are never printed and
never written to $GITHUB_ENV, so later steps and the job log can't see them.

Why: minisign >=0.7.4,<=0.8.0 (used by Tauri CLI 2.x up to at least 2.10)
stores a key created with an empty password unencrypted but marks it as
encrypted ("Sc"). No password opens such a key, so the build fails with
"incorrect updater private key password". This script detects that case and
re-encrypts the same key with a random one-time password. The key itself (and
so the public key installed apps trust) does not change.

Key layout (minisign secret key, base64 inside base64):
  sig_alg[2] kdf_alg[2] chk_alg[2] salt[32] opslimit[8] memlimit[8]
  then 104 bytes, XORed with scrypt(password) when encrypted:
  key_id[8] secret_key[64] checksum[32], checksum = blake2b-256(sig_alg|key_id|sk)
"""

import base64
import hashlib
import os
import secrets
import shutil
import subprocess
import sys


def scrypt_stream(password: bytes, salt: bytes, ops: int, mem: int) -> bytes:
    # libsodium crypto_pwhash_scryptsalsa208sha256 parameter choice
    ops = max(ops, 32768)
    r = 8
    if ops < mem // 32:
        p = 1
        max_n = ops // (r * 4)
    else:
        max_n = mem // (r * 128)
    n_log2 = 1
    while n_log2 < 63 and (1 << n_log2) <= max_n // 2:
        n_log2 += 1
    if not ops < mem // 32:
        p = min((ops // 4) // (1 << n_log2), 0x3FFFFFFF) // r
    return hashlib.scrypt(password, salt=salt, n=1 << n_log2, r=r, p=p,
                          maxmem=1 << 30, dklen=104)


def parse(key_b64: str):
    lines = base64.b64decode(key_b64.strip()).decode("utf-8").splitlines()
    return lines[0], bytearray(base64.b64decode(lines[1].strip()))


def checksum_ok(raw: bytes, body: bytes) -> bool:
    expected = hashlib.blake2b(raw[0:2] + body[:8] + body[8:72], digest_size=32).digest()
    return expected == body[72:104]


def stored_unencrypted(key_b64: str) -> bool:
    _, raw = parse(key_b64)
    return raw[2:4] == b"Sc" and checksum_ok(raw, raw[54:158])


def encrypt(key_b64: str, password: bytes) -> str:
    """Re-encrypt a key stored unencrypted, keeping the same key and salt."""
    comment, raw = parse(key_b64)
    body = bytes(raw[54:158])
    ops = int.from_bytes(raw[38:46], "little")
    mem = int.from_bytes(raw[46:54], "little")
    stream = scrypt_stream(password, bytes(raw[6:38]), ops, mem)
    raw[54:158] = bytes(a ^ b for a, b in zip(body, stream))
    text = f"{comment}\n{base64.b64encode(bytes(raw)).decode()}\n"
    return base64.b64encode(text.encode()).decode()


def signing_env() -> "dict[str, str] | None":
    """Environment for the build, or None (after printing why) if the key is unusable."""
    key = os.environ.get("TAURI_SIGNING_PRIVATE_KEY", "").strip()
    if not key:
        print("::error::Secret TAURI_SIGNING_PRIVATE_KEY is missing. Add the private "
              "key that matches plugins.updater.pubkey in tauri.conf.json.")
        return None
    try:
        unencrypted = stored_unencrypted(key)
    except Exception:  # not base64 / not a minisign key
        print("::error::TAURI_SIGNING_PRIVATE_KEY is not a Tauri signing key.")
        return None

    env = dict(os.environ)
    if unencrypted:
        one_time = secrets.token_hex(24)
        env["TAURI_SIGNING_PRIVATE_KEY"] = encrypt(key, one_time.encode())
        env["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"] = one_time
        print("Key was saved without a password (minisign empty-password bug); "
              "re-encrypted with a one-time password for this build.")
    elif not env.get("TAURI_SIGNING_PRIVATE_KEY_PASSWORD"):
        print("::error::The signing key is password-protected: add the secret "
              "TAURI_SIGNING_PRIVATE_KEY_PASSWORD.")
        return None
    else:
        print("Key is password-protected; using TAURI_SIGNING_PRIVATE_KEY_PASSWORD.")
    return env


def main(argv: "list[str]") -> int:
    command = argv[1:]
    if command and command[0] == "--":
        command = command[1:]
    if not command:
        print("usage: prepare_signing_key.py -- <build command...>", file=sys.stderr)
        return 2
    env = signing_env()
    if env is None:
        return 1
    sys.stdout.flush()
    # npm is npm.cmd on Windows: resolve it so no shell is needed
    executable = shutil.which(command[0]) or command[0]
    return subprocess.call([executable, *command[1:]], env=env)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
