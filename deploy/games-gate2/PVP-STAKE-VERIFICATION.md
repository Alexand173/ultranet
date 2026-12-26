# PvP stake: the device's signature, and the operator's audit

Two proofs that the client half of the PvP stake is real, plus the runbook for both. Neither touches production:
the service is the QA instance on the workstation's loopback, and every database the audit reads is a copy.

Status on 2026-12-23: instrumented test **PASS 5** on `UltraVerse_API_36`; `games::` **942 passed**; Android JVM
**140 passed**; `pool-audit` output verified against a seeded copy and shown to change nothing.

---

## 1. The instrumented test

`android-app/app/src/androidTest/java/cc/ultranet/ultraverse/WalletControllerSignMatchStakeTest.kt`

The JVM suite pins the encoding but cannot load `libdilithium`, so it proves nothing about a signature. This class
runs on a device and asserts what only a device can:

| Test | What it establishes |
| --- | --- |
| `anUnlockedWalletSignsTheTransferAndTheStake` | An unlocked wallet signs the transfer and the binding in one pass; the envelope names this wallet and the opponent for 100 base units; `envelope_hash` is SHA3-256 of exactly those bytes, computed by the device's own library; `NativeDilithium.verify` accepts the proof against the wallet's public key; the signature is 4,627 bytes; no unresolved transfer is left behind. |
| `theDeviceHashesThePinnedStakeVector` | The device's SHA3-256 over the 247-byte preimage equals `d5d9c6c3…`, the digest `src/games/matches.rs`, `match-stake.test.ts` and the JVM test all pin. The vector carries a fee of 10, above the node's floor of 1, by design: it fixes bytes, and the device fakes use the node's own `max(1, amount / 100)`. |
| `aLockedWalletSignsNoStake` | A locked wallet returns `null` and records why. |
| `theTransientFieldsAreZeroedByAWipe` | `SignedTransfer.wipeTransient()` zeroes the nullifier and the signature rather than dropping the reference. |
| `theServiceAcceptsTheStakeThisDeviceSigned` | The live QA service accepts the body through `verify_stake` and answers `held`, with the same envelope hash the device computed. |

The live test is the one a fake cannot make. It declares a real two-wallet match — the phone's wallet signs
`create`, a throwaway second key signs `join`, so the match is `active` the way a PvP game is — then signs the
stake on the device and posts it. The chain id comes from `/api/games/status`, not `/explore`: a QA deployment
publishes no games, so the marketplace is empty while the built-in rows are playable.

### What it found

The first run failed with `payload_too_large`: the route accepted 32 KiB, and a stake carrying a real Dilithium-5
public key (2,592 bytes) and signature (4,627 bytes) as a hex-encoded transfer is about **59 KB**. The shared limit
could never hold one. `src/games/api.rs` now gives the route its own cap:

```rust
pub const MAX_STAKE_BODY_BYTES: usize = 128 * 1024;
```

with `a_stake_body_that_carries_a_real_transfer_reaches_the_rules` in `src/games/tests.rs` holding it there: a
realistic 60 KB body must reach the rules rather than be refused as too large, and a body over 128 KiB is still
`413`. This is a defect the JVM suite could not have found, and the reason the instrumented run exists.

### Running it

The class needs the QA games service on the host's loopback, which the emulator reaches at `10.0.2.2:8095`:

```bash
cd /home/valerian/ultranet-worktrees/chess-live
QA=$PWD/.kombai/tmp/qa-pvp
mkdir -p "$QA"
./target/debug/ultranet-faucet keygen --output "$QA/payout-signer.json"   # prints the payout address
openssl rand -out "$QA/games-abuse.key" 32

export GAMES_PAYOUT_ADDRESS=<the address keygen printed> \
       GAMES_PAYOUT_SIGNER_CREDENTIAL="$QA/payout-signer.json" \
       GAMES_ABUSE_KEY_CREDENTIAL="$QA/games-abuse.key" \
       GAMES_DB_PATH="$QA/games.db" GAMES_BIND=127.0.0.1:8095 \
       GAMES_GRID_CHAIN_ID=1 GAMES_CHESS_CHAIN_ID=3 \
       GAMES_REQUIRE_CHAIN_PRESENCE=false GAMES_CHESS_PAYS=false \
       GAMES_PROBE_ENABLED=false GAMES_NODE_API_BASE_URL=https://api.ultranetwork.cc
./target/debug/ultranet-games check-config && ./target/debug/ultranet-games serve &

cd android-app
./run-instrumented-tests.sh WalletControllerSignMatchStakeTest
# -> WalletControllerSignMatchStakeTest     PASS 5        14s
```

The script boots its own headless AVD, builds both APKs, clears app data and runs one class per `am instrument`
call. Class names are simple (no package prefix) — passing the full name is what makes the runner report `FAIL 1`
for a class that never started.

The stake the live test made stays in the QA database, `held`, which is the independent evidence that
`verify_stake` accepted it:

```bash
python3 - <<'PY'
import sqlite3
print(sqlite3.connect(".kombai/tmp/qa-pvp/games.db").execute(
    "SELECT match_id, payer, state FROM match_stakes").fetchall())
PY
# [('stake-18f7bf033dba3e5c', '225f3c24…f916d118', 'held')]
```

