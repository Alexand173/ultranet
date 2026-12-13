# P3 readiness — verifier registration and approval (read-only assessment, 2026-12-06)

Nothing in this document was executed against the registry. It records what exists, what is missing, and the
exact commands P3 would use, so the execution window starts from facts rather than from rediscovery.

## 1. The Chess verifier module

| | |
|---|---|
| Path in the repository | `src/games/adapters/chess-referee.wasm` |
| Size | 40 597 bytes |
| SHA-256 of the file (checksum) | `9ac5e69ec0ccd1712e6034c1dbfa02d7555b93391779d0209b4726d82cc131a5` |
| SHA3-256 of the file (**the registry identity**) | `4d2385867b14303a6c86400f6b9879c5a3c72fd970ff9812760ec91af28f929a` |
| How the service uses it | embedded at build time (`src/games/adapters.rs`, `CHESS_REFEREE`), loaded by `adapter::AdapterModule::compile` per run |

**`4d238586…` and `9ac5e69e…` are the same 40 597 bytes, not two versions.** The registry stores the module as a
SHA3-256 digest (`module_hash`), because `verifier_approve` compares `sha3(module)` with the submitted hash; the file
checksum quoted in this document is SHA-256. Measured on the deployed commit:

```
sha256   9ac5e69ec0ccd1712e6034c1dbfa02d7555b93391779d0209b4726d82cc131a5   40 597 bytes
sha3    4d2385867b14303a6c86400f6b9879c5a3c72fd970ff9812760ec91af28f929a
```

**Provenance.** The file is byte-identical at `45094dc` (the commit the previous deployed binary was built from),
`3fd4091` (`feat/games-marketplace`), `53f587a` (test-only oracle) and `d8f12fc` (deployed release), and P1 changed
no file under `adapters/`. The referee therefore did not change in P1, and the earlier-recorded `4d238586…` and the
current `9ac5e69e…` describe one artefact.

**It is the module inside the running binary.** The release artefact (`sha256 862fd470…`) contains these 40 597
bytes verbatim at offset 2 071 648 — the installed file is byte-identical to the artefact, so the referee the
service executes is this exact file.

**Which module is for the registry:** this one, and only this one. The approval CLI takes a path to the exact
bytes and compares `sha3`; the expected value in the row is `4d238586…`. The module on `main` is a **different
implementation** (different blob, `f53f214d…`); approving it would name a judge the service does not run.

## 1a. What the registry controls, and what it does not

This is the part that must not be overstated:

* `verifier_registry` stores **`module_hash` and `test_vectors_hash`, not module bytes**. No column holds a module.
* At result time the service compiles `adapters::CHESS_REFEREE` — a compile-time constant — and asks the registry
  only whether that identity may authorise the result (`approved_verifier_for`, then
  `Verifier::authorises(CHESS_REGISTRY_ID, sha3(CHESS_REFEREE), version)` and `chain_id`).
* So **approval gates whether the embedded module's verdict counts; it cannot substitute different bytes.**
  Replacing the referee requires a new binary and a new approval; it is not an operational step.
* The approval run still proves something real: `verifier_approve` executes **every submitted vector** against the
  supplied bytes under the row's limits, so the approved digest is the digest of a module that reproduces the
  published answers.
* If P3 expects the registry to supply the bytes that run, that capability does not exist in this codebase. It
  would be an implementation change, not a window step, and it must be decided before P3 is scheduled.

## 2. ABI and input/output schema

Adapter ABI **1**. The module must export `memory`, `adapter_abi_version`, `input_buffer`, `input_capacity`,
`output_buffer`, `adapter_run`, and import nothing.

```text
input  = u8(abi=1) ‖ player[32] ‖ u32le(payload.len()) ‖ payload      (built by adapter::transcript_input)
output = u8(abi) ‖ u8(outcome) ‖ u32le(score) ‖ digest[32]            (38 bytes, OUTPUT_BYTES)
outcome: 0 invalid · 1 win · 2 loss · 3 tie · 4 cancelled  (relative to the player in the input)
```

The registry row's `input_schema` and `output_schema` are free-form names of at most 64 characters; the shipped
module's own documentation and `docs/ULTRACHESS_REFEREE_SPEC_V1.md` are the contract the bytes implement.

## 3. Runtime limits

`adapter::RuntimeLimits::default()`, applied by both the approval run and the result hook:

| Limit | Value |
|---|---|
| `max_module_bytes` | 262 144 (256 KiB) |
| `max_memory_pages` | 16 (64 KiB each) |
| `fuel_per_run` | 5 000 000 |
| `max_payload_bytes` | 4 096 |
| `max_call_depth` | 128 |

A submission may declare tighter limits; approval executes the vectors under the row's own values.

## 4. Test vectors

`src/games/chess_vectors.rs` holds **16** pinned vectors — 14 adjudicated scenarios (mate read from each side, a
draw by each rule that has one, an undecided board, two illegal requests, castling, en passant, promotion, one
120-ply game) and 2 hand-built malformed frames — each with `input`, `expected_output` and both hashes:

