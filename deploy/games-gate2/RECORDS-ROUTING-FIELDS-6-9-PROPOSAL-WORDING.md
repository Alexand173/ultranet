# Records routing — proposed wording for fields 6–9

**`GRANTED` `2026-12-04` — the drafting record of grants that were given and not used.** Fields 6–9 and field 10 of
`RECORDS-ROUTING-APPROVAL-REQUEST-V2.md` were granted by the owner on 2026-12-04, bound to
`[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)`; field 10 is **`UNUSED — NOT EXECUTED`**, because the run stopped at the gates.
This document stays the record of what each grant means and authorises nothing by itself: no host command was run, and none
may be.

| # | Field | In force in V2 | In this document |
|---|---|---|---|
| 6 | Approval of the exact scope of §2, including the artefact of §2.1 | **`GRANTED` `2026-12-04`** | the granted text, §3 |
| 7 | Acceptance of the matrix of §4 and the exclusions of §7 | **`GRANTED` `2026-12-04`** | the granted text, §4 |
| 8 | Pre-write copy of §6 | **`GRANTED` `2026-12-04`** | the granted text, §5 |
| 9 | Rollback pre-authorisation | **`GRANTED` `2026-12-04`** | the granted text, §6 |
| 10 | Final acceptance and execution authorisation | **`GRANTED` `2026-12-04` — `UNUSED`** | not drafted here; §7 |

## 1. What this document is, and is not

It is a drafting aid: the exact sentences that would fill fields 6–9 of V2 if the owner granted them, so that a grant is a
decision about **known words** rather than about an intention. It follows the pattern of
`STEP4B-STAGE3-RETRY4-FIELDS-6-9-PROPOSAL-WORDING.md`.

It is **not** an approval, not an amendment to V2, and not a change to the proposal. The document it drafts text for is:

| | |
|---|---|
| File | `deploy/games-gate2/RECORDS-ROUTING-APPROVAL-REQUEST-V2.md` |
| Commit | `8e4754a` — §9.1 entered in `08a3bba`; the expiry rule added in `8e4754a` |
| SHA-256 | `b0255471400a7666fe193396b5be33c9ca4ca0c952f38cf6940ae43ebd9071ef` |
| Lines | `413` |
| Fields 1–5 | **named** — `ULTRANET-RECORDS-GATE2-ROUTING-2026-12-04`, Vladan Jotov ×2, one administrative interval |
| Fields 6–10 | **`NOT GIVEN`** |

## 2. One thing to settle first: the interval in fields 4–5

Fields 4–5 name `[2026-12-04T11:00:00Z, 2026-12-04T11:30:00Z)`. It is **administrative**: nothing may run in it, because field
10 is unfilled. But a grant of field 9 is worded "inside the same window", and a grant of field 6 approves a write inside it.

**So the interval must be re-dated before fields 6–9 can mean anything.** Granting 6–9 against an interval that has already
passed would produce four grants that authorise a write in a period that no longer exists. The order is therefore:

```
   fields 4–5  re-dated to a future 30-minute interval  ──▶  fields 6–9 granted against it  ──▶  field 10 at the time
```

Re-dating 4–5 is a separate, smaller edit — the same three places as before (row 4, row 5, the §10 window row). **It has since
been done:** V2 now names `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` (commit `70ad820`), and no value in *this* document is
a date.

**A grant does not travel with the interval.**

> Grants for fields 6–9 apply only to the execution interval recorded in fields 4–5 at the moment those grants are given.
> Any subsequent change to either field 4 or field 5 requires explicit reconfirmation of grants 6–9; the grants do not
> transfer automatically to the new interval.

**Every `<DATE OF GRANT>` is a real date.** It is the day the owner actually gives that grant — never the window's date, never a
planned or hypothetical date, and never filled in on the owner's behalf. It must fall **before** the interval of fields 4–5
opens: a grant dated after the start of the window would authorise a period that had already begun.

