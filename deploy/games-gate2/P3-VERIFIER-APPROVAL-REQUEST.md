# Approval request — chess verifier submission and approval (bound to `1f15db7`)

**This is a request, not an approval.** Nothing in it has been executed, and no field below is granted by writing it
down. The submitter, the approver, the approver's address and the window are **PENDING — OWNER INPUT REQUIRED**;
this file does not name anyone on anyone's behalf and does not invent an address.

| | |
|---|---|
| Change reference (proposed label) | `ULTRANET-GAMES-P3-CHESS-VERIFIER-V1` — a name for this change, grants nothing |
| Package under request | `deploy/games-gate2/p3-2/` at commit `1f15db745852e7fd8e30bbb7113a63dc7faf0cea` (parent `c80e115b31525cdd092e2418862d1fb465f28747`) |
| Registry effect if both steps run | one `verifier_registry` row for chess, approved; 16 `verifier_test_vectors` rows; **no payout, no evidence row** |
| Status | `REQUEST — NOT AUTHORISED` |

## 0. What this asks for, and what it does not

Two acts, separately authorised, on the same package:

1. **Submission** — `POST /api/games/verifiers` with the body in `p3-2/submission-body.json`, signed by an owner
   wallet. This creates the registry row in `submitted`.
2. **Approval** — `verifier_approve` against that row and the module bytes, which *executes all 16 published
   vectors* and, if they all reproduce, promotes the row to `approved`.

They are separate because they are different authorities: the submission is authorised by a wallet signature, the
approval by the host's operator path. Field 6 covers the first, field 8 the second. Neither field is granted.

Three things this request deliberately does not ask for: a chess payout (`GAMES_CHESS_PAYS` stays `false`), an
anchoring change (`GAMES_RECORDS_URL` stays unset), and any second verifier version.

## 1. Where this sits

| | |
|---|---|
| P1 (release + schema 22) | executed and closed out — `P1-CLOSEOUT.md` |
| P3.2 (the package) | prepared, unsigned, committed as `1f15db7` — `p3-2/P3-2-EVIDENCE.md` |
| P3.3 (this document) | the request for the two acts above |
| P3.4 and later | execution, evidence, and — only if separately approved — a financial decision |

`P3-READINESS.md` lists six blockers between readiness and P3. As of `1f15db7`: blocker 1 (no submission artefact)
is replaced by "the submission is unsigned", blockers 2 (operator routes closed), 5 (approver not designated) and 6
(the registry authorises an identity, it does not supply bytes) still stand, and blockers 3–4 (record-only,
anchoring off) are facts this request does not change.

## 2. The exact package this binds

Everything is at commit `1f15db745852e7fd8e30bbb7113a63dc7faf0cea`. The bytes below were re-derived from that
commit during the P3.3 review, not copied from a report:

| | |
|---|---|
| Submission body | `deploy/games-gate2/p3-2/submission-body.json` — 9 443 B, `sha256 a4802dce8a23de5f4c1064ac0ae799fc0d4871aab55048961e3137f1e7efcf6c`, `sha3-256 4c7eadd6697f6b336f04e0572c21d251149b5517c035c2c1f8e86ab5334f8d11` |
| Audit view | `p3-2/manifest.json` — per vector its bytes, SHA-256, SHA3-256 and provenance class |
| Report | `p3-2/P3-2-EVIDENCE.md` |
| Generator | `scripts/p32-chess-package.py` — `--check` regenerates and compares; `--digest` prints what a wallet signs |

Re-verify the binding before either act:

```bash
git cat-file -t 1f15db7                                   # commit
python3 scripts/chess-vectors.py --check                  # the vectors are the reference's (16 vectors)
python3 scripts/p32-chess-package.py --check              # the package is the vectors'
sha256sum deploy/games-gate2/p3-2/submission-body.json    # a4802dce…efcf6c
```

A mismatch in any of the four is a **STOP**: the package this document describes is not the package in front of
you.

## 3. Identities

