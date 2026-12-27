#!/usr/bin/env python3
"""Sign and submit a pool-funding claim with the key that owns the AppChain.

Why this exists
---------------
The owner of AppChain #1 and #3 is the wallet in the UltraVerse phone app: a 32-byte seed encrypted in the
Android Keystore. There is no key file for `appchain-cli` to point at, and the portal signs with a browser wallet,
which is a different key. So a claim has no path to the owner's signature from either tool.

**This script is a stopgap, not the destination.** The correct long-term arrangement is for the phone — the only
place the key already lives — to sign a `pool-fund` proof, in the app, as it signs a transfer today. Until that
exists, this reproduces the phone's derivation on a host that is not the phone, which is a real widening of where
the secret lives.

How the phrase is handled
-------------------------
* Only a **path** is accepted, never the phrase itself: a command line is visible in `ps` to every user on the box
  and is written to shell history. The path is not a secret; the phrase never touches argv.
* The phrase file must be mode `0600` and must live **outside** the git worktree. Both are checked, not assumed: a
  phrase in a checkout is one `git add -A` away from being committed, and 0644 gives it to every user on the host.
* Core dumps are disabled for this process (`RLIMIT_CORE = 0`), so a crash cannot spill the derived key to disk.
* The phrase is normalised into a `bytearray` and zeroed after the seed is derived. This is best effort: CPython
  strings are immutable, so the decoded copies cannot be scrubbed with certainty. Run it as its own short-lived
  process, not inside a REPL or a shared shell.
* Nothing here prints the phrase, the seed or the secret key. `--dry-run` prints the public address and the digest.

Derivation, transcribed from `WalletCrypto.kt` and `website/src/lib/wallet-crypto.ts`:

    phrase   --NFKD, lower, single spaces--> BIP39 PBKDF2-HMAC-SHA512(salt "mnemonic", 2048 rounds, 64 bytes)
    seed     = SHA3-256("UltraNet/Dilithium5/keygen/v1" || bip39Seed)
    keys     = pqc.sign.dilithium5.keypair(seed)      # the seeded PQClean keygen the app calls
    address  = SHA3-256(public_key)                    # src/lib.rs:157, address_from_public_key

`--self-test` checks that against the repository's own known answers
(`WalletCryptoParityTest.bip39AndUltraNetSeedMatchWebsiteKnownAnswer` and `...SignatureMatchWebsiteWasm`).

What it will not do
-------------------
It sends no transfer. It proposes no policy and enables no payout: a claim records a deposit that already happened.
It refuses to sign unless the address it derived is the chain's recorded owner, so a mistyped phrase cannot spend a
nonce on a proof the service will refuse.

Run it with the repository venv: `python3` on this host has no `pqc`.
"""

from __future__ import annotations

import argparse
import email.utils
import hashlib
import json
import os
import resource
import secrets
import struct
import subprocess
import sys
import time
import unicodedata
import urllib.error
import urllib.request

try:
    from pqc.sign import dilithium5
except ImportError:  # pragma: no cover - the message is the point
    sys.exit("pqc is not importable. Run this with the repository venv: venv/bin/python scripts/pool-claim-sign.py …")

DEFAULT_API = "https://api.ultranetwork.cc"
DEFAULT_CHAIN = 3
DEFAULT_GAME = "530bc94d06453de7d659cf0c5ca53487"  # UltraChess runtime id, not the listing id
KEY_DERIVATION_DOMAIN = b"UltraNet/Dilithium5/keygen/v1"
USER_AGENT = "UltraNet-pool-claim-sign/1.1"

SELF_TEST_PHRASE = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
SELF_TEST_SEED = "86b21c2b9e5d6e4f6d71f324da1db33565ece8c86448a1eb1592a5271aae2847"
SELF_TEST_ADDRESS = "225f3c24df3c9a598d8484def6572a12eebea04a5ba9aa0955062332f916d118"
SELF_TEST_SIGNATURE_SHA3 = "66c597479c3ddd779487af1e701184066f9b887089fa7a4ee564581f72210223"

EXIT_OK = 0
EXIT_REFUSED = 2
EXIT_SELF_TEST = 3
EXIT_NOT_OWNER = 4
EXIT_USAGE = 5


def no_core_dumps() -> None:
    """A crash in this process must not leave the secret key in a core file."""
    try:
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    except (ValueError, OSError):  # pragma: no cover - platform dependent
        pass


def normalize_phrase(raw: bytes) -> bytearray:
    """BIP39 normalization: NFKD, trimmed, lowercased, single spaces. Returned as bytes that can be zeroed."""
    text = raw.decode("utf-8").strip().lower()
    normalized = " ".join(unicodedata.normalize("NFKD", text).split())
    del text
    if not normalized:
        raise SystemExit("The phrase file is empty.")
    return bytearray(normalized.encode("utf-8"))


