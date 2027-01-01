# UltraChess verifier re-approval — the procedure, prepared and not executed

**Status: PREPARED. Nothing in this document has been run against production.** The owner signature (step 4), the
revocation (step 2), the approval (step 5) and the catalog re-declaration (step 6) each need explicit authorisation,
and each is reversible on its own. No reward amount, limit, policy version or pool balance is touched anywhere below.

Diagnosis this follows from: [`~/.kombai/runbooks/chess-unverified-receipt-diagnosis.md`]. In one line: chess receipts
say `verified 0` because the approved row is filed under the **catalog listing id** and names a **superseded referee**,
so `approved_referee()` answers `None` no matter what the board replay says.

## 0. The two facts being corrected

| fact | today | after |
| --- | --- | --- |
| approved row's `game_id` | `3ad5f0381149fa50cf608fa87c4e5b48` (listing) | `530bc94d06453de7d659cf0c5ca53487` (runtime) |
| approved row's `module_hash` | `4d238586…f929a` (referee at `fe4b8af`) | `3ab9b9de…ec44c` (referee at `793b5d1`, in the binary) |
| old row `2ddb0d6624d92fbdc7951eeeb25334ad` | approved | revoked, reason recorded, row kept |

The old row is **revoked, never deleted**: `verifier_registry` is what an auditor reads, and a deleted row orphans
every `evidence.verifier_id` that named it.

## 1. Preconditions (all must hold before step 2)

1. The build that will judge is deployed. `sha3(src/games/adapters/chess-referee.wasm)` must equal the referee blob
   inside the installed binary — proven by hashing the blob out of `/opt/ultranet-games/ultranet-games`.
2. The hardening release is installed (`verifier_submit`/`verifier_approve` refuse a listing id and a superseded
   module). Without it, steps 3–5 are still safe, but the same mistake can be made again.
3. `python3 scripts/chess-verifier-check.py` has been run and its failures are exactly the ones in §0 — no more, no
   fewer. That output is the "before" picture a rollback is judged against.
4. The chain-1/3 owner key (`7d2cd1cc…`) is available to the operator who will sign, and is **not** on this host.

## 2. Revoke the mis-filed approval

```bash
sudo -u ultranet-games /opt/ultranet-games/ultranet-games verifier-list      # confirm 2ddb0d66… is the only chess row
sudo -u ultranet-games /opt/ultranet-games/ultranet-games verifier-revoke \
  --id 2ddb0d6624d92fbdc7951eeeb25334ad \
  --reason "filed against the catalog listing id and naming the referee from fe4b8af; superseded by the runtime-id approval"
```

Expected: the row's `status` becomes `revoked` with `revoked_at` and the reason. **Nothing changes for players** —
that row authorises nothing today, so revoking it cannot take a payment away. `GET /api/games/status` will still show
`verifier_approved true` only if another approved row remains; after this step it should show `false` for chess, which
is the honest answer while step 5 has not run.

## 3. Build the submission package for the runtime id

The package generator already refuses anything but the runtime id (`p3_2_package.rs` asserts `game_id` is
`530bc94d…`), so this step is "regenerate and check", not "edit".

```bash
cd /home/valerian/UltraNet_Linux
python3 scripts/chess-verifier-check.py --expect-hash 3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c
python3 scripts/p32-chess-package.py --check              # the committed package is the generator's output
python3 scripts/p32-chess-package.py                      # no flag: rewrite body + manifest for this artefact
python3 scripts/p32-chess-package.py --digest <nonce> <timestamp>
```

The timestamp is the **service's** clock, not this workstation's — the node runs behind, and the 300-second proof
window is measured there. Read it from the `Date` header of `api.ultranetwork.cc`; the prepared pair (nonce,
timestamp, digest) and the exact commands are in [`OWNER-SIGN-REQUEST.md`](./OWNER-SIGN-REQUEST.md). A pair is good
for five minutes: past that, regenerate rather than sign a stale one.

The digest printed in the last line is the only thing the owner signs. **The nonce and timestamp used here are the
ones that must go into the body** — `p32-chess-submit.py` refuses when they disagree with the signed digest, which is
the whole reason it exists.

If `--check` reports that the package disagrees with the generator, stop: the committed package was built for another
module, and signing it would repeat exactly the mistake this procedure is undoing.

## 4. Owner signature (needs explicit authorisation)

```bash
# On the machine that holds the owner key. The key never leaves it.
python3 - <<'PY'
from pqc.sign import dilithium5
import sys
digest = bytes.fromhex(sys.argv[1]); seed = ...            # the owner seed, from its own store
public_key, secret_key = dilithium5.keypair(seed)
print(public_key.hex()); print(dilithium5.sign(digest, secret_key).hex())
PY
```