| Field | Value | Source of truth |
|---|---|---|
| Module | `src/games/adapters/chess-referee.wasm`, 40 597 B | `adapters::CHESS_REFEREE` (`include_bytes!`), so the approved bytes are the bytes the service executes |
| Module SHA-256 | `9ac5e69ec0ccd1712e6034c1dbfa02d7555b93391779d0209b4726d82cc131a5` | file checksum |
| Module SHA3-256 | `4d2385867b14303a6c86400f6b9879c5a3c72fd970ff9812760ec91af28f929a` | **the registry identity**; `verifier_approve` compares `sha3(module)` with the submitted `module_hash` |
| `game_id` | `530bc94d06453de7d659cf0c5ca53487` | `identity::CHESS_REGISTRY_ID` = first 16 bytes of `SHA3-256("UltraNet/registry-game-id/v1" ‖ "chess")` |
| AppChain id | `3` | read from the vectors' own payloads, not assumed |
| Verifier version | `1` | first version for this game; a second submission at version 1 for the same module is refused as `AlreadyExists` |
| ABI version | `1` | `adapter::ABI_VERSION`; frame `u8(1) ‖ player[32] ‖ u32le(payload.len()) ‖ payload`, output 38 B |
| Class | `replay` | `VerifierClass::Replay` |
| Schemas | `result/v1` / `judgement/v1` | names only; the contract is `docs/ULTRACHESS_REFEREE_SPEC_V1.md` |
| Limits | fuel 5 000 000, memory 16 pages, max input 4 096 B, max run 2 000 ms | the first three are `adapter::RuntimeLimits::default()`; 2 000 ms is the in-tree row's value, since the host has no run-time ceiling |
| `test_vectors_hash` | `ba17d9a616ee02c40ef779680152b5c0cf2b88102e5dea5904ee2b5af37e27ab` | `verifier::vectors_hash` over the 16 vectors in ascending name order, 2 156 bytes of vector data |
| `verifier_id` this submission will create | `6702ff3f71acacc18fd87dc246c37be9` | `SHA3-256("UltraNet/verifier-id/v1" ‖ u32le(len) ‖ game_id ‖ u32le(version) ‖ module_hash)[:16]` — deterministic, so a different id means a different triple |

`submitted_by` is not in the body and cannot be: it is the address the submission's signature proves.

## 4. Actors — both PENDING

| Role | Identity | Address | Status |
|---|---|---|---|
| Submitter | **PENDING — OWNER INPUT REQUIRED** | **PENDING — OWNER INPUT REQUIRED** (derived from the signature, so the wallet that signs *is* the identity) | not designated in any authoritative document |
| Approver | **PENDING — OWNER INPUT REQUIRED** | depends on the path — see below | not designated |

**The approver's address is path-dependent, and the two paths do not produce the same kind of value:**

* **CLI on the host** (`ultranet-games verifier-approve --id … --module … --operator <64-hex>`): the address is
  whatever the operator passes, and the command refuses anything that is not 64 hex characters. This is the only
  path open on the current deployment.
* **HTTP** (`POST /api/games/verifiers/{game_id}/approve` with `X-Games-Operator-Token`): `approved_by` is
  `SHA3-256("UltraNet/operator-identity/v1" ‖ token)` — **a derived identifier, not a wallet address**. The route is
  closed on this deployment because `GAMES_OPERATOR_TOKEN` is unset, and it answers `404` by design rather than
  revealing that the surface exists.

**Approver ≠ submitter, and it is enforced, not merely requested:**

* `verifier_approve` returns `SelfApproval` when `approved_by == submitted_by` (`verifier.rs`), and the HTTP
  handler maps that to `403 "a verifier's submitter cannot approve it"`;
* on the HTTP path the two can never coincide by construction: the operator identity is a hash of a secret, not an
  address, and the note in `api.rs` says so explicitly;
* on the CLI path, nothing stops an operator passing the submitter's own address — the store refuses it, but the
  refusal arrives after the module and vectors have been read and executed, so **the operator must compare the two
  addresses before running the command** (field 8 and §7).

## 5. The exact steps