---

## 2. `pool-audit` on a copy

### The copy

Not `cp games.db`: the service runs with WAL, so the main file alone is not a consistent state. SQLite's own
backup API reads through the WAL and never opens the original for writing:

```bash
cd /home/valerian/ultranet-worktrees/chess-live
python3 - <<'PY'
import os, sqlite3
qa, src, dst = ".kombai/tmp/qa-pvp", ".kombai/tmp/qa-pvp/games.db", ".kombai/tmp/qa-pvp/audit-copy.db"
for suffix in ("", "-wal", "-shm"):
    if os.path.exists(dst + suffix): os.remove(dst + suffix)
with sqlite3.connect(f"file:{src}?mode=ro", uri=True) as source, sqlite3.connect(dst) as target:
    source.backup(target)
print("copy:", dst, os.path.getsize(dst), "bytes")
PY
```

### The run

```bash
QA=$PWD/.kombai/tmp/qa-pvp
export GAMES_PAYOUT_ADDRESS=<the payout address> \
       GAMES_PAYOUT_SIGNER_CREDENTIAL="$QA/payout-signer.json" \
       GAMES_ABUSE_KEY_CREDENTIAL="$QA/games-abuse.key" \
       GAMES_DB_PATH="$QA/audit-copy.db" \
       GAMES_GRID_CHAIN_ID=1 GAMES_CHESS_CHAIN_ID=3 \
       GAMES_REQUIRE_CHAIN_PRESENCE=false GAMES_CHESS_PAYS=false \
       GAMES_PROBE_ENABLED=false GAMES_NODE_API_BASE_URL=https://api.ultranetwork.cc
./target/debug/ultranet-games pool-audit
```

`GAMES_DB_PATH` is the only difference from the `serve` environment: the audit opens the copy and nothing else.

### The output, with one charge in each state

Four rows were seeded into the **copy** — queued and never tried, in flight with one attempt, settled, and failed
with a reason and two attempts:

```text
frozen: no
no pool has been funded, so nothing can be promised
owed: 0.000000 from the older balances and 0.000000 from the pools (0.000000 in flight)
wallet 46aeafc341793af2ec65e5822505acd9ed4c42cb51ac5f56e4535e2279c3de12: holds 0.000000 against 0.000000 owed
PvP charges: 1 queued, 1 submitted, 1 settled, 1 failed
  queued    audit-pvp-queued-01  aaaaaaaaaa…aaaa → bbbbbbbbbb…bbbb  0.000100  0 attempts, never tried
  submitted audit-pvp-inflight1  cccccccccc…cccc → dddddddddd…dddd  0.000100  1 attempt, last tried 1798000100
            the node accepted the transfer
  failed    audit-pvp-failed-01  1111111111…1111 → 2222222222…2222  0.000100  2 attempts, last tried 1798000300
            the stored envelope is not the one the stake was signed over
  1 failed charge(s): the transfer may still be in the chain's mempool; check it before assuming the winner was not paid
books: every pool is explained by its deposits, credits and withdrawals
exit: 0
```

What that shows, one requirement at a time:

- **The four states are counted apart**: `1 queued, 1 submitted, 1 settled, 1 failed`.
- **`settled` is not among the open charges**: only three rows are listed below the counts, and the settled one is
  not among them — `match_charges_open()` is what the listing reads.
- **A failure carries its reason and its attempt count**: `2 attempts, last tried …` and the sentence
  `the stored envelope is not the one the stake was signed over`.
- **Exit code 0**: a failed PvP charge is not a pool disagreement, so it does not fail the command; the pool books
  line is what decides that.

### It changes nothing

The same logical digest of every table, before and after a second audit run:

```text
audit-copy.db                        dff36292a0094cf9ee653d523219533989c33f3bbbb5002d64443af3b68b7750
audit-copy.db, after a second run    dff36292a0094cf9ee653d523219533989c33f3bbbb5002d64443af3b68b7750

games.db (read through its WAL)      b94ccfb3e8785923277d4a4ff5cac642e95263f2734f913c6caf1ecca2417f24
games.db, after both audit runs      b94ccfb3e8785923277d4a4ff5cac642e95263f2734f913c6caf1ecca2417f24
```

The digest covers table names, schemas and every row, so an added row, a changed `updated_at` or a rolled-back
transaction all change it. The comparison is logical rather than byte-wise on purpose: `open()` always writes WAL
and a no-op `CREATE TABLE IF NOT EXISTS`, so the file's bytes move even when the data does not.

---

## 3. What is still not proven

- **No PvP screen**, so nothing calls `signMatchStake` in the app yet. The signing path is proven; its use by a
  player is not, because there is nothing to tap.
- **A real chain has not seen one of these transfers.** The worker's submission is covered by tests against a stub
  node (`an_accepted_envelope_whose_reply_was_lost_is_sent_again_identically`), not by a mined transaction.
- **The 128 KiB cap is a judgement.** It is sized from a real device's 59 KB body with room for the terms and two
  hex proofs; if a future key or signature grows, the test that measures a realistic body will say so.
