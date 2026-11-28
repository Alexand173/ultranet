# Checkpoints: the Stage 4 → Stage 6 contract

Stage 4 seals verified game evidence into numbered checkpoints and anchors each one on its AppChain through the
existing owner-signed transaction path. Stage 6 will delete evidence. This document is the interface between
them: what Stage 6 may rely on, what it may not, and what it must establish for itself before it deletes
anything.

Nothing here is inferred from a date, a sequence range, or "there is a confirmed checkpoint for the game".
Membership is a table.

## 1. The authoritative relationship

```
checkpoint_membership
  evidence_id   INTEGER PRIMARY KEY   -- wins.id. Exactly one checkpoint, ever.
  checkpoint_id TEXT NOT NULL         -- checkpoints.checkpoint_id
  leaf_index    INTEGER NOT NULL      -- position in the Merkle tree, 0-based
  leaf          BLOB(32) NOT NULL     -- the commitment to that evidence record
```

`evidence_id` is the **primary key**. An evidence record can belong to at most one checkpoint for the whole life
of the database — ambiguity is unrepresentable, not merely avoided. `UNIQUE (checkpoint_id, leaf_index)` means a
checkpoint cannot list two records at one position.

The evidence itself is the `wins` row (`store.rs`, `CREATE TABLE wins`): `id`, `game`, `address`, `day`, `item`,
`moves`, `detail`, `verified`, `reward_units`, `outcome`, `reason`, `client`, `created_at`.

`checkpoints` holds, per checkpoint: `checkpoint_id`, `game_id`, `chain_id`, `checkpoint_number`,
`checkpoint_root`, `merkle_root`, `previous_checkpoint_hash`, `idempotency_key`, `evidence_count`,
`first_evidence_id`, `last_evidence_id`, the verifier binding (`verifier_id`, `verifier_version`,
`verifier_module_hash`, `verifier_vectors_hash`), `policy_version`, `status`, `anchor_tx`, `anchor_sequence`,
`attempts`, `last_error`, `created_at`, `updated_at`, `confirmed_at`.

## 2. What `confirmed` means

```
built ──► pending ──► submitted ──► confirmed
```

| State | Meaning |
|---|---|
| `built` | The row exists and the root is computed. Nothing was sent. |
| `pending` | An attempt was recorded **before** the signer ran. The outcome is unknown. |
| `submitted` | The node accepted a transaction; `anchor_tx` is recorded. **Not** confirmation. |
| `confirmed` | `find_anchor(chain_id, checkpoint_root)` returned an anchor: the ledger holds this root on this chain. |

`confirmed` is set only from a ledger read (`GamesChain::find_anchor`, `chain.rs`). A transaction hash, a CLI
success line, an HTTP 200 from the Records Service, a timeout — none of them confirm anything. Every anchorer
failure is treated as *ambiguous* (`anchor.rs`), so a failed checkpoint stays `pending` with `last_error` and its
evidence untouched.

Confirmation also records `anchor_sequence` and `confirmed_at`. Because the L1 anchor transaction carries one
32-byte hash and nothing else, `checkpoint_root` is the whole identity: game, chain, sequence, predecessor, the
evidence count and range, the Merkle root and the verifier binding are all inside it (`checkpoint.rs`,
`checkpoint_root`).

**Anchored is not verified.** The root commits to *which* results were recorded. It says nothing about whether a
player was human, and nothing per-row about which module judged anything.

## 3. How Stage 6 checks membership

From the store (`GamesStore`, `src/games/checkpoint.rs`):

```rust
// Which checkpoint covers this evidence, whatever its state.
store.checkpoint_covering_evidence(evidence_id) -> Option<Checkpoint>

// Which *confirmed* checkpoint covers it. The anchoring prerequisite, and only that.
store.confirmed_checkpoint_covering_evidence(evidence_id) -> Option<Checkpoint>

// Every record a checkpoint covers, in tree order.
store.checkpoint_members(checkpoint_id) -> Vec<CheckpointMember>
```

From the service (`GamesService`, `src/games/service.rs`), the same two questions with `GamesError` mapping:

```rust
service.checkpoint_covering_evidence(evidence_id)
service.confirmed_checkpoint_covering_evidence(evidence_id)
service.checkpoints_for_game(game_id)
```

Underneath, both are one query:

```sql
SELECT ... FROM checkpoints WHERE checkpoint_id =
  (SELECT checkpoint_id FROM checkpoint_membership WHERE evidence_id = ?1)
```

A deletion guard is therefore:

```rust
let Some(checkpoint) = store.confirmed_checkpoint_covering_evidence(evidence_id)? else {
    // Not anchored, or covered by a checkpoint that is not confirmed: keep the evidence.
    return Ok(Keep);
};
// Anchoring is satisfied. Every other Stage 6 precondition still has to hold.
```