### 5.1 Submission (authorisation: field 6)

```bash
python3 scripts/p32-chess-package.py --digest <nonce> <timestamp>
# sign that 32-byte digest with the submitter wallet; fill the four fields in submission-body.json
# nonce: 16 random bytes, 32 hex characters; timestamp: unix seconds, within 300 s of the service's clock
```

```bash
POST https://api.ultranetwork.cc/api/games/verifiers
Content-Type: application/json
# body: deploy/games-gate2/p3-2/submission-body.json with nonce, timestamp, public_key, signature filled
```

Expect: `200` with the row — `verifier_id 6702ff3f71acacc18fd87dc246c37be9`, `status "submitted"`,
`test_vectors_hash ba17d9a6…7e27ab`, `submitted_by` equal to the address the signature proves. A **different
`verifier_id` means the body is not this package**. Refusals to expect and what they mean: `BadProof` (the digest was
signed over different fields, or the timestamp is stale), `Invalid` naming a vector (its bytes do not hash to what it
publishes), `AlreadyExists` (that game already has a version 1 for those bytes).

### 5.2 Approval (authorisation: field 8)

Preconditions, all read-only, in §7. Then, with the module on the host and its SHA3-256 checked against §3:

```bash
ultranet-games verifier-approve \
  --id 6702ff3f71acacc18fd87dc246c37be9 \
  --module /opt/ultranet-games/chess-referee.wasm \
  --operator <approver's 64-hex address>
```

or, if and only if field 7 grants a token change, the HTTP equivalent with `{"module": "<hex of the module>"}`.

`verifier_approve` refuses, in this order, and each refusal leaves the row `submitted`: the row is missing
(`NotFound`) or not `submitted` (`WrongStatus`); the supplied bytes do not hash to `module_hash`
(`ModuleMismatch`); the approver is the submitter (`SelfApproval`); the stored vectors are empty
(`NoTestVectors`) or no longer hash to the signed commitment (`VectorsMismatch`); or **any vector fails to execute
and reproduce its 38 bytes** (`NotExecutable`). It then sets `status='approved'`, `approved_by`, `approved_at`, and
commits.

## 6. Expected registry changes

| Table | Before | After submission | After approval |
|---|---|---|---|
| `verifier_registry` | 0 rows for chess | **+1** row: `verifier_id 6702ff3f…`, `game_id 530bc94d…`, `chain_id 3`, `version 1`, `module_hash 4d238586…`, `abi_version 1`, `verifier_class replay`, `result/v1`/`judgement/v1`, the four limits, `status 'submitted'`, `submitted_by` = the signing address, `test_vectors_hash ba17d9a6…` | the **same** row: `status 'approved'`, `approved_by`, `approved_at`; every other column unchanged |
| `verifier_test_vectors` | 0 rows for chess | **+16** rows, one per vector, each with its name, both hashes and both byte fields | unchanged — approval reads them, it does not rewrite them |
| `platform_games` | **no row for chess** (built-in games are catalogued in `rules.rs`, not in this table) | unchanged | `link_game` updates `WHERE game_id = '530bc94d…'`, which matches **0 rows** — a documented no-op. If a chess catalog row ever existed, approval would set `validation_scheme = verified_adapter`, `adapter_ref = 6702ff3f…`, `adapter_version = 1` |
| `evidence`, `wins`, `signed_events`, `balances` | 0 rows | unchanged | **unchanged** — approval writes no evidence and moves no money |
| Policy, anchoring, schema | — | unchanged | unchanged |

No anchoring, no chain transaction, no balance change, no migration, no schema version change: approval is one
`UPDATE` in one transaction plus one no-op.

## 7. Checks

### 7.1 Before approval (read-only; any deviation is a STOP)

1. **The row is the package.** `GET /api/games/verifiers/530bc94d06453de7d659cf0c5ca53487` (or
   `ultranet-games verifier-list`) shows `verifier_id 6702ff3f…`, `module_hash 4d238586…`,
   `test_vectors_hash ba17d9a6…`, `version 1`, `chain_id 3`, `status "submitted"`.