def derive_seed(phrase: bytes) -> bytes:
    bip39 = hashlib.pbkdf2_hmac("sha512", phrase, b"mnemonic", 2048, 64)
    return hashlib.sha3_256(KEY_DERIVATION_DOMAIN + bip39).digest()


def derive_identity(phrase: bytes) -> tuple[bytes, bytes, str]:
    """(public_key, secret_key, address) for the key the phrase names."""
    seed = derive_seed(phrase)
    public_key, secret_key = dilithium5.keypair(seed)
    return public_key, secret_key, hashlib.sha3_256(public_key).hexdigest()


def lp(part: str) -> bytes:
    raw = part.encode("utf-8")
    return struct.pack("<I", len(raw)) + raw


def admin_digest(chain_id: int, game_id: str, tx_hash: str, nonce: str, timestamp: int) -> bytes:
    """`catalog::admin_digest` for `pool-fund`: the transaction hash is the v1 `name`, the rest is empty."""
    h = hashlib.sha3_256()
    h.update(b"UltraNet/game-admin/v1")
    h.update(lp("pool-fund"))
    h.update(struct.pack("<I", chain_id))
    for part in (game_id, tx_hash, "", "", nonce):
        h.update(lp(part))
    h.update(struct.pack("<Q", timestamp))
    return h.digest()


def request(path: str, api: str, body: dict | None = None) -> tuple[int, dict, dict]:
    """One call to the games/node API. Returns (status, json body, headers); a refusal is data, not an exception."""
    data = None if body is None else json.dumps(body).encode("utf-8")
    headers = {"Accept": "application/json", "User-Agent": USER_AGENT}
    if data is not None:
        headers["Content-Type"] = "application/json"
    call = urllib.request.Request(f"{api}{path}", data=data, headers=headers, method="POST" if data else "GET")
    try:
        with urllib.request.urlopen(call, timeout=25) as answer:
            return answer.status, json.loads(answer.read() or b"{}"), dict(answer.headers)
    except urllib.error.HTTPError as refusal:
        payload = refusal.read()
        try:
            parsed = json.loads(payload or b"{}")
        except ValueError:
            parsed = {"raw": payload[:200].decode("utf-8", "replace")}
        return refusal.code, parsed, dict(refusal.headers)


def chain_owner(api: str, chain_id: int) -> tuple[str | None, int | None]:
    """The ledger's owner of `chain_id`, and the service's own clock for the timestamp."""
    status, payload, headers = request("/api/appchain/overview", api)
    if status != 200:
        raise SystemExit(f"Could not read the AppChain ledger (HTTP {status}): {payload}")
    owner = next((chain.get("owner") for chain in payload.get("chains", []) if chain.get("id") == chain_id), None)
    if not owner:
        raise SystemExit(f"The ledger reports no chain #{chain_id}.")
    stamp = None
    if headers.get("Date"):
        try:
            stamp = int(email.utils.parsedate_to_datetime(headers["Date"]).timestamp())
        except (TypeError, ValueError):
            stamp = None
    return owner, stamp


