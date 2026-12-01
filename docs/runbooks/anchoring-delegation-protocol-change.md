# Anchoring delegation — the L1 protocol change, specified

**Status: design only. Not implemented, not activated, not deployed.** This document specifies the
change that would let an AppChain owner authorise another key to anchor *and nothing else*. Nothing in
the Games platform programme implements it: the anchor admission path in `src/lib.rs` still admits the
owner alone, there is no delegation record in any database, and no service holds a delegate credential.

It exists so the change can be reviewed before it is authorised, and so the Games side can be written
against a shape instead of a guess. The seam that consumes it is `src/games/authority.rs`, which today
refuses every delegation request rather than approximating one.

---

## 1. What exists today (read from source, not assumed)

| Fact | Where |
|---|---|
| An `AppChainAnchor` is admitted only when the sender **is** the chain's owner | `src/lib.rs:2469-2476` |
| The check is `chain.owner != tx.sender`, read from the persisted ledger | `src/lib.rs:2473` |
| Anonymous signing needs no key and changes nothing; a key-bearing signature goes through the game event verifier | `src/games/service.rs` (`unsign`/`sign`), `docs/GAME_EVENTS_V1.md` |
| Chain ownership is transferable by the owner, and only by the owner | `src/lib.rs:2478-2489` |
| The anchor worker signs locally with the owner key it is configured with | `src/games/cli` (`anchor-register`/`anchor` commands), `src/games/anchor.rs` |
| No node table records who may act for a chain | node schema has `appchains` only; nothing named `delegation` |

So "delegation" today means exactly one thing: the owner shares their key with the service, which is
custody. That is why it is not offered.

## 2. The change being specified

Two payload variants, admitted by the same rules as the rest of the AppChain family:

```text
AppChainDelegate       { chain_id: u32, delegate: [u8;32], scope: u8, expires_at: u64, nonce: u64 }
AppChainRevokeDelegate { chain_id: u32, delegate: [u8;32], nonce: u64 }
```

`scope` is a bitfield. The only bit defined here is `SCOPE_ANCHOR = 0b0000_0001`. A delegate with the
anchor bit may submit `AppChainAnchor` for that chain and may not submit `AppChainRegister`,
`AppChainTransferOwner`, another `Delegate` or `RevokeDelegate`, or any transfer of value. Bits 1–7 are
reserved and must be zero on admission, so a later scope cannot be granted by a signer that predates it.

### 2.1 Admission

Extend the `AppChainAnchor` arm at `src/lib.rs:2469` to:

```text
if tx.sender == chain.owner                     -> allowed (unchanged)
else if a live delegation (chain_id, tx.sender) exists
        and its scope includes ANCHOR
        and tx.timestamp <= expires_at
        and the delegation's nonce is the chain's current delegation nonce -> allowed
else                                            -> refused, as today
```

`AppChainDelegate` and `AppChainRevokeDelegate` themselves are admitted only from `chain.owner`, exactly
as `TransferOwner` is at `src/lib.rs:2481`. There is no path by which a delegate creates or extends a
delegation, so authority can never grow: it is granted by the owner and only by the owner.

### 2.2 Expiry and revocation

- `expires_at` is an absolute Unix time, at most `MAX_DELEGATION_HORIZON` (90 days) after inclusion.
  A delegation with no expiry is not expressible.
- A revocation is a normal transaction; it takes effect for every anchor in a block *after* the one that
  contains it. Anchors already in an earlier block stand, because they were admitted under authority that
  existed then — the same rule that lets a chain transfer not rewrite history.
- Revocation is idempotent: revoking a delegation that does not exist or has already been revoked is a
  no-op rather than an error, so an operator retrying a lost transaction cannot fail twice.

### 2.3 Nonces

Each chain carries one `delegation_nonce`, incremented by every `Delegate` and `RevokeDelegate`. It is what
makes a delegation's identity exact and prevents an old delegation being replayed after a revocation of a
different one. It is deliberately **not** the transaction nonce space: anchor admission reads it from the
ledger, the same way it reads `chain.owner`.

### 2.4 Who owns the table — and who does not

The record belongs to the **node's** database and its own migration path, next to `appchains`. It is **not**
part of the Games migration sequence (`src/games/store.rs`), it must never be added there, and this
programme does not add it anywhere. If the L1 change is approved later, it ships as a node migration with
its own schema-version bump and the same older-binary refusal rule the node already applies.

## 3. What the Games side may hold

Nothing, today. When the capability exists, the service's shape is already fixed by `src/games/authority.rs`:

- `AnchoringAuthority::owner_only(owner)` is the only constructor. There is no `from_delegate`, no
  configuration key that supplies a delegate key, and no fallback to the owner's key when a delegate is
  named. A delegation request is refused with `DelegationUnavailable`.
- No delegate credential is stored, derived or transmitted by the service. If a delegation is ever
  supported, the delegate still signs **locally** with a key the service does not have — the shape is the
  same one Android uses for owner-signed actions, not a server-held key.
- A refusal is a refusal: `authorise` returns `Err` and the anchor is not submitted. Falling back to the
  owner would make "the delegate could not sign" look like "the owner signed", which is the failure this
  seam exists to make impossible.

## 4. Why this needs separate approval

1. It changes the **admission rule of a money-bearing transaction** (`AppChainAnchor` is what Games pays
   against), so a mistake admits an anchor from a key that should not have one.
2. It adds state to consensus. A schema bump on the node is a coordinated upgrade with a rollback story,
   not a service deploy.
3. Scope, expiry and revocation each have a subtle wrong version: a scope bit that is not enforced, an
   expiry read from the block's timestamp instead of the transaction's, or a revocation that also voids
   already-admitted anchors. Each is a review question, not an implementation detail.

Until all three are answered and the change is separately approved, the answer to "can a delegate
anchor?" is no — and the code says so in the place a caller would look.

## 5. What this programme did and did not do

| Done | Not done |
|---|---|
| This document: the change, its admission rule, its state, its failure modes | Any L1 payload variant |
| `src/games/authority.rs`: the seam, with tests that it refuses | Any node migration or table |
| A statement in the seam that the owner alone is admitted | Any delegate key, credential or custody |