2. **The vectors are the signed set.** `SELECT COUNT(*) FROM verifier_test_vectors WHERE verifier_id='6702ff3f…'`
   → `16`; the row's `test_vectors_hash` still equals the manifest's.
3. **The bytes on the host are the module.** `sha3sum -a 256` (or `openssl dgst -sha3-256`) of the file passed to
   `--module` equals `4d238586…`; `sha256sum` equals `9ac5e69e…`. Note the two different algorithms: the registry
   identity is SHA3-256.
4. **The approver is not the submitter.** Compare the row's `submitted_by` with the address that will be passed as
   `--operator` (CLI) — or confirm the deployment uses the token path, where the two cannot collide.
5. **Chess is still record-only and unverified.** `GET /api/games/status` shows chess `pays: false`,
   `verified: false`. Note what that flag is: `Service::status` builds it as a per-game **constant**
   (`game(&self.policy.grid, true)`, `game(&self.policy.chess, false)`), not a registry lookup — so it reads
   `false` before and after the approval and is **not** evidence about the registry. Item 1 is.
6. **No catalog row for chess.** `SELECT COUNT(*) FROM platform_games WHERE game_id='530bc94d06453de7d659cf0c5ca53487'`
   → `0`. If it is not 0, §6's no-op does not apply and the promotion consequence needs its own decision before
   approving.
7. **The unit is healthy.** `systemctl is-active ultranet-games` = `active`, `NRestarts` unchanged since P1.

### 7.2 After approval (read-only)

1. The row reads `status 'approved'` with `approved_by` and `approved_at` set; the 16 vector rows are unchanged.
2. `approved_verifier_for("chess")` answers a row, and a `result` event would now be judged. **`GET
   /api/games/status` still reports chess `verified: false`** — that field is the constant above, so an operator
   reading it after approval would conclude the opposite of what happened. `pays` stays `false` as well, because
   payment is the policy's flag and this request does not change it. **Do not use the status endpoint as a
   post-approval check**; use the registry (`verifier-list`, or `GET /api/games/verifiers/530bc94d…`).
3. `evidence`, `wins`, `balances`, `signed_events` still hold 0 rows; no anchoring was attempted; the registry
   anchor/journal shows no new entry.
4. The service is still `active` with `NRestarts` unchanged: approval is a database write, not a restart.

## 8. Consequences for evidence and reward

| | Approved verifier (after this request) | No approved verifier (today) |
|---|---|---|
| A chess `result` event | recorded; judged result | recorded; judged result |
| `wins` row | written, then `verified=1` in the same transaction | written with `verified=0`, never updated |
| `evidence` + verification binding | written: `module_hash`, input, output, fuel, `verification_ref` | **none** — no evidence row, no `verification_ref` |
| Reward | the rules decide the amount and the caps; **payment still gated by `pays: false`** | `pays` switched off for that call; no credit |

So the honest summary: **approval changes what a result *is* (judged, with evidence), not what it *pays*.** A
chess payout needs a separate financial decision that flips `GAMES_CHESS_PAYS` — a production configuration change
with its own approval, which this request excludes.

The provenance limit carries into this: approval proves the module reproduces all 16 published answers; it does not
make those answers independently verified, because one oracle stands behind 14 of them and two have none
(`P3-2-EVIDENCE.md` §6). An approval must not be described as making the expectations correct.

Four findings from the P3.3 review, recorded here so an approver does not mistake the tooling for more than it is.
None of them changes a byte of the package and none is a reason to refuse this request; all four are worth a
follow-up commit, and the last one decides how §7.2 item 2 must be read:

* `src/games/p3_2_package.rs` re-renders the body from the vectors, but it takes `chain_id`, `version`,
  `verifier_class` and the schema names *from the manifest* rather than from the tree. The bytes and the formatting
  are independently reproduced; those four field values are only self-consistent. They were checked against the
  vectors' own payloads (chain), `adapter::ABI_VERSION` and the in-tree verifier row during the P3.3 review, not by
  that test.
