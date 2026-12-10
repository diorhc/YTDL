"""Make the updater signing key usable by "tauri build" in CI.

Reads TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD from the
environment and appends the values the build should use to $GITHUB_ENV.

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


def main() -> int:
    key = os.environ.get("TAURI_SIGNING_PRIVATE_KEY", "").strip()
    password = os.environ.get("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", "")
    if not key:
        print("::error::Secret TAURI_SIGNING_PRIVATE_KEY is missing. Add the private "
              "key that matches plugins.updater.pubkey in tauri.conf.json.")
        return 1
    try:
        unencrypted = stored_unencrypted(key)
    except Exception as e:  # not base64 / not a minisign key
        print(f"::error::TAURI_SIGNING_PRIVATE_KEY is not a Tauri signing key ({e}).")
        return 1

    if unencrypted:
        password = secrets.token_hex(24)
        key = encrypt(key, password.encode())
        print("Key was saved without a password (minisign empty-password bug); "
              "re-encrypted with a one-time password for this job.")
    elif not password:
        print("::error::The signing key is password-protected: add the secret "
              "TAURI_SIGNING_PRIVATE_KEY_PASSWORD.")
        return 1
    else:
        print("Key is password-protected; using TAURI_SIGNING_PRIVATE_KEY_PASSWORD.")

    print(f"::add-mask::{password}")
    print(f"::add-mask::{key}")
    out = os.environ.get("GITHUB_ENV")
    if not out:
        print("GITHUB_ENV is not set; nothing written.", file=sys.stderr)
        return 0
    with open(out, "a", encoding="utf-8") as f:
        f.write(f"TAURI_SIGNING_PRIVATE_KEY={key}\n")
        f.write(f"TAURI_SIGNING_PRIVATE_KEY_PASSWORD={password}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
