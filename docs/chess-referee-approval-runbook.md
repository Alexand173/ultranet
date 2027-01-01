# Bringing the chess referee's approval up to the module the build runs

Production today says, for chess: `verifier_approved: true`, `verifier_matches_runtime: false`. An approved row
exists and names a referee this binary does not run, so every result it would judge is recorded **unverified** and
pays nothing from the pool. This is the runbook that replaces that row with one that names the live module.

Two commands here are the chain owner's, not an operator's: the submission and the approval are both signatures. The
work below is written so that whoever holds each key knows exactly which digest they are signing and why.

## What is being fixed

| fact | where it is answered | today |
| --- | --- | --- |
| an approved verifier exists for chess on chain 3 | `GET /api/games/status` → `verifier_approved` | true |
| that approval names `sha3(chess-referee.wasm)` of this build | `… → verifier_matches_runtime` | **false** |
| a receipt is `verified` only when both hold | `service.rs::approved_referee` | never |

The registry is the record of what was approved, so nothing is edited in place: a new version is submitted and
approved, and the old version is revoked afterwards.

## Preconditions

1. The module to be approved is the one in this tree: `target/release/…` may be anything, so take the hash from the
   source of truth, not from a file lying around:
   `python3 scripts/p32-chess-package.py --check` must pass, and its manifest must name
   `sha3(src/games/adapters/chess-referee.wasm)`.
2. The identity being submitted for is the **runtime** id, `530bc94d06453de7d659cf0c5ca53487`, on **chain 3** — never
   the listing `3ad5f0381149fa50cf608fa87c4e5b48`. A submission under a listing id is refused now (`is_listing_id`),
   which is the check that exists because this exact mistake cost every chess result its approval once.
3. Two distinct identities: the store refuses an approval whose `approved_by` equals `submitted_by`
   (`CHECK (approved_by <> submitted_by)`).
4. `PROOF_WINDOW_SECONDS = 300`: the nonce and timestamp are signed and then posted inside five minutes, on the
   service's clock.

## The steps

```bash
# 1. the digest the owner signs: a nonce, and the timestamp, both of which the body will repeat exactly
NONCE=$(openssl rand -hex 16)
STAMP=$(date +%s)
python3 scripts/p32-chess-package.py --digest "$NONCE" "$STAMP"

# 2. the owner signs that digest with the owner key (Dilithium-5, 2592-byte public key, 4627-byte signature)
#    sig = dilithium5.sign(bytes.fromhex(<digest above>), secret_key)

# 3. the body is assembled from the committed package, and only posted if the digest it recomputes is the one signed
python3 scripts/p32-chess-submit.py \
    --digest <the 64 hex from step 1> --nonce "$NONCE" --timestamp "$STAMP" \
    --public-key <hex or file> --signature <hex or file> \
    --post https://api.ultranetwork.cc/api/games/verifiers
```

```bash
# 4. the operator approves that version, handing the service the module BYTES — approval re-hashes them and runs the
#    published vectors through the module, so a hash that does not match the bytes cannot be approved
#    (operator CLI / admin route: verifier_approve <verifier_id> <chess-referee.wasm>)
```

```bash
# 5. only now revoke the superseded version
#    verifier_revoke <old verifier_id> "superseded by version N+1, which names the module this build runs"
```

**Order matters.** Revoking first drops `verifier_approved` to `false`: chess falls from "approved, judging nothing"
to "not approved at all", and the status page says so to every player until the new version is approved. Approving
first means the game never has a moment without an approved verifier.

## Checks

| after | expected |
| --- | --- |
| step 3 | `GET /api/games/verifiers/{CHESS_REGISTRY_ID}` shows a `submitted` row at version N+1 with `module_hash` = `sha3(chess-referee.wasm)` |
| step 4 | `GET /api/games/status` → chess `verifier_matches_runtime: true`; the catalog row's `adapter_ref` (written by `link_game`) is `hex(module_hash)` |
| step 5 | `verifier_approved` stays `true`, and the row that answers is the new version |
| a real result | a signed `result` event's receipt is `verified: true`, and its `evidence_id` names the new verifier id |

The last row is the only one that proves it: the three before it are the registry agreeing with itself, and that is
exactly the state production has been in — approved, and unable to judge a single game.

## What could still be wrong after this

- **The module runs but disagrees with the vectors.** Approval executes the published vectors against the bytes and
  refuses on a mismatch, so this cannot pass silently.
- **The catalog row is not linked.** `link_game` is a no-op when the catalog holds no such game; a verifier approved
  for a game with no row authorises results but re-points nothing, so `reserve_in` keeps comparing against whatever
  `adapter_ref` held. Check `adapter_ref` in step 4 rather than assuming.
- **Chess still pays nothing.** `GAMES_CHESS_PAYS` is a startup flag. It is on in production, but a service restarted
  from a different unit file can turn approval into a receipt with no reward, and the two are unrelated settings that
  read the same in a receipt.

## What the two-wallet match already showed

See `docs/chess-pvp-two-wallet-test.md`. The short version, which matters for this runbook: **a PvP stake moves
without an approved referee**, because the charge is written by the transaction that settles the match. So a PvP match
that pays out is not evidence that this runbook has been done — the receipt's `verified` flag and the pool reward are.