**The third rule: expiry ends the authorisations.** Expiry of the interval ends, automatically, every authorisation bound to
it — the grants of fields 6–9 and the single-run authorisation of field 10 alike. **Expiry is treated exactly as a change to
fields 4–5:** a new interval requires a new date and **explicit reconfirmation of any grant given earlier**. Nothing carries
over — there is no retroactive effect, and no authorisation transfers to a later interval. **While no grant has been given
there is nothing to reconfirm**, and a new interval may be recorded on its own. These are the same three rules as V2 §9.1,
word for word, so the drafting record and the request cannot drift apart.

## 3. Field 6 — approval of the exact scope

**Proposed wording, if granted:**

> **`GRANTED`** `<DATE OF GRANT>` — the exact scope of §2: one `@records` matcher and one `handle @records` block of **`22`
> lines exactly as §2.1**, inserted immediately after the `api.ultranetwork.cc {` opening brace, routing
> `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`, `/api/records`, `/api/records/*`, `/api/apps` and `/api/apps/*` to
> `127.0.0.1:8096`, with `request_body { max_size 32768 }`, `Authorization` **preserved**, the six listed suppressions, and
> `import cloudflare-trusted-proxy`; staged in `/etc/caddy`, `root:root 0644`, hash and mode echoed **before** an atomic `mv -f`
> naming **both** operands, validated from disk, and committed with **one** `systemctl reload caddy`. The result must show
> **`+22/−0`**, **`185` lines**, `@records` **`2`**, `8096` **`1`**, and Design A's `55` inserted lines **byte-identical**.
> **No post-change hash is approved here** — none exists until the file is generated — and the artefact's SHA-256 is recorded
> in the evidence form. Nothing outside §2 is included.

**What granting it would mean:** the block text, the insertion point, the cap, the preserved header and the single reload are
approved as written; the run may proceed if every other field and precondition holds.

**What it would not approve:** the matrix (field 7), the pre-write copy (field 8), the rollback (field 9) or execution
(field 10). It approves *what is written*, not *how it is judged*, and not *whether it runs*.

**Why the wording pins counts instead of a hash.** Every Games attempt could quote an artefact hash because the bytes existed
before the window. Here the pre-image is the live file, which is not held outside the host, so the post-image is generated
inside the window. An approved hash would be a hash of something nobody had seen; `+22/−0` and `185` lines are the checkable
substitute, and `R13`/`R14` judge them.

## 4. Field 7 — acceptance of the matrix and the exclusions

**Proposed wording, if granted:**

> **`ACCEPTED`** `<DATE OF GRANT>` — the matrix `R1`–`R14` of §4 exactly as written; the attribution rules of §3, including
> that **a `404` alone proves nothing**, that the node's `access-control-allow-credentials` is the discriminator, that every
> routed path is judged against a same-window loopback reading, and that the `Authorization` claim is proven by the three
> captures rather than asserted; the exclusions of §7; and the following four points, which are the ones a reader might
> otherwise take as negotiable: `R12` accepts a **refusal** rather than a status — `413` or `502`, because the status is not
> stable on Caddy 2.6.2 — provided the cap itself passes at `32 768` with a **service-authored** answer; `R9`'s near misses
> (`/api/recordsXYZ`, `/api/appsXYZ`, `/api/games/registryXYZ`) must stay on the **node**, and one of them answered by Records
> fails the run; `R8` may be recorded `NOT TESTED` **only** on probe evidence, never to avoid a failure; **the gates `P0`–`P11`
> of §5.2 as explicit, mandatory preconditions of the run — each read inside the window by the host's clock, with `MainPID`
> recorded rather than asserted, none waivable inside the window, and any failure a STOP with no change**; and **no result is
> re-judged after the run**.

**What granting it would mean:** the owner accepts that a run can be recorded as a pass while `R12`'s refusal is a `502`, and
that a path may be left unproven where the probe found nothing to prove.

