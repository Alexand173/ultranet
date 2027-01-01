#!/usr/bin/env python3
"""p32-chess-submit.py — assemble the signed body `POST /api/games/verifiers` reads.

The package generator produces everything except the four fields only a wallet can supply
(`nonce`, `timestamp`, `public_key`, `signature`). This script takes the digest an owner signed, proves
that it is the digest of *this* package at *that* nonce and timestamp, and only then writes the body.

It holds no key and signs nothing. That is the point: the private key stays with whoever owns it, and this
script's only job is to make sure the thing that was signed is the thing that gets posted.

**Why the check exists.** A submission's digest is SHA3-256 over sixteen fields in a fixed order, and the
service checks the signature against a digest it recomputes from the body. If the nonce or the timestamp in
the body differs by one character from the ones used to sign, the signature verifies against nothing and the
service answers `401 proof_invalid` — with no indication of which field moved. Recomputing the digest from
the body and comparing it with the one that was signed turns that silence into a refusal that says what is
wrong, before anything leaves the machine.

**What it checks, in order**

  1. the committed package is the generator's output (`p32-chess-package.py --check`), so a stale package is
     not signed into a submission;
  2. the nonce is what the service accepts: 16 to 64 lowercase hex characters (`catalog::check_nonce`);
  3. the timestamp is inside the service's proof window: `PROOF_WINDOW_SECONDS = 300`, measured on the
     service's clock, so a large skew between hosts is surfaced here rather than as `401` later;
  4. the two key fields are hex of the sizes this chain's Dilithium-5 uses (2592 and 4627 bytes);
  5. the recomputed digest equals the one that was handed in — the whole reason this file exists.

Usage
    # 1. decide the nonce and timestamp, and take the digest
    python3 scripts/p32-chess-package.py --digest <nonce> $(date +%s)

    # 2. sign that digest with the owner key (any signer; here the vendored Dilithium-5)
    #    sig = dilithium5.sign(bytes.fromhex(digest), secret_key)

    # 3. assemble, and optionally post
    python3 scripts/p32-chess-submit.py \
        --digest <the 64 hex printed above> \
        --nonce <nonce> --timestamp <the same timestamp> \
        --public-key <hex or file> --signature <hex or file> \
        [--post https://games.example/api/games/verifiers]

The body is written to `deploy/games-gate2/p3-2/submission-signed.json`, which is **not** committed: it is
one signed request for one moment in time, not evidence. The unsigned package next to it stays the record.
"""

import argparse
import hashlib
import importlib.util
import json
import pathlib
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
GENERATOR = ROOT / "scripts" / "p32-chess-package.py"
PACKAGE_DIR = ROOT / "deploy" / "games-gate2" / "p3-2"
BODY_PATH = PACKAGE_DIR / "submission-body.json"
SIGNED_PATH = PACKAGE_DIR / "submission-signed.json"

# From the service, not invented here.
NONCE_MIN_CHARS, NONCE_MAX_CHARS = 16, 64  # catalog::check_nonce
PROOF_WINDOW_SECONDS = 300  # catalog::PROOF_WINDOW_SECONDS
PUBLIC_KEY_BYTES = 2592  # tools/pqclean_dilithium5/pqc/sign/dilithium5.py
SIGNATURE_BYTES = 4627

WALLET_FIELDS = ("nonce", "timestamp", "public_key", "signature")


def refuse(message: str) -> "SystemExit":
    return SystemExit(f"refused: {message}")


def load_generator():
    """The generator module, imported rather than re-implemented.

    `submit_digest` and the commitment are the one place the order and the widths live. Importing keeps a
    second copy from drifting; the module computes its texts at import and writes nothing unless it is run.
    """
    spec = importlib.util.spec_from_file_location("p32_chess_package", GENERATOR)
    if spec is None or spec.loader is None:
        raise refuse(f"{GENERATOR} is not importable")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def read_hex_argument(value: str, what: str) -> str:
    """Hex, or a path to a file holding it. Whitespace (including the trailing newline) is ignored."""
    candidate = pathlib.Path(value)
    if candidate.is_file():
        value = candidate.read_text()
    cleaned = "".join(value.split())
    if not cleaned:
        raise refuse(f"{what} is empty")
    if not re.fullmatch(r"[0-9a-fA-F]+", cleaned):
        raise refuse(f"{what} must be hex; use a file or the hex string itself, never a path that does not exist")
    if len(cleaned) % 2:
        raise refuse(f"{what} is an odd number of hex characters")
    return cleaned.lower()