*(2026-12-13: the set is **17** — `random-start/scholars-mate-from-a-shuffled-back-rank` was added through the
existing `FEN_START` mechanism, and neither the module nor the ABI changed. The figures above and the quoted
output below are this assessment's 2026-12-06 state.)*

```bash
python3 scripts/chess-vectors.py --check
# src/games/chess_vectors.rs matches the generator (16 vectors)
```

The set is behind `#[cfg(test)]`, so it is **not** part of the shipped binary and there is **no stored
`test_vectors_hash`** anywhere: the commitment is computed by `verifier::vectors_hash` over the exact submitted
set at submission time and re-checked at approval.

The bytes are in that file, so nothing has to be measured from the module to obtain them. What was missing was the
submission body — the fields, the vector order and the commitment. It now exists, built from the vector file
without running the referee: [`p3-2/`](p3-2/), whose `submission-body.json` is what an owner signs
(`P3-2-EVIDENCE.md` §8) and whose `manifest.json` records every vector's bytes, both digests and its provenance.
That provenance is one independent rules engine, not two, and two vectors have no oracle at all — see
`P3-2-EVIDENCE.md` §6 before describing the package as verified.

## 5. Registry state in production (read-only, 2026-12-06)

| Table | Rows |
|---|---|
| `verifier_registry` | 0 |
| `verifier_test_vectors` | 0 |
| Database schema | 22 |

`approved_verifier_for("chess")` therefore returns none, and `/api/games/status` reports chess as
`"verified": false`. Nothing has been submitted, approved or revoked.

## 6. Commands, as this branch actually implements them

**Submit** — HTTP only; there is no `verifier-submit` CLI command.

```bash
POST /api/games/verifiers
# body: game_id, version, module_hash, abi_version, class, input_schema, output_schema, limits,
#       test_vectors[] (each with input, expected_output, and their hashes), nonce, timestamp, public_key, signature
# cap: 2 162 688 bytes (2 × MAX_VECTOR_BYTES + 64 KiB)
```

The body carries a signed submission proof; the signature is the authorisation. The submitter's address must
differ from the approver's (`SelfApproval` is refused).

**List**

```bash
GET /api/games/verifiers/{game_id}            # metadata, unauthenticated (accepted residual risk, SECURITY.md §5.1)
GET /api/games/verifiers/{verifier_id}/public
ultranet-games verifier-list                  # on the host, opens the store directly
```

**Approve** — two paths, and only one of them is open on the deployed host:

```bash
# a) on the host, as root; executing every published vector against the supplied bytes is part of it
ultranet-games verifier-approve --id <verifier id> --module /path/to/chess-referee.wasm --operator <64-hex address>

# b) over HTTP, requires GAMES_OPERATOR_TOKEN and the X-Games-Operator-Token header
POST /api/games/verifiers/{game_id}/approve     # body: {"module": "<hex of the exact module bytes>"}
```

**Revoke**

```bash
ultranet-games verifier-revoke --id <verifier id> --reason "..."
POST /api/games/verifiers/{game_id}/revoke      # same operator token
```

## 7. How it is proved that the verdict is the approved identity's

1. `verifier_approve` refuses a module whose `sha3` is not the `module_hash` the submission named, and then
   **executes every published vector** against those bytes under the row's fuel and memory; the row becomes
   `approved` only if every run reproduces the published output byte for byte.
2. The chess result hook asks the registry for the approved verifier and accepts it only when
   `Verifier::authorises(game_id, sha3(CHESS_REFEREE), version)` holds **and** `chain_id` matches the event.
   So the approved identity is compared against the module the binary itself embeds, per request.
3. Each judged result writes an `evidence` row carrying `module_hash`, the input, the output, the fuel and
   `verification_ref = SHA3("UltraVerify/transcript/v1" ‖ module_hash ‖ u64le(len(input)) ‖ input ‖ output)`. The
   `evidence` table is immutable by trigger, so the judgement cannot be re-labelled.
4. An auditor recomputes `sha3` of the module at the deployed commit and compares it with the registry row and
   with the `evidence.module_hash` of the results in question.

## 8. Why an unapproved or failed verification cannot pay

* One transaction writes the event, the `wins` row (`verified=0`), the `evidence` and `verified_state` rows, then
  `verified=1`, then the credit. Any refusal rolls back all of it — proved by
  `a_result_rolls_back_when_the_evidence_binding_cannot_be_written`, `…_lifecycle_row_cannot_be_written`,
  `…_reward_cannot_be_credited`, and by the invariant query in
  `a_verified_receipt_always_has_its_evidence_and_a_credit_always_has_a_judgement`.
* With no approved verifier the receipt is still written (`verified=0`), no binding exists, and the policy's
  `pays` flag is switched off for that call: `a_result_no_approved_verifier_judged_is_recorded_unverified_and_pays_nothing`.
* Production currently has chess `pays:false`, so even a judged result pays nothing until a financial decision
  changes that — a separate approval, not part of P3.

## Blockers before P3 can run

1. **The submission is unsigned.** The body, its 16 vectors (17 since 2026-12-13) and the commitment exist as of P3.2
   ([`p3-2/`](p3-2/)), but no wallet has signed it: `nonce`, `timestamp`, `public_key` and `signature` are empty,
   and the submitter's address is the address that signature proves. Submission must come first, and before that
   a key must be designated.
2. **HTTP approve/revoke are closed on this deployment.** `GAMES_OPERATOR_TOKEN` is not set, so the operator
   routes answer `404` by design (an unconfigured service hides them). Approval is possible only through the CLI
   on the host, or by setting the token — a production configuration change with its own approval.
3. **Chess is `record-only` (`pays:false`).** P3 can add a verifier and evidence; it cannot create a payout
   without a separate financial approval, which the P3 scope excludes.
4. **Anchoring is not enabled** (`GAMES_RECORDS_URL` unset). Not a payout blocker, but evidence cannot reach the
   `checkpointed`/`anchored` states, and the deletion guard's default `anchor_required=1` means such rows can
   never be deleted under the retention policy.
5. **Approver identity.** `verifier_approve` refuses self-approval and needs `--operator` as a 64-hex address
   distinct from the submitter's; that pair has not been designated.
6. **The registry does not supply the executed module.** It authorises an identity; the bytes that run are the ones
   compiled into the binary (§1a). If P3 is meant to prove "the registry decides *which* module runs", that is not
   what this code does, and the expectation has to be settled before the window rather than discovered inside it.