def guard_phrase_file(path: str) -> None:
    """Refuse a phrase file that other users can read, or that a commit could sweep up."""
    resolved = os.path.realpath(os.path.expanduser(path))
    try:
        mode = os.stat(resolved).st_mode
    except OSError as problem:
        raise SystemExit(f"The phrase file could not be read: {problem}")
    if mode & 0o077:
        raise SystemExit(
            f"{resolved} is readable by group or others (mode {mode & 0o777:04o}). Set it to 0600 first:\n"
            f"  chmod 600 {resolved}"
        )
    try:
        root = subprocess.run(
            ["git", "-C", os.path.dirname(resolved), "rev-parse", "--show-toplevel"],
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        root = None
    if root is not None and root.returncode == 0:
        worktree = os.path.realpath(root.stdout.strip())
        if resolved == worktree or resolved.startswith(worktree + os.sep):
            raise SystemExit(
                f"{resolved} is inside the git worktree at {worktree}. A phrase there is one `git add -A` away from\n"
                "being committed. Keep it outside the repository, for example at ~/owner.phrase."
            )


def self_test() -> int:
    phrase = bytearray(SELF_TEST_PHRASE.encode())
    try:
        public_key, secret_key, address = derive_identity(phrase)
        seed_hex = derive_seed(phrase).hex()
    finally:
        phrase[:] = b"\x00" * len(phrase)
    signature = dilithium5.sign(bytes(range(32)), secret_key)
    signature_sha3 = hashlib.sha3_256(signature).hexdigest()
    checks = (
        ("seed", seed_hex, SELF_TEST_SEED),
        ("address", address, SELF_TEST_ADDRESS),
        ("signature sha3", signature_sha3, SELF_TEST_SIGNATURE_SHA3),
    )
    ok = True
    for label, got, want in checks:
        verdict = "MATCH" if got == want else f"MISMATCH (want {want})"
        ok = ok and got == want
        print(f"  {label:16s} {verdict}")
    print("self-test:", "PASS" if ok else "FAIL — this machine's keygen is not the one the node uses")
    return EXIT_OK if ok else EXIT_SELF_TEST


def main() -> int:
    parser = argparse.ArgumentParser(description="Sign and submit a pool-funding claim with the chain owner's key.")
    parser.add_argument("--self-test", action="store_true", help="check the derivation against the repo's known answer")
    parser.add_argument("--phrase-file", help="path to a 0600 file outside the repo holding the recovery phrase")
    parser.add_argument("--tx", help="64 lowercase hex characters: the confirmed L1 transfer")
    parser.add_argument("--chain-id", type=int, default=DEFAULT_CHAIN)
    parser.add_argument("--game-id", default=DEFAULT_GAME)
    parser.add_argument("--api", default=DEFAULT_API)
    parser.add_argument("--dry-run", action="store_true", help="print the derived address and digest, sign nothing")
    args = parser.parse_args()

    no_core_dumps()

    if args.self_test:
        return self_test()

    if not args.phrase_file or not args.tx:
        parser.error("--phrase-file and --tx are required (or pass --self-test)")
    tx_hash = args.tx.strip()
    if len(tx_hash) != 64 or any(character not in "0123456789abcdef" for character in tx_hash):
        print("The transaction hash must be 64 lowercase hex characters.", file=sys.stderr)
        return EXIT_USAGE

    guard_phrase_file(args.phrase_file)
    with open(os.path.realpath(os.path.expanduser(args.phrase_file)), "rb") as handle:
        raw = handle.read()
    phrase = normalize_phrase(raw)
    del raw
    try:
        public_key, secret_key, address = derive_identity(phrase)
    finally:
        phrase[:] = b"\x00" * len(phrase)

    owner, server_stamp = chain_owner(args.api, args.chain_id)
    print(f"derived address : {address}")
    print(f"chain #{args.chain_id} owner : {owner}")
    if address != owner:
        print(
            "\nThis phrase does not name the chain's owner, so a claim signed with it would be refused with 403 and\n"
            "nothing recorded. Nothing was signed. Check the phrase, or the chain — not the service.",
            file=sys.stderr,
        )
        return EXIT_NOT_OWNER

    nonce = secrets.token_hex(16)
    timestamp = server_stamp if server_stamp else int(time.time())
    skew = abs(timestamp - int(time.time()))
    if skew > 120:
        print(f"note: the service's clock is {skew}s from this host; using the service's time.", file=sys.stderr)

    digest = admin_digest(args.chain_id, args.game_id, tx_hash, nonce, timestamp)
    print(f"pool            : {args.game_id}")
    print(f"tx              : {tx_hash}")
    print(f"timestamp       : {timestamp} (service clock)")
    print(f"digest          : {digest.hex()}")

    if args.dry_run:
        print("\ndry run: the digest above is what would be signed. Nothing was signed, nothing was sent.")
        return EXIT_OK

    signature = dilithium5.sign(digest, secret_key)
    body = {
        "tx_hash": tx_hash,
        "nonce": nonce,
        "timestamp": timestamp,
        "public_key": public_key.hex(),
        "signature": signature.hex(),
    }
    status, answer, _ = request(f"/api/games/pools/{args.game_id}/funding", args.api, body)
    del secret_key, body

    code = answer.get("code")
    message = answer.get("message")
    if status == 200 and answer.get("success"):
        print("\nclaimed.")
        for field in ("funded", "reserved", "paid", "withdrawn", "fees_reserved", "fees_paid", "available"):
            print(f"  {field:14s} {answer.get(field)}")
        print(f"  receipt        tx {tx_hash} at {timestamp}, nonce {nonce}")
        return EXIT_OK

    print(f"\nrefused: HTTP {status} · {code}", file=sys.stderr)
    print(f"  {message}", file=sys.stderr)
    lowered = (message or "").lower()
    if code == "game_id_conflict":
        print("  this hash already funded this pool; nothing further to do — read the pool instead.", file=sys.stderr)
    elif code == "not_found" and "transaction" in lowered:
        print("  the ledger has no such transaction on this chain yet; a claim needs it confirmed.", file=sys.stderr)
    elif code == "invalid_request" and "confirm" in lowered:
        print("  the transaction is still pending; wait for a block.", file=sys.stderr)
    elif code == "forbidden":
        print("  the ledger disagrees about who sent or received that transfer.", file=sys.stderr)
    return EXIT_REFUSED


if __name__ == "__main__":
    sys.exit(main())