def check_package_is_current() -> None:
    """The committed package must be what the generator produces on this commit."""
    completed = subprocess.run(
        [sys.executable, str(GENERATOR), "--check"],
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        raise refuse(
            "the committed package is stale, so there is nothing worth signing:\n"
            f"{(completed.stderr or completed.stdout).strip()}\n"
            "run python3 scripts/p32-chess-package.py first"
        )


def check_nonce(nonce: str) -> None:
    if not (NONCE_MIN_CHARS <= len(nonce) <= NONCE_MAX_CHARS) or not re.fullmatch(r"[0-9a-f]+", nonce):
        raise refuse(
            f"the nonce must be {NONCE_MIN_CHARS} to {NONCE_MAX_CHARS} lowercase hex characters; "
            f"this one is {len(nonce)} character(s): {nonce!r}"
        )


def check_timestamp(timestamp: int, now: int, window: int) -> None:
    skew = timestamp - now
    if abs(skew) > window:
        direction = "ahead of" if skew > 0 else "behind"
        raise refuse(
            f"the timestamp is {abs(skew)}s {direction} this machine's clock and the service's window is "
            f"{window}s. The service measures it against its own clock, so a host that is behind refuses a "
            f"proof that looks current here. Sign again with a fresh timestamp (`date +%s`)."
        )
    if abs(skew) > window // 2:
        print(
            f"note: the timestamp is {abs(skew)}s off this machine's clock; it is inside the window, but "
            f"sign close to the moment you post",
            file=sys.stderr,
        )


def check_key_sizes(public_key: str, signature: str) -> None:
    key_bytes, signature_bytes = len(public_key) // 2, len(signature) // 2
    if key_bytes != PUBLIC_KEY_BYTES:
        print(
            f"note: the public key is {key_bytes} bytes; this chain's Dilithium-5 uses {PUBLIC_KEY_BYTES}",
            file=sys.stderr,
        )
    if signature_bytes != SIGNATURE_BYTES:
        print(
            f"note: the signature is {signature_bytes} bytes; this chain's Dilithium-5 uses "
            f"{SIGNATURE_BYTES}",
            file=sys.stderr,
        )


def post(url: str, body: bytes) -> tuple[int, str]:
    """One request, no retries: the same signed proof posted twice is two submissions of one nonce."""
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme not in ("http", "https"):
        raise refuse(f"the post target must be http or https, not {parsed.scheme or 'a bare path'}")
    if parsed.scheme == "http" and parsed.hostname not in ("127.0.0.1", "::1", "localhost"):
        raise refuse(
            "a signed proof over plain http is refused for anything but a loopback address; "
            "post to https, or to 127.0.0.1 for a local service"
        )
    request = urllib.request.Request(
        url,
        data=body,
        method="POST",
        headers={"Content-Type": "application/json", "Accept": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return response.status, response.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode("utf-8", "replace")
    except urllib.error.URLError as error:
        raise SystemExit(f"the service could not be reached at {url}: {error.reason}")


def main() -> int:
    parser = argparse.ArgumentParser(
        description="assemble (and optionally post) the signed verifier submission for Ultra Chess",
    )
    parser.add_argument("--digest", required=True, help="the 32-byte digest that was signed, hex")
    parser.add_argument("--nonce", required=True, help="the nonce used for that digest, 16-64 lowercase hex")
    parser.add_argument("--timestamp", required=True, type=int, help="the timestamp used for that digest")
    parser.add_argument("--public-key", required=True, help="Dilithium-5 public key, hex or a file holding it")
    parser.add_argument("--signature", required=True, help="signature over the digest, hex or a file holding it")
    parser.add_argument("--out", default=str(SIGNED_PATH), help="where to write the body")
    parser.add_argument("--post", default=None, help="POST the body here once it is assembled")
    parser.add_argument("--print-body", action="store_true", help="print the body to stdout, write nothing")
    parser.add_argument("--window", type=int, default=PROOF_WINDOW_SECONDS, help="the proof window to apply")
    parser.add_argument(
        "--now",
        type=int,
        default=None,
        help="treat this as the current time; for checking a proof against another host's clock",
    )
    arguments = parser.parse_args()

    nonce = "".join(arguments.nonce.split()).lower()
    given_digest = "".join(arguments.digest.split()).lower()
    if not re.fullmatch(r"[0-9a-f]{64}", given_digest):
        raise refuse("--digest is not 32 bytes of hex")

    check_package_is_current()
    check_nonce(nonce)
    now = arguments.now if arguments.now is not None else int(time.time())
    check_timestamp(arguments.timestamp, now, arguments.window)

    public_key = read_hex_argument(arguments.public_key, "--public-key")
    signature = read_hex_argument(arguments.signature, "--signature")
    check_key_sizes(public_key, signature)

    generator = load_generator()
    # Exactly what the generator's own `--digest` mode prints, from the same manifest row.
    manifest = json.loads((PACKAGE_DIR / "manifest.json").read_text())
    submission = manifest["submission"]
    expected_digest = generator.submit_digest(submission, nonce, arguments.timestamp).hex()
    if expected_digest != given_digest:
        raise refuse(
            "the digest handed in is not this package at that nonce and timestamp, so the signature would be "
            "checked against a different digest and refused as `401 proof_invalid`:\n"
            f"  signed:   {given_digest}\n"
            f"  expected: {expected_digest}\n"
            "the nonce and the timestamp must be the pair the digest was signed with"
        )

    body = json.loads(BODY_PATH.read_text())
    for field in WALLET_FIELDS:
        if body.get(field):
            print(f"note: the package carried a `{field}`; it is replaced by the one supplied", file=sys.stderr)
    body["nonce"] = nonce
    body["timestamp"] = arguments.timestamp
    body["public_key"] = public_key
    body["signature"] = signature

    rendered = json.dumps(body, indent=2, ensure_ascii=False) + "\n"
    encoded = rendered.encode()

    print(f"package    version {body['version']}, {len(body['test_vectors'])} vectors, "
          f"module {body['module_hash'][:16]}…, {body['input_schema']}")
    print(f"digest     {expected_digest}  (the one that was signed)")
    print(f"nonce      {nonce}  timestamp {arguments.timestamp}  ({arguments.timestamp - now:+d}s vs this clock)")
    print(f"key        {len(public_key) // 2} bytes  signature {len(signature) // 2} bytes")
    print(f"body       {len(encoded)} bytes  sha256 {hashlib.sha256(encoded).hexdigest()}")

    if arguments.print_body:
        sys.stdout.write(rendered)
        return 0

    out = pathlib.Path(arguments.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(encoded)
    print(f"wrote      {out.relative_to(ROOT) if out.is_relative_to(ROOT) else out}  (not committed)")

    if arguments.post:
        status, text = post(arguments.post, encoded)
        print(f"post       {arguments.post} -> {status}")
        if text:
            print(text.rstrip())
        try:
            answer = json.loads(text)
        except json.JSONDecodeError:
            answer = None
        # The register answers the row flat, with `verifier_id` at the top level — not nested under `verifier`, and
        # with `class` rather than `verifier_class`. Reading it the old way printed no next step at all, which is the
        # one moment an operator needs the id.
        verifier_id = answer.get("verifier_id") if isinstance(answer, dict) else None
        if 200 <= status < 300 and verifier_id:
            # The host CLI is the approval path: the operator token is deliberately not on the wire here.
            print("\nnext: approve it from the host, with an address that is not the submitter's —")
            print(f"  ultranet-games verifier-approve --id {verifier_id} "
                  f"--module src/games/adapters/chess-referee.wasm --operator <approver address>")
        elif status == 401:
            print("\n401: the signature does not verify over the digest the service recomputed. The digest "
                  "check above passed, so the two causes left are the wrong key and a signature over the "
                  "digest's hex rather than its bytes.", file=sys.stderr)
        elif status == 403:
            print("\n403: the signature verifies, and the signer is not the current owner of the AppChain. "
                  "`authorize_digest` reads the owner live from the ledger, so the key must be it.", file=sys.stderr)
        if not (200 <= status < 300):
            return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
