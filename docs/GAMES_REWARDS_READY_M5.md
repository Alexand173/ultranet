# Games rewards: what is proven after M5, and what still blocks LIVE

Written 2026-12-19. Covers Grid and Chess rewards only. Everything below is a fact from a
test run or a rule that is readable in the code; nothing here says "ready" where a money
decision or an approval is missing.

## 1. The evidence

| Proof | Where |
|---|---|
| `games::` suite green locally | 884 passed, 0 failed, 1 ignored, serially with `--test-threads=1` |
| Windows x64 Rust tests green | run on `3af3661` — the same tree that merged, 4 checks green |
| Linux check (all targets), verifier rebuild, release-version | green on `3af3661` |
| PR | #55 merged on 2026-12-19, merge commit `05fc1ea` |

Two earlier runs are kept as their own evidence and are not used to validate this tree: `49f8918`
(Windows green, before the split and before the two regression tests) and `a52fea4` (Windows
failing on exactly the three tests that were then fixed).

## 1a. The release

| | |
|---|---|
| Built from | `05fc1ea` (merge of #55), working tree clean on the host |
| Binary | `5549353d0c6023dbcd86331b73ec18474c13ca69023d9167a5db773d19fc43de`, 19 456 392 bytes |
| Replaced | `b1b827c1…dd1cb82c` of 2026-12-12, kept as `ultranet-games.20261219T121634Z.bak` |
| Service | `ultranet-games`, `active`, `127.0.0.1:8095`, `ExecStartPre=check-config`, 4 workers |
| Rollback | `cp` the `.bak` over the binary and `systemctl restart`; one command, never exercised yet |

**The switches did not move.** Before and after the install the service reports the same two lines:

```json
{"game":"grid","chain_id":1,"pays":false,"reward_units":10,"verified":true}
{"game":"chess","chain_id":3,"pays":false,"reward_units":100,"verified":false}
```

`verified: true` for Grid is the engine in this binary, not an approval of anything; `verified: false` for
Chess is the honest state before P3. `paying: true` is the payout worker's state, not a reward: it was
true before this release too.

## 1b. Layer A — the first checks against the release (read-only)

Only GETs were made. A Grid or Chess POST writes a result row into the production database even when the
game does not pay, so that is a decision, not a smoke test.

| # | Check | Result |
|---|---|---|
| A1 | `systemctl is-active` | `active` |
| A2 | `GET /api/games/status` | `accepting: true`, `pays: false` for both games, `date` today |
| A3 | journal since the restart | no errors (`-p err` empty) |
| A4 | `GET /api/games/grid/day?date=2026-12-19` | **400** — `"the day route needs the player's address, or a signed-in wallet"` |

Not done, and why: A4 needs the route's parameters, and the POST checks (a Grid level, a Chess result) are
deliberately left for when a production row is acceptable.

The Windows run before it (`a52fea4`) failed on exactly three tests — `a_payout_somehow_addressed…`
(`tests.rs:2081`), `http::a_whole_game…` (`tests.rs:3437`), `withdrawals_are_refused…`
(`tests.rs:1475`) — the same three lines that failed locally, and no others. That is the reason
to trust the green run: the platform was not hiding a third cause.

## 2. What M5 established

| Rule | Proven by |
|---|---|
| A result for an adapter-registry game pays only when an approved module judged it | `a_chess_win_nobody_judged_is_recorded_and_worth_nothing`, `a_result_no_approved_verifier_judged_is_recorded_unverified_and_pays_nothing` |
| A judged Chess win reserves from **Chess's own pool**, inside the transaction that writes the receipt | `a_signed_chess_result_reserves_from_the_chess_pool` |
| The obligation is named by the receipt it pays (`wins.id` as 32 hex characters) | same test, plus `a_replayed_result_records_no_second_receipt_and_no_second_reward` |
| A refused reservation is recorded with its reason and pays nothing — it is not dressed up as success | `without_enough_funds_no_reward_is_promised_and_nothing_is_reserved` |
| No result is paid twice: `UNIQUE (game_id, result_id)` is the second line | `concurrent_results_for_one_match_produce_one_receipt` |
| A balance the audit cannot account for is refused | `credit_legacy_for_test` marks the receipt it pays; `audit()` reconciles |
| A paused payout refuses the reward itself | `withdrawals_are_refused_while_payments_are_paused_and_balances_are_untouched` |

## 3. The bug this migration closed

`game_pool_credits.credit_id` carries `CHECK (length(credit_id) = 32)`. The obligation id was built as
`chess/<address>/<match_id>` — 102 characters. The `INSERT` failed, and `pools::reserve_in` translates
**every** `ConstraintViolation` into `PoolError::Conflict`, so every exact Chess result looked like a
duplicate claim. The id is now the receipt's own row id, written as 32 hex characters.

That translation is still in place and is the open item below.

## 4. READY, per gate

| Gate | State | What blocks it |
|---|---|---|
| **Grid rewards** | Code complete: ten boards record, the day reserves once (30 units) from Grid's pool, atomically, once a day; a short pool records and pays nothing | Funding, an approved Grid policy, and `GAMES_GRID_PAYS=true` — owner and operator acts, not code |
| **Chess verification** | Classic/Random through the referee; Anti-Chess B1; payload binding | An approved referee (P3.1–P3.3). Until then `approved_verifier_for("chess")` is `none` |
| **Chess rewards** | Code ready to reserve from Chess's pool — proven above | P3, the E1/E2/E3 decision on which modes pay, and Chess pool funding |
| **LIVE** | Not started | Production config, funded and reconciled pools, truthful `catalog_economics`, deploy, then the reward switches last |

## 5. Open technical items (not blockers for the code, but named)

1. `a_payout_somehow_addressed_to_the_wallet…` holds a balance with no receipt behind it for the payout
   address. The audit would refuse it; the test does not ask. A trap for the next change.

Two items closed since this report was first written:

- `withdrawals_are_refused_while_payments_are_paused…` now pins the reason to the value that was **measured**
  (`unverified`), not the one this report assumed (`not_paying`). The pause stops the older path paying out a
  balance; it does not judge a game.
- `PoolError::Conflict` and a raw `ConstraintViolation` are no longer one answer. A refused write is
  `PoolError::Constraint` and leaves as an internal failure; the partial unique index over `evidence_id` still
  means `AlreadyClaimed`. Both are covered by regression tests, and writing them caught that SQLite names the
  **column** for a partial index rather than the index.

## 6. Not done

No merge, no deploy, no service restart, no configuration change, no reward switch turned on, no
verifier approved. Those are the engineer's decisions, each one named separately.
