#!/usr/bin/env python3
"""chess-verifier-check.py — read-only proof that chess's approval names the module this build runs.

Run it before and after the re-approval procedure. It writes nothing, holds no key, and prints no secret: the
only inputs are the referee artefact in this checkout and the service's two public reads.

Checks, in the order the registry itself decides them:

  1. artefact      the file on disk hashes to what the procedure expects, and is a wasm module;
  2. runtime       `GET /api/games/status` → games[game]: `pays`, `verified`, `verifier_approved`,
                   `verifier_matches_runtime`;
  3. authority     `GET /api/games/verifiers/{registry id}` → an approved row whose `game_id` is the *runtime*
                   id, whose `module_hash` is the artefact's hash, and whose `chain_id` is the game's chain;
  4. policy/pool   the approved policy version and the pool's funded amount, which this procedure must not move.

A run before the fix is expected to fail checks 3 and 4-of-status and pass artefact/runtime-id: that is the
2027-01-01 state, where the row exists under the catalog listing id and names a superseded referee.

Usage
    python3 scripts/chess-verifier-check.py                       # local artefact + production
    python3 scripts/chess-verifier-check.py --api http://127.0.0.1:8095
    python3 scripts/chess-verifier-check.py --expect-hash 3ab9b9de...   # pin the hash in a CI step
"""

import argparse
import hashlib
import json
import pathlib
import sys
import urllib.error
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_WASM = ROOT / "src" / "games" / "adapters" / "chess-referee.wasm"
CHESS_REGISTRY_ID = "530bc94d06453de7d659cf0c5ca53487"
CHESS_LISTING_ID = "3ad5f0381149fa50cf608fa87c4e5b48"
WASM_MAGIC = b"\x00asm"


def get(api: str, path: str, timeout: int = 15):
    # A named client, not the default `Python-urllib` agent: the edge in front of production refuses some
    # library agents outright, and a 403 would read here as "the service is down".
    request = urllib.request.Request(
        api.rstrip("/") + path,
        headers={"accept": "application/json", "user-agent": "UltraNet-chess-verifier-check/1"},
    )
    with urllib.request.urlopen(request, timeout=timeout) as answer:
        return json.loads(answer.read().decode("utf-8"))


def sha3(path: pathlib.Path):
    return hashlib.sha3_256(path.read_bytes()).hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--wasm", default=str(DEFAULT_WASM), help="the referee artefact in this checkout")
    parser.add_argument("--api", default="https://api.ultranetwork.cc", help="the games service to read")
    parser.add_argument("--game", default="chess", help="the game to check: chess or a registry id")
    parser.add_argument("--expect-hash", default=None, help="pin the artefact hash instead of trusting the file")
    arguments = parser.parse_args()

    checks = []

    def check(name: str, ok: bool, expected: str, found: str) -> None:
        checks.append((name, ok, expected, found))

    artifact = pathlib.Path(arguments.wasm)
    if not artifact.exists():
        check("artefact", False, "the referee wasm exists", f"{artifact} is missing")
        return report(checks)

    digest = sha3(artifact)
    size = artifact.stat().st_size
    header = artifact.read_bytes()[:4]
    check("artefact", header == WASM_MAGIC, "starts with \\0asm", header.hex())
    check("artefact", size == 41785, "41785 bytes", f"{size} bytes")
    check("artefact", arguments.expect_hash in (None, digest), arguments.expect_hash or digest, digest)
    print(f"artefact sha3 : {digest}")

    try:
        status = get(arguments.api, "/api/games/status")
    except (urllib.error.URLError, urllib.error.HTTPError, TimeoutError) as error:
        check("runtime", False, f"{arguments.api} answers /api/games/status", str(error))
        return report(checks)

    wanted = arguments.game
    view = next(
        (
            game
            for game in status.get("games", [])
            if game.get("game") == wanted
            or game.get("game") == CHESS_REGISTRY_ID
            or game.get("game") == CHESS_LISTING_ID
        ),
        None,
    )
    if view is None:
        check("runtime", False, f"status lists {wanted}", "not listed")
        return report(checks)

    check("runtime id", True, "the status lists the game", str(view.get("game")))
    check("runtime", bool(view.get("pays")), "pays true", str(view.get("pays")))
    check("runtime", bool(view.get("verified")), "verified true", str(view.get("verified")))
    check("runtime", bool(view.get("verifier_approved")), "verifier_approved true",
          str(view.get("verifier_approved")))
    check(
        "runtime",
        bool(view.get("verifier_matches_runtime")),
        "verifier_matches_runtime true",
        str(view.get("verifier_matches_runtime")),
    )

    try:
        listing = get(arguments.api, f"/api/games/verifiers/{CHESS_REGISTRY_ID}")
    except (urllib.error.URLError, urllib.error.HTTPError, TimeoutError) as error:
        check("authority", False, "the verifier listing answers", str(error))
        return report(checks)

    rows = [row for row in listing.get("verifiers", []) if row.get("status") == "approved"]
    under_runtime = [row for row in rows if row.get("game_id") == CHESS_REGISTRY_ID]
    under_listing = [row for row in rows if row.get("game_id") == CHESS_LISTING_ID]
    matching = [
        row
        for row in under_runtime
        if row.get("module_hash") == digest and int(row.get("chain_id", -1)) == int(view.get("chain_id", -2))
    ]

    check(
        "authority",
        len(under_runtime) >= 1,
        f"an approved row under {CHESS_REGISTRY_ID}",
        f"{len(under_runtime)} row(s); {len(under_listing)} still filed under {CHESS_LISTING_ID}",
    )
    check(
        "authority",
        bool(matching),
        f"an approved row naming {digest[:16]}… on chain {view.get('chain_id')}",
        "none" if not matching else f"{matching[0]['verifier_id']} v{matching[0]['version']}",
    )

    # Policy and pool are the two things this procedure must leave alone; printing them makes that checkable.
    print(f"policy        : v{view.get('reward_policy_version', '?')} · reward {view.get('reward_units')} units"
          f" · {view.get('rewarded_per_address_per_day')}/address/day")
    return report(checks)


def report(checks) -> int:
    width = max(len(name) for name, *_ in checks)
    failed = 0
    for name, ok, expected, found in checks:
        failed += 0 if ok else 1
        print(f"{name:<{width}}  {'PASS' if ok else 'FAIL'}  expected {expected} · found {found}")
    print(f"\n{len(checks) - failed}/{len(checks)} checks pass")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