## 4. Fields Stage 6 must persist before it deletes

A checkpoint is a commitment, not an archive. Before deleting an evidence record, Stage 6 must be able to answer
"what was deleted, and what was it part of?" without the row:

| Field | Where it comes from |
|---|---|
| evidence id | the row being deleted |
| checkpoint id | `checkpoint_membership` / `checkpoint_covering_evidence` |
| game id, AppChain id | `checkpoints.game_id`, `checkpoints.chain_id` |
| checkpoint sequence | `checkpoints.checkpoint_number` |
| Merkle root | `checkpoints.merkle_root` |
| the leaf | `checkpoint_membership.leaf` — the 32 bytes this record contributed |
| anchor transaction and confirmation | `checkpoints.anchor_tx`, `anchor_sequence`, `confirmed_at`, `status` |
| verifier binding at checkpoint level | `verifier_id`, `verifier_version`, `verifier_module_hash`, `verifier_vectors_hash` |
| evidence count and range | `evidence_count`, `first_evidence_id`, `last_evidence_id` |
| policy version in force | `policy_version` |

`checkpoint_membership` rows are retained after deletion. They are what makes a checkpoint verifiable without
the evidence: the leaf is stored, so an old inclusion proof can still be recomputed and compared with
`merkle_root`. Deleting membership rows would destroy the only record of what a confirmed anchor committed to.

## 5. Why confirmation is necessary but not sufficient

Confirmation proves one thing: the checkpoint containing this evidence is anchored on the AppChain, so the
evidence existed by then and was not altered afterwards. It proves nothing about:

* **disputes** — a disputed record must never be deleted, confirmed or not. There is no dispute concept in this
  schema; Stage 6 owns it and must hold the record until the dispute is closed;
* **payout dependencies** — a confirmed checkpoint does not mean the result was paid, or that a payout is not
  still in flight;
* **anti-replay** — `wins` is part of the anti-replay surface (`UNIQUE (game, address, day, item)`, the chess
  unique index). Deleting a row frees that key, and a replayed submission would then be accepted as new;
* **retention policy** — the checkpoint policy decides *when* a checkpoint is built; it says nothing about how
  long evidence is kept;
* **per-row verification** — see §6.

Stage 6 must add its own preconditions on top of this one. The rule is: confirmation is an **entry condition**,
never the decision.

## 6. The per-row verifier-binding limitation

`wins.verified` is a bare boolean. It records that the service verified the answer — for grid, that the built-in
adapter replayed it; for chess, it is false because a reported result cannot be verified. There is **no**
`verification_ref`, no transcript hash, and no per-row verifier id or module hash.

A checkpoint records the verifier that was approved for the game *when the checkpoint was built*
(`verifier_id`, `verifier_module_hash`, `verifier_version`, `verifier_vectors_hash`), or NULL when no verifier was
approved and the game's catalog row does not claim a verified scheme. That binding is a **game-level fact**:

* it does not prove that row 42 was judged by that module;
* it does not prove that row 42's transcript still exists;
* a revocation drops the binding from later checkpoints, so an old checkpoint's binding describes the past, not
  the present.

Stage 6 must therefore add the per-row binding — `verification_ref`, transcript hash, verified state — before any
deletion is permitted, and must refuse to treat a checkpoint-level binding as if it were one.

One further consequence worth stating: because the checkpoint is built over `wins` rows and their `verified`
flag, eligibility is decided at build time. A row that was ineligible then (`verified = 0`) is not in the
membership and no amount of later change makes it belong to that checkpoint.

## 7. What Stage 6 owns, unchanged by Stage 4

* disputes and their hold on deletion;
* payout dependencies and in-flight transfers;
* anti-replay after deletion (the unique keys a row occupied);
* the retention decision itself, and the audit that must still verify a re-supplied transcript after deletion;
* evidence deletion, in one transaction, that leaves nothing half-deleted.

## 8. Operations

```
ultranet-games checkpoint-policy --game <id> --chain <id> --threshold <n> --interval <seconds> [--disable]
ultranet-games checkpoint-list [--game <id>]
ultranet-games checkpoint-build          one pass: settle outstanding, then build and submit what is due
ultranet-games checkpoint-resolve --game <id> --number <n> --not-submitted --note "..."
```

There are no defaults for threshold or interval: a policy exists only because an operator wrote one, and a game
without a policy is not checkpointed at all. A game with an enabled policy is anchored by its checkpoints; its
day anchor stands down so the same evidence is not committed to twice.

`checkpoint-resolve --not-submitted` is the only resolution an operator may make. It says "nothing was sent" and
returns the checkpoint to `built`. There is deliberately no "mark it confirmed": only the ledger may confirm.

A checkpoint that cannot be settled blocks the next one for its game. That is intended — a gap in the chain of
predecessors would make continuity unverifiable, and forking is worse than waiting.