* `manifest.json`'s `submission.limits_are` says the limits are "the runtime's own ceilings". Three of them are;
  `max_run_ms` is not, because the host enforces no wall-clock ceiling — `P3-2-EVIDENCE.md` §1 says so correctly.
* `GAME_EVENTS_V1.md` attributes "no row at all" to a refusal rolling the transaction back, while an adjudication
  refusal (`BoardUndecided`, `Invalid`) returns *before* a transaction is opened. The observable claim — no row — is
  correct; the stated mechanism describes only writes that fail inside one operation.
* `Service::status` reports each game's `verified` flag as a constant, not from `approved_verifier_for`. After an
  approval of this verifier, `/api/games/status` would still say chess is unverified. The registry is the source of
  truth; the endpoint is observability that has not caught up, and it will mislead whoever reads it during P3.4.

## 9. Revocation — the rollback, and when to use it

There is no undo for a submission and none is needed: an unapproved row authorises nothing. Approval is reversed by
**revocation**, which is the only rollback:

```bash
ultranet-games verifier-revoke --id 6702ff3f71acacc18fd87dc246c37be9 --reason "<why>"
# or, with a token: POST /api/games/verifiers/{game_id}/revoke  {"reason": "…"}
```

Effect: `status 'revoked'`, `revoked_at`, `revoked_reason` on the row — the row and its history stay. The store then
re-evaluates the game: with no other approved version, `link_game` is replaced by `unlink_game`, which would return a
catalog row to `record_only` (a no-op for chess). New results stop being verified immediately; **evidence already
written stays**, because the evidence table is immutable by trigger and revocation is not a rewrite.

Revoke if **any** of these holds:

* the approved `module_hash` is not the module the service executes — i.e. §3's SHA3-256 no longer matches what the
  binary embeds;
* a production result carries an `evidence` row whose `verification_ref` does not recompute from its own input and
  output;
* the service refuses to start, or `/api/games/status` regresses, within the approval window;
* the approved vector set is not the set that was signed (`VectorsMismatch` should have caught it; if it did not, the
  commitment is not doing its job and the approval is void);
* the owner withdraws the approval for any reason.

Not a reason to revoke: a chess result arriving that the *player* disputes — that is a dispute about a game, and the
evidence row is what it is resolved against.

Revocation is a production write on the same store and needs the same authorisation as approval; it is listed here
so a failure has a defined path, not because it is granted.

## 10. Exclusions

Not covered by this request, in either field:

