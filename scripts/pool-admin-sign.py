#!/usr/bin/env python3
"""pool-admin-sign.py — build the owner-signed bodies the pool endpoints read.

It signs and prints. It never posts, never writes to the network, and holds no key of its own: you point it at a
key file, it derives the public key, and it refuses to sign unless the address that key derives is the current
chain owner recorded below.

Why the refusal matters: `authorize_digest` verifies the signature and then asks the *ledger* who owns the chain
now. A signature from any other key verifies fine and is then refused with `403 only the current owner of
AppChain #N may do that`. Signing with the wrong wallet therefore costs a request and teaches nothing, so the
address is checked here first.

The digest is the node's own, not a re-derivation of the prose in the runbook:

    SHA3-256(
      "UltraNet/game-admin/v1"
      || lp(action) || u32le(chain_id) || lp(game_id)
      || lp(name) || lp(description) || lp(status)
      || lp(nonce) || u64le(timestamp)
    )
    lp(x) = u32le(len(x)) || x

For `pool-fund`, `name` is the confirmed L1 transaction hash; for `policy-propose`, `name` is the pipe-separated
summary; `description` and `status` are empty for both. `src/games/catalog.rs::admin_digest` is the authority; if
this file and that function ever disagree, that function wins.

The signing key must be the **current L1 owner** of the chain, and the operator token is not a substitute for it.
Signing is not funding: nothing is credited until the claim is posted and accepted.

Usage
  python3 scripts/pool-admin-sign.py grid policy   --seed-file ~/.owner-seed
  python3 scripts/pool-admin-sign.py grid fund     --tx-hash <64 hex> --seed-file ~/.owner-seed
  python3 scripts/pool-admin-sign.py chess policy  --seed-file ~/.owner-seed

Key material, two accepted shapes, never as an argument:
  --seed-file   a file holding the 32-byte Dilithium-5 seed, hex
  --key-file    a JSON object with "secret_key" and "public_key" (the sovereign_keys.json shape), hex

A 12-word recovery phrase is *not* accepted here. Deriving the seed from a phrase uses BIP39 plus a domain
separator (`deriveDilithiumSeedFromPhrase`), which this script does not reimplement; exporting the seed is
safer than a second implementation of it. Never paste a phrase into a command line.

Post the printed body immediately: `check_timestamp` allows only a small window around the service's clock, so
a signature generated now and posted later is `401 proof_invalid` with no clue which field moved.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import secrets
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools" / "pqclean_dilithium5"))
from pqc.sign import dilithium5  # noqa: E402

DOMAIN = b"UltraNet/game-admin/v1"

# The address that owns both chains today (chain 1 and chain 3 are the same wallet). Verify with
# `GET https://api.ultranetwork.cc/api/appchain/ledger` before signing; if it moved, this script refuses.
OWNER_ADDRESS = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"

# The ids the reward path reserves against. `identity::registry_game_id("grid")` answers these, and they are
# NOT the ids in the public catalog URLs (`/games/<id>/play`): those are separate published listing rows. A pool
# funded under a listing id is a pool nothing pays from.
GAMES = {
    "grid": {
        "game_id": "7a358592d71c98b2d4682f4fda79ebbe",
        "chain_id": 1,
        "label": "UltraGrid",
        "reward_units": 30,
        "eligible_outcomes": "win",
        "per_player_per_day": 1,
        # 500, not 2000: at 30 units a reward this is a 15,000-units-a-day ceiling, which covers the funded
        # 500,000 for about thirty-three days. At 2000 it would be 60,000 a day and the pool would be gone in
        # roughly eight. The portal's `PolicyStep` proposes the same numbers, and a test pins the two together.
        "per_game_per_day": 500,
        "effective_from": 0,
    },
    "chess": {
        "game_id": "530bc94d06453de7d659cf0c5ca53487",
        "chain_id": 3,
        "label": "Ultra Chess",
        "reward_units": 100,
        "eligible_outcomes": "win",
        # `MAX_REWARDED_PER_ADDRESS_PER_DAY` is 10, so the 100-per-day proposal cannot be accepted; see --help-out.
        "per_player_per_day": 10,
        "per_game_per_day": 2000,
        "effective_from": 0,
    },
}

# src/games/config.rs and src/games/pools.rs::check_platform_limits. Duplicated here so an impossible body is
# refused before it is signed, with the same numbers the service would quote back.
MAX_REWARD_UNITS = 1000
MAX_PER_ADDRESS_PER_DAY = 10
MAX_PER_GAME_PER_DAY = 10_000
OUTCOMES = {"win", "tie", "win,tie"}


def lp(text: str) -> bytes:
    raw = text.encode("utf-8")
    return len(raw).to_bytes(4, "little") + raw


def admin_digest(action: str, chain_id: int, game_id: str, name: str, nonce: str, timestamp: int) -> bytes:
    preimage = (
        DOMAIN
        + lp(action)
        + chain_id.to_bytes(4, "little")
        + lp(game_id)
        + lp(name)
        + lp("")
        + lp("")
        + lp(nonce)
        + timestamp.to_bytes(8, "little")
    )
    return hashlib.sha3_256(preimage).digest()


def summary_of(terms: dict) -> str:
    return "|".join(
        str(terms[key])
        for key in ("reward_units", "eligible_outcomes", "per_player_per_day", "per_game_per_day", "effective_from")
    )


def check_limits(terms: dict) -> None:
    if not 1 <= terms["reward_units"] <= MAX_REWARD_UNITS:
        raise SystemExit(f"reward_units must be 1..{MAX_REWARD_UNITS}, not {terms['reward_units']}")
    if not 1 <= terms["per_player_per_day"] <= MAX_PER_ADDRESS_PER_DAY:
        raise SystemExit(
            f"per_player_per_day must be 1..{MAX_PER_ADDRESS_PER_DAY}, not {terms['per_player_per_day']}. "
            "The service refuses this with 'rewards per player per day must be 1 to 10'."
        )
    if not 1 <= terms["per_game_per_day"] <= MAX_PER_GAME_PER_DAY:
        raise SystemExit(f"per_game_per_day must be 1..{MAX_PER_GAME_PER_DAY}, not {terms['per_game_per_day']}")
    if terms["eligible_outcomes"] not in OUTCOMES:
        raise SystemExit(f"eligible_outcomes must be one of {sorted(OUTCOMES)}")


def load_key(args: argparse.Namespace) -> tuple[bytes, bytes]:
    """Return (public_key, secret_key), from a seed or from a key file."""
    if args.seed_file:
        seed = bytes.fromhex(Path(args.seed_file).read_text().strip())
        if len(seed) != dilithium5.SEED_BYTES:
            raise SystemExit(f"the seed file must hold {dilithium5.SEED_BYTES} bytes of hex")
        return dilithium5.keypair(seed)

    blob = json.loads(Path(args.key_file).read_text())
    public_key = bytes.fromhex(blob["public_key"])
    secret_key = bytes.fromhex(blob["secret_key"])
    if len(public_key) != dilithium5.PUBLIC_KEY_BYTES or len(secret_key) != dilithium5.SECRET_KEY_BYTES:
        raise SystemExit("the key file's public_key/secret_key are not Dilithium-5 lengths")
    return public_key, secret_key


def main() -> int:
    parser = argparse.ArgumentParser(description="Sign a pool funding claim or policy proposal. Prints, never posts.")
    parser.add_argument("game", choices=sorted(GAMES))
    parser.add_argument("action", choices=["fund", "policy"])
    parser.add_argument("--tx-hash", default="", help="the confirmed L1 transfer hash, required for fund")
    parser.add_argument("--seed-file", default="", help="file holding the 32-byte seed, hex")
    parser.add_argument("--key-file", default="", help='JSON with "secret_key" and "public_key", hex')
    parser.add_argument("--per-player-per-day", type=int, default=None)
    parser.add_argument("--per-game-per-day", type=int, default=None)
    parser.add_argument("--reward-units", type=int, default=None)
    args = parser.parse_args()

    if not args.seed_file and not args.key_file:
        raise SystemExit("give --seed-file or --key-file; key material is never read from an argument")

    game = GAMES[args.game]
    terms = dict(game)
    for name, override in (
        ("per_player_per_day", args.per_player_per_day),
        ("per_game_per_day", args.per_game_per_day),
        ("reward_units", args.reward_units),
    ):
        if override is not None:
            terms[name] = override
    check_limits(terms)

    tx_hash = args.tx_hash.strip().lower()
    if args.action == "fund":
        if not (len(tx_hash) == 64 and all(c in "0123456789abcdef" for c in tx_hash)):
            raise SystemExit("--tx-hash must be a confirmed 64-character lowercase L1 transaction hash")

    public_key, secret_key = load_key(args)
    address = hashlib.sha3_256(public_key).hexdigest()
    if address != OWNER_ADDRESS:
        secret_key = b"\x00" * len(secret_key)
        raise SystemExit(
            f"refusing to sign: this key derives {address}, and the chain owner is {OWNER_ADDRESS}"
        )

    action = "pool-fund" if args.action == "fund" else "policy-propose"
    subject = tx_hash if args.action == "fund" else summary_of(terms)
    nonce = secrets.token_hex(16)
    timestamp = int(time.time())
    digest = admin_digest(action, game["chain_id"], game["game_id"], subject, nonce, timestamp)

    try:
        signature = dilithium5.sign(digest, secret_key)
        if not dilithium5.verify(signature, digest, public_key):
            raise SystemExit("the signature does not verify under its own public key; not printing a body")
    finally:
        secret_key = b"\x00" * len(secret_key)

    body = (
        {"tx_hash": tx_hash, "nonce": nonce, "timestamp": timestamp,
         "public_key": public_key.hex(), "signature": signature.hex()}
        if args.action == "fund"
        else {
            "reward_units": terms["reward_units"],
            "eligible_outcomes": terms["eligible_outcomes"],
            "per_player_per_day": terms["per_player_per_day"],
            "per_game_per_day": terms["per_game_per_day"],
            "effective_from": terms["effective_from"],
            "nonce": nonce, "timestamp": timestamp,
            "public_key": public_key.hex(), "signature": signature.hex(),
        }
    )

    print(
        json.dumps(
            {
                "game": game["label"],
                "game_id": game["game_id"],
                "chain_id": game["chain_id"],
                "method": "POST",
                "path": f"/api/games/pools/{game['game_id']}/{args.action if args.action == 'policy' else 'funding'}",
                "digest": digest.hex(),
                "summary": None if args.action == "fund" else subject,
                "body": body,
                "note": "Owner-signed request. Not submitted. Post it immediately: the timestamp window is small.",
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