**What it would not approve:** serving anything, or any relaxation of the failure list — a `2xx` on a near miss, a path
claimed twice, the catch-all not last, or a moved Games path all still fail the run outright.

**Why it is separate from field 6:** "the right block" and "the right test" are different questions. Retry 3 approved the
bytes and failed on the criterion.

## 5. Field 8 — the pre-write copy

**Proposed wording, if granted:**

> **`GRANTED`** `<DATE OF GRANT>` — the pre-write copy `/root/gate2-backup/Caddyfile.pre-records.<STAMP>`, taken **inside** the
> window and **before** anything is written, with `cp -a /etc/caddy/Caddyfile`, verified by `cmp -s` against the source, with
> its SHA-256 recorded in the evidence form and **required to equal** `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`.
> A copy that hashes to anything else **stops the run before a byte is written**. It is this change's **rollback source** and
> is preserved after the run; it never replaces the canonical `/root/gate2-backup/Caddyfile.20261203T110339Z`, is never
> promoted to canon, and is never deleted.

**What granting it would mean:** one extra file appears in `/root/gate2-backup` before the write, and it is the file the
rollback of field 9 restores.

**What it would not approve:** deleting, moving or rewriting any artefact in that directory; using the copy as a substitute
for `P1`'s hash check; or promoting it to canon afterwards.

**Why the hash is a stop condition here and not in field 6.** The pre-image *does* have a recorded hash, so it can be checked
exactly; the post-image does not, so field 6 uses counts. Both are the strongest statement the evidence allows at their point
in the run.

## 6. Field 9 — rollback pre-authorisation

**Proposed wording, if granted:**

> **`PRE-AUTHORISED`** `<DATE OF GRANT>` — rollback to
> `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` **from the in-window copy**
> `Caddyfile.pre-records.<STAMP>`, inside the same window, triggered by **any** of: `caddy validate` returning non-zero; the
> installed file failing §2.2's assertions (`+22/−0`, `185` lines, `@records` `2`, `8096` `1`); `MainPID` changing; `NRestarts`
> rising; any `R` row failing; the window expiring before the run completes; or a step requiring a command outside §2.
> Procedure: stage to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, `root:root 0644`, hash echoed and verified **before** the
> replacement, `mv -f` naming **both** operands, a post-rename hash assertion **before** any reload, `caddy validate`, and
> **exactly one** reload. The window's reload budget is **two** — one for the write, one for the rollback — and neither is a
> restart. **Restoring `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` is explicitly not authorised:** it
> would undo Design A and take `/api/games/*` down with it. Correct end state: `e36983eb…3fb937` live, `@records=0`, `8096=0`,
> `/api/records` `404` from the node **with its header again**, and `/api/games/*` still served by Games.

**What granting it would mean:** the operator may restore the pre-change file without asking again, and the run's correct end
state is Records dark and Games live — not the pre-retry baseline.

**What it would not approve:** a third reload; a restart; rolling back to the canonical baseline; or any rollback that leaves
`@records` in the live file.

**Why the wording names the wrong target explicitly.** In this package the baseline and the rollback target are different
files, and the baseline is the one every earlier run restored. A rollback here that "restores the baseline" is a double
failure: it removes the Records handler *and* the Games route.

## 7. Field 10 — not drafted here

Field 10 — **final acceptance and execution authorisation** — has no proposed wording in this document, on purpose: it is the
owner's own act, and **a grant of 6–9 did not imply it**. It was granted separately on 2026-12-04 and left **`UNUSED`** — the
run stopped before it began, because `P9` had no staged, validated artefact and `P7` had no frozen pre-window readings.
**Nothing was run**, no host write was made and no reload was issued.

## 8. Consistency review — V2 and the five untracked analyses

Run before drafting, so that the wording above describes the documents as they actually are.

### 8.1 V2 — consistent