* **No payout change.** `GAMES_CHESS_PAYS` stays `false`; no reward unit, pool, cap, fee or policy value changes.
* **No anchoring.** `GAMES_RECORDS_URL` stays unset; nothing is anchored, and no records route is touched.
* **No AppChain transaction** of any kind, and no registry (AppChain #3) write.
* **No schema, migration or table change**; schema stays 22.
* **No change to the module, the ABI, the vectors, the referee or the runner.** The package is fixed at `1f15db7`.
* **No second verifier version**, no revocation of anything not approved by field 8, and no catalog publication.
* **No evidence backfill or deletion**, and no attempt to verify results recorded before approval.
* **No `GAMES_OPERATOR_TOKEN` change** unless field 7 grants it explicitly, as its own configuration change.
* **No push, merge, deploy or restart.** The release running now is `d8f12fc`, unchanged by this request.
* **No documentation of this request as executed.** Until a run happens and its evidence form is filled, the status
  is `REQUEST — NOT AUTHORISED`.

## 11. Approval fields

Only field 1 is filled, and it is a label the owner may rename. Every other field is a slot: writing a value there
is not a grant, and this file grants nothing. The values a field must ultimately hold are fixed by §3 and §5; the
fields themselves are decisions.

| # | Field | Value |
|---|---|---|
| 1 | Change reference for **this** change | `ULTRANET-GAMES-P3-CHESS-VERIFIER-V1` — **proposed**, the owner may rename it |
| 2 | Submitter identity | **PENDING — OWNER INPUT REQUIRED** |
| 3 | Submitter address (the wallet that signs) | **PENDING — OWNER INPUT REQUIRED** |
| 4 | Approver identity | **PENDING — OWNER INPUT REQUIRED** — must differ from field 2 |
| 5 | Approver address / path | **PENDING — OWNER INPUT REQUIRED** — CLI `--operator` 64-hex address, **or** a decision to configure `GAMES_OPERATOR_TOKEN` (a production configuration change with its own approval) |
| 6 | Authorisation to **submit** | **PENDING — OWNER INPUT REQUIRED** — one submission of the body at `1f15db7`, inside the window of field 9, under §5.1 |
| 7 | Authorisation to open the operator routes (only if field 5 chooses HTTP) | **PENDING — OWNER INPUT REQUIRED** — sets `GAMES_OPERATOR_TOKEN` in `/etc/ultranet-games/games.env`, restarts the unit; a separate change, not implied by field 8 |
| 8 | Authorisation to **approve** | **PENDING — OWNER INPUT REQUIRED** — one `verifier_approve` of `6702ff3f…` with the module of §3, after the checks of §7.1 |
| 9 | Date and execution window `[UTC start, UTC end)` | **PENDING — OWNER INPUT REQUIRED** — half-open, decided on the **host's** clock, which lags the workstation by roughly 20 s |
| 10 | Revocation authorisation (§9) | **PENDING — OWNER INPUT REQUIRED** — pre-authorising revocation would make §9 available without a second decision; not implied by field 8 |

## 12. Status

**`REQUEST — NOT AUTHORISED`.** No submission was sent, no verifier was registered, approved or revoked, no
AppChain transaction was signed, no production configuration was touched, and no schema, policy, reward, fee or
anchoring value was read in a way that changed it. The package this request binds is committed at
`1f15db745852e7fd8e30bbb7113a63dc7faf0cea` and was reviewed against that commit; the review is recorded separately.

`verified: false` on a chess result today means nobody judged it. After field 8, the receipt a judged result returns
would say `verified: true` — the *receipt* — and it would still pay nothing, because that is a different decision and
this request does not make it. What `/api/games/status` reports after field 8 is covered by §13 below.

## 13. Amendment — the two findings this follow-up closes

Appended on 2026-12-06 by the follow-up commit whose parent is `b4320f9`, in the working tree that carries this
package. **Every sentence above is left exactly as it was written**; this section states which of them the code has
since overtaken, so an approver reads one file and not a revision history. The package this request binds does not
change: `deploy/games-gate2/p3-2/submission-body.json` is still 9 443 B and `sha256 a4802dce…efcf6c`, and the
vectors, the module, the ABI and the declared limits are untouched. Nothing here is an approval and no field in §11
moves.

### 13.1 Finding 4 — the status endpoint now reads the registry, per game

Supersedes §7.1 item 5's parenthetical and §7.2 item 2's conclusion. Both said the chess flag is a per-game constant
and that the endpoint would keep reporting `false` after approval, and §7.2 therefore told an approver not to use it.

| §7 said | after the follow-up commit |
|---|---|
| `Service::status` builds `verified` as `game(&self.policy.grid, true)` / `game(&self.policy.chess, false)` | each game declares its source in `GamePolicy::verification`: `NativeEngine` for UltraGrid, `AdapterRegistry` for Ultra Chess. `GamesService::can_prove` reads that declaration; there is no per-game constant left in the endpoint |
| chess reads `verified: false`, and **still** `false` after approval | `false` before approval, **`true` after** — the flag is the registry lookup (`approved_verifier_for` plus the chain match the result hook requires) |
| "Do not use the status endpoint as a post-approval check" | it is now a valid check **of the flag**; the row is still the record of what was approved, so §7.2 item 1 remains the authoritative check and this is a second, weaker one |

What did not change, and must not be overstated: UltraGrid's flag does not move — no registry row adds to or removes
its proof, because grid's results are decided by `ultragrid::verify` in this binary against the puzzle set the day's
anchor commits to; a registry that cannot be read is an `Err`, never `verified: true`; `pays` is policy, so chess
stays `pays: false` after approval; and a *receipt's* `verified` is still not derived from this endpoint.

Tests: `games::tests::status_registry`, 11 of them — an empty registry leaves grid proved and chess unproved; a
submitted row proves nothing; an approved row proves chess and only chess; revoking takes it back and keeps the row
as `revoked`; an approval on another chain or for another game counts for neither; no registry row moves grid's
flag in either direction; a registry that cannot be read is an error rather than a claim; the response shape is
exactly the fields clients already parse; and reading the status writes no evidence. `the_public_status_shows_the_
rules_and_nothing_secret` still asserts `grid.verified && !chess.verified` and the absence of key material.

### 13.2 Finding 1 — the package's tests no longer take the package's word for it

`src/games/p3_2_package.rs` used to render the body from the vectors while taking `chain_id`, `version`,
`verifier_class` and the schema names *from the manifest*, so those four values were only self-consistent. Each is now
derived from the source that owns it, cross-checked against the manifest, and refused when the two disagree:

| Field | derived from | test that refuses a self-consistent but wrong package |
|---|---|---|
| `chain_id` | the AppChain id inside the published ABI frames themselves | `a_chain_the_frames_do_not_name_is_refused_even_when_the_package_agrees_with_itself` |
| `version` | the registry's first-version rule, through `verifier::validate_submission` | `a_version_the_registry_does_not_start_at_is_refused` |
| `verifier_class` | the class the referee implements (`Replay`) | `a_class_the_referee_does_not_play_is_refused` |
| schemas | the shipped adapter row and `docs/ULTRACHESS_REFEREE_SPEC_V1.md` | `a_schema_the_spec_does_not_name_is_refused` |
| `module_hash` | `sha3(adapters::CHESS_REFEREE)`, the bytes the service executes | `a_module_hash_that_is_not_the_referees_is_refused` |
| limits | the shipped adapter row, then checked against `RuntimeLimits::default()` | `the_package_names_the_module_the_service_runs` |
| each vector's bytes | `chess_vectors.rs`, by name | `a_vector_the_file_does_not_carry_is_refused_even_when_every_hash_agrees` |
| the signing digest | `verifier::submit_digest` over the body's own fields | `the_package_matches_the_tree_the_spec_and_the_registrys_rules` |

13 tests in that module pass, the committed body is still byte-for-byte what the tree generates
(`the_committed_body_is_what_the_tree_generates`), and the body is still a submission the registry's validator
accepts. The generator's own `--check` is unchanged, and no packaged byte moved.

**Findings 2 and 3, closed by the commit whose parent is `6dfbce3`.** Both were documentation claims this
amendment had recorded as open; neither changes a byte of the package:

* Finding 2 — `manifest.json`'s `submission.limits_are` said all four declared limits were "the runtime's own
  ceilings", which was wrong for `max_run_ms`: the host enforces no wall-clock limit, so that value is the in-tree
  row's own budget. The generator (`scripts/p32-chess-package.py`) now says exactly that, and the manifest was
  regenerated from it: the wording is the only change, and `submission-body.json` is byte-identical
  (`sha256 a4802dce…efcf6c`, 9 443 B) with the same vectors and the same `test_vectors_hash ba17d9a6…`.
  `P3-2-EVIDENCE.md` §1 already stated the limit correctly and is unchanged.
* Finding 3 — `GAME_EVENTS_V1.md` attributed "no row at all" to a rollback, while an adjudication refusal
  (`board_undecided`, `invalid`) is returned by the referee before the write transaction is opened. The document
  now separates the two mechanisms: nothing exists to roll back in the first case, and a failure inside the
  transaction — the verification binding, the lifecycle row, the credit — rolls the whole transaction back. The
  observable claim was already right; only the stated mechanism was loose.

Everything else in this request is unchanged: the package it binds is still `1f15db7`'s body, the status is still
`REQUEST — NOT AUTHORISED`, fields 2–10 in §11 are still **PENDING — OWNER INPUT REQUIRED**, and nothing has been
submitted, approved or revoked.