Record: the digest, the nonce, the timestamp, the verifier id the submission returns, and the operator who ran it.
The signature is one request for one moment; it is not evidence and is not committed.

## 5. Submit, then approve with the exact bytes

```bash
python3 scripts/p32-chess-submit.py \
  --digest <digest> --nonce <nonce> --timestamp <timestamp> \
  --public-key <hex or file> --signature <hex or file> \
  --post https://api.ultranetwork.cc/api/games/verifiers
```

The service answers with a `verifier_id` in status `submitted`. Then approve it **with the bytes**, which is what makes
the approval execute every published vector against the module before it is accepted:

```bash
xxd -p -c 100000 src/games/adapters/chess-referee.wasm        # the module hex the approve body carries
curl -sS -m 30 -X POST \
  https://api.ultranetwork.cc/api/games/verifiers/<verifier_id>/approve \
  -H "authorization: Bearer $GAMES_OPERATOR_TOKEN" -H "content-type: application/json" \
  -H "origin: https://ultranetwork.cc" \
  -d "{\"module\":\"$(xxd -p -c 100000 src/games/adapters/chess-referee.wasm)\"}"
```

Refusals to expect, and why they are correct: `a catalog listing id` (if the submission named `3ad5f038…`), and
`this build runs referee 3ab9b9de…` (if the submission named anything else). Both are answered before a row is written.

Approval promotes the game in the catalog as part of the same transaction, so `platform_games` for `530bc94d…` becomes
`verified_adapter` with `adapter_ref` = the approved hash.

## 6. Re-declare the adapter on both catalog rows

The listing row keeps its own record of which module the platform trusts. Both must name the shipped module, or the
catalog and the runtime advertise different verifiers.

```bash
for id in 3ad5f0381149fa50cf608fa87c4e5b48 530bc94d06453de7d659cf0c5ca53487; do
  curl -sS -m 20 -X POST "https://api.ultranetwork.cc/api/games/catalog/$id/adapter" \
    -H "authorization: Bearer $GAMES_OPERATOR_TOKEN" -H "content-type: application/json" \
    -H "origin: https://ultranetwork.cc" \
    -d '{"module_hash":"3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c","adapter_version":1}'
done
```

## 7. Verification before any new game — the controls, with the command that answers each

```bash
python3 scripts/chess-verifier-check.py --expect-hash 3ab9b9de…a4ec44c
```

| # | control | expected | how |
| --- | --- | --- | --- |
| 1 | runtime id | `530bc94d…` | `status` lists `chess`, whose runtime id is that |
| 2 | verifier `game_id` | `530bc94d…` | `/api/games/verifiers/530bc94d…` → the approved row |
| 3 | verifier hash | `3ab9b9de…` | same row's `module_hash`, equal to the artefact |
| 4 | `verifier_approved` | `true` | `/api/games/status` |
| 5 | `verifier_matches_runtime` | `true` | `/api/games/status` — **this is the one that was false** |
| 6 | `verified` | `true` | `/api/games/status`; after hardening it is the same predicate as a receipt |
| 7 | `can_prove()` | `true` | the same field, by construction |
| 8 | receipt verification | passes | a new win's reply says `verified: true`, `reward_units: 100` |
| 9 | chess policy | v2, approved | `pool-audit` |
| 10 | reward | 100 base units | `pool-audit` policy line — unchanged by this procedure |
| 11 | chess pool | 300,000 funded | `pool-audit` — unchanged by this procedure |

If 4 is `true` and 5 is `false`, the row is still wrong: read its `game_id` and `module_hash` before playing.

## 8. The first real win

Expected, in this order: replay → `verified: true` → `game_pool_credits` row `reserved` 100 → `game_pool_payouts`
row `queued` with `fee_reserved 1` → signed and submitted → `confirmed` with a `tx_hash` → pool `paid += 100`,
`fee_paid 1`.

The two receipts of 2027-01-01 (`item 569aa455…`, 61 plies, and `item 17e3100f…`, 75 plies) **stay claims**. They were
judged by a module no approval named at the time. Making them verified needs its own procedure and its own gate; this
document does not touch them.

## 9. Rollback

Each step has its own reverse, and none of them touches money:

| step | reverse | effect |
| --- | --- | --- |
| 6, adapter re-declaration | re-post `adapter_ref` with the previous hash | the catalog advertises the old module again |
| 5, approval | `verifier-revoke --id <new id> --reason "…"` | chess stops being verified; queued payouts are unaffected |
| 3–4, submission | nothing to reverse | a `submitted` row authorises nothing |
| 2, revocation | a new submission is the way back | revocations are not undone in place |

## 10. What this procedure deliberately does not do

- It does not change `GAMES_CHESS_PAYS`, the policy, a limit, or the pool.
- It does not re-verify the two existing claims.
- It does not run on the strength of this document: steps 2, 4, 5 and 6 are separate grants.