| Check | Result |
|---|---|
| Fields 1–5 | named, matching the commit `23751c9` body exactly |
| Fields 6–10, `State` | `NOT GIVEN`, `PROPOSED — NOT APPROVED` — unchanged |
| §2 scope the wording of field 6 quotes | `+22/−0`, `185` lines, cap `32768`, `Authorization` preserved, one reload — present and unambiguous |
| §2.1 block | `22` lines, confirmed by counting the fence |
| §4 matrix | `R1`–`R14`, including `R12`'s "refusal rather than a status" and `R9`'s near misses |
| §6 rollback | target `e36983eb…`, the in-window copy, the baseline named as **not** a source — matches field 9 |
| `GRANTED` in V2 | `0` — no grant word has leaked in |

### 8.2 The five untracked analyses — measurements sound, status rows stale

None of them contradicts V2, and none is wrong about a measurement. Four carry a **point-in-time status row** that the Games
run has since overtaken; the rows are dated records, not live claims, and none is edited here.

| File | Line | Assertion | Now |
|---|---|---|---|
| `…CHUNKED-EXPERIMENT-RESULTS.md` | 5 | "Retry 4's fields 6–10 remain `NOT GIVEN`" | **stale** — all ten granted, `EXECUTED — PASS`, live |
| `…RETRY3-LOCAL-RECONCILIATION.md` | 137 | "Retry 4 — unchanged: `PROPOSED — NOT APPROVED`; fields 6–10 `NOT GIVEN`" | **stale** — same |
| `…RETRY4-FIELDS-6-9-PROPOSAL-WORDING.md` | 3–14, 23, 106–108 | "fields `NOT GIVEN`"; "unchanged at `1ff2e92`" | **stale** — the request was updated at `1c78feb` to `EXECUTED — PASS` |
| `…U3-RESULTS.md` | 160 | "Retry 4 — unchanged — `PROPOSED — NOT APPROVED`, fields 6–10 `NOT GIVEN`" | **stale** — same |
| `…CHUNKED-EXPERIMENT-PLAN.md` | 3 | "`PROPOSED — NOT APPROVED` … running it is not authorised" | **superseded** by its own `RESULTS`, which records 80 requests run locally |

**What still holds in all five:** no production host contact; no criterion changed; `Class E`/`S`/`U` unchanged; `U3`'s
`UNCLASSIFIED` shape recorded and **not adopted**; and no record of the Records PID or of the baseline being current.

**What this review does not do:** it does not edit those files, does not retro-date their status rows, and does not treat their
staleness as evidence of anything. If the owner wants them brought current, that is a separate instruction.

### 8.3 One cross-check that matters for `R12`

The local experiment measured a **declared-length** over-cap body on Caddy 2.6.2 as `502`, empty, with exactly one log line —
not `413`. `R12` already words its refusal as "`413` or `502`, either shape — the status is not stable on 2.6.2", so the matrix
and the experiment agree. A reader who assumes `413` would wrongly fail the row.

## 9. Status

| Item | Value |
|---|---|
| Fields 6–9 | **`GRANTED`** `2026-12-04`, bound to `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)` |
| Field 10 | **`GRANTED`** `2026-12-04` — **`UNUSED`** |
| Execution | **`NOT EXECUTED — STOP`** — `P7` and `P9` could not pass; no host write, no reload |
| On expiry of the interval | all five grants lapse; a new interval needs a new date and reconfirmation |
| Change to V2 by this document | **none** — the four texts are carried in **V2 §9.1** (`08a3bba`), which is the operative copy; V2 carries the same three rules (`8e4754a`), and this document mirrors them so the two cannot describe different rules. This document stays the drafting record and the description of what each grant would mean |
| Precondition before 6–9 | **met** — fields 4–5 name `[2026-12-04T11:15:00Z, 2026-12-04T11:45:00Z)`; any grant must still precede that opening (§2) |
| Host commands in preparing this | **none** |
| Inherited from any Games grant | **nothing** |

**Nothing here is approved. The four fields stay `NOT GIVEN` until the owner says otherwise, one field at a time.**
