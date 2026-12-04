# Evidence form V3 — public routing for the Records Service

> ## `PROPOSAL FOR REVIEW — NOT AN APPROVAL. DOES NOT CHANGE ANY GRANT.`
>
> This is the **form** a run would be recorded in. It grants nothing, amends nothing, and takes no position on the window: the
> grants of `RECORDS-ROUTING-APPROVAL-REQUEST-V3.md` fields 4–10 stand exactly as given, and nothing here extends, renews or
> narrows them.
>
> **It is unfilled.** Every `⌷` is written while the window is open. A form that carries a result before the run is not a form.
> The identity values that V3 already fixes — the reference, the request anchor, the artefact — are stated in §1 and are not
> slots: this form records them, and asks nothing of them.

**No earlier form is used.** This one binds to V3, and to nothing else; a form bound to a superseded request is not a record of
this change, whatever it is filled with.

## 1. Identity

**The change reference is already named.** V3 field 1 carries it; this form records that value and imposes nothing on it.

| Item | Value |
|---|---|
| Change reference | `ULTRANET-RECORDS-GATE2-ROUTING-V3-2026-12-04` — V3 field 1 |
| Approval request | `RECORDS-ROUTING-APPROVAL-REQUEST-V3.md` — blob `2685d1820e81a404fa9eb31441b11a37e2388cbe`, sha256 `e9fbdd1b4a0aea13d15139fb13096d166b2168a652f27b9008bd76072bf213ab`, `197` lines |
| Proposal bound to the request | none — V3 carries no proposal anchor |
| Windows granted | fields 4–10, for `[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)` |
| Post-image artefact applied | `artefacts/Caddyfile.records.eb4f4448` — sha256 `eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`, `5 698` B, `185` lines |
| Pre-image in the live path at the window | ⌷ — must equal `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, `4 888` B, `163` lines |
| Block the artefact was built from | `96f4eb312a0c01027f723a36089ebf3d826861620bb75b3702f2b8b36d2c1b53`, `657` B, `22` lines |
| `R10` frozen reading | `artefacts/r10-baseline.json`, captured `2026-12-04T12:11:31Z` |
| Operator | ⌷ |

## 2. The window

| Item | Value |
|---|---|
| UTC interval, as granted | ⌷ — must be `[2026-12-04T13:30:00Z, 2026-12-04T14:00:00Z)` |
| Europe/Belgrade interval | ⌷ — must be the same instants, `14:30–15:00 CET` |
| Host clock at open / close | ⌷ / ⌷ |
| Applied at | ⌷ |
| Restored or left live at | ⌷ |
| Reload budget used | ⌷ of `2` |

## 3. Preconditions `P0`–`P11` — read in-window, by the host's clock

Carried unchanged from V3 §5.

| Gate | What it asserts | Value read | Time | Pass |
|---|---|---|---|---|
| `P0` | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` records **`PASS`**; `/api/games/status` answers `200` at the edge | ⌷ | ⌷ | ⌷ |
| `P1` | live file `e36983eb…3fb937`, `163` lines, `4 888` B, `root:root 644`, `@records=0`, `8096=0` | ⌷ | ⌷ | ⌷ |
| `P2` | `/root/gate2-backup/Caddyfile.20261203T110339Z` present, hashes `52111a8c…7578bf` — **not this change's rollback source**, only evidence it was never consumed as one | ⌷ | ⌷ | ⌷ |
| `P3` | Caddy `active`, `MainPID 117984`, `NRestarts 0` | ⌷ | ⌷ | ⌷ |
| `P4` | configuration in force `a6e96315…0541`, `5 815` B normalised, admin API `200` | ⌷ | ⌷ | ⌷ |
| `P5` | `ultranet-records` `active`, `MainPID` recorded in-window, `:8096` owned by that PID | ⌷ | ⌷ | ⌷ |
| `P6` | the probe re-read in-window agrees with its recorded baseline; a route that changed its answer, or a `404` that was not one, is a STOP | ⌷ | ⌷ | ⌷ |
| `P7` | the frozen pre-window readings for `R9`, `R10`, `R11` captured — `R10` against `artefacts/r10-baseline.json` | ⌷ | ⌷ | ⌷ |
| `P8` | node-header discriminator confirmed on `/api/validate` | ⌷ | ⌷ | ⌷ |
| `P9` | artefact hashes `eb4f4448…`, `+22/−0`, `185` lines, `caddy validate` `rc=0` | ⌷ | ⌷ | ⌷ |
| `P10` | ≥ `1 MiB` free; no `.Caddyfile.*` left by an earlier run; no `Caddyfile.pre-records.*` present | ⌷ | ⌷ | ⌷ |
| `P11` | window open by the **host's** clock with ≥ `900` s remaining | ⌷ | ⌷ | ⌷ |

**STOP** if any value in the last column is not `pass`. A STOP is recorded in §9 with the gate that stopped it, and **no write
follows**. A STOP is not a failed verification — nothing was verified, because nothing was done.

## 4. Verification matrix `R1`–`R14`

Every request carries a fresh `?probe=<16 hex>`; requests are serial. Records: `records-gate.mjs --state post` run **on the
host**, with `run.json`, `run.tsv` and `r12.json` attached.

`R9` is **two** paths and `R10` is **four** — that is V3 §4, and it is also what the harness implements (`R9a`–`R9b`,
`R10a`–`R10d`).

| Row | Request | Nonce | Edge | Loopback | Body | Journal lines | Result |
|---|---|---|---|---|---|---|---|
| `R1` | `GET /api/records/status` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R2` | `GET /api/games/g` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R3` | `GET /api/games/g/{id}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R4` | `POST /api/games/g`, `{}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R5` | `POST /api/records`, `{}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R6` | `POST /api/apps`, `{}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R7` | `GET /api/games/registry/days/{date}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R8` | `GET /api/records/v1/status` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R9a` | `GET /api/recordsXYZ` — must stay the **node** | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R9b` | `GET /api/appsXYZ` — must stay the **node** | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R10a` | `GET /api/games/status` — must not move | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R10b` | `GET /api/games/explore` — must not move | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R10c` | `GET /api/games/grid/day` — must not move | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R10d` | `GET /api/games/registryXYZ` — must not move; **answered by Games before and after** | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R11` | `/internal/v1/anchor`, `GET` and `POST` — `404` at the edge | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R12` | `POST /api/records` at `32 768` B, then `32 769` B | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R13` | design integrity — static, §6 | — | — | — | — | — | ⌷ |
| `R14` | `caddy adapt` of the installed file — static, §6 | — | — | — | — | — | ⌷ |

**`R10` is a comparison, not a memory.** `status`, origin and content type are compared to `artefacts/r10-baseline.json`;
`UNCHANGED` passes the row, `MOVED` fails it, and an observation that did not reach a process is `UNAVAILABLE`, which is not a
pass. Where the frozen reading is absent the comparison cannot be made, and the row cannot pass. Body length is recorded, not
compared.

**`R12`, exactly as granted.** Three conditions, and all three are required for `PASS`:

| Check | Expected | Fails when |
|---|---|---|
| exactly `32 768` B | an answer **generated by the Records service** — non-empty JSON carrying its own `code` | an empty edge refusal at exactly the cap: the edge refused one byte early |
| `32 769` B | `413` or `502`, **empty** body | any `2xx`, any body, any status outside `{413, 502}` |
| the journal | no evidence that the over-cap body was parsed or handled at the application level | a nonce-matching line showing a parse or an application-level answer |

`R12` returns `PASS`, `FAIL` or **`INCOMPLETE`**, and the three are not interchangeable — see §7.

**`grid/answers` is probed and recorded but is not a criterion.** An unexpected answer there is a finding to investigate, not a
failing row.

## 5. The write, and the reload

| Step | What was done | Value | Pass |
|---|---|---|---|
| pre-write copy (field 8) | `cp -a` to `/root/gate2-backup/Caddyfile.pre-records.⌷`, `cmp -s`, SHA-256 recorded and equal to `e36983eb…` | ⌷ | ⌷ |
| staged | `/etc/caddy/.Caddyfile.⌷`, `root:root 0644`, owner and mode echoed | ⌷ | ⌷ |
| staged hash | must equal `eb4f4448…` **before** the rename | ⌷ | ⌷ |
| validate from disk | `caddy validate rc=0` | ⌷ | ⌷ |
| rename | `mv -f` naming **both** operands | ⌷ | ⌷ |
| live hash after rename | must equal `eb4f4448…`, asserted **before** any reload | ⌷ | ⌷ |
| reload | exactly one `systemctl reload caddy`; `MainPID` and `NRestarts` after it | ⌷ | ⌷ |

## 6. The adapted configuration — `R13` and `R14`

Static, not harness rows.

| Assertion | Expected | Read |
|---|---|---|
| diff of the installed file against the pre-image | `+22/−0`, one hunk | ⌷ |
| `git diff --no-index --numstat` | `22  0` | ⌷ |
| line count | `185` | ⌷ |
| `@records` tokens | `2` | ⌷ |
| `8096` tokens | `1` | ⌷ |
| Design A's `55` lines | byte-identical | ⌷ |
| handler order from `adapt` | `@records` → verifier → `@games_routes` **with its three-path negation** → `/internal/*` → catch-all last | ⌷ |
| any path claimed by two handlers | none | ⌷ |
| catch-all | byte-identical to the pre-image's | ⌷ |

**`caddy fmt` reports the pre-image too.** The space-indentation complaint predates this change and is not evidence against it;
`R13` is about the diff.

## 7. Verdict

| Item | Value |
|---|---|
| Verdict | ⌷ — exactly one of `PASS`, `INCOMPLETE`, `ROLLED BACK — NOT PASS` |
| Rows passed / failed / incomplete | ⌷ / ⌷ / ⌷ |
| Which row failed, and what it showed | ⌷ |
| Was any expectation changed after the run | ⌷ — the answer is `no` |

**`PASS`** requires every row to have passed and `R12` to be `PASS` — V3's conditions, and no others. A run containing an
`UNAVAILABLE` observation **cannot end in `PASS`**, and an `INCOMPLETE` `R12` makes the whole run `INCOMPLETE`.

**`INCOMPLETE`** is the verdict when the change was applied and the matrix could not prove a criterion — typically `R12`
`INCOMPLETE`, or an `UNAVAILABLE` observation. It is **not** a pass and **not** a failure of the change: it means the evidence
does not close. **`R12` `INCOMPLETE` therefore makes the whole run `INCOMPLETE`, never `PASS`** — the cap was not shown to
refuse above the limit, so the criterion it carries is unproven, however well the other rows behaved.

**`INCOMPLETE` is not, by itself, a rollback trigger.** Rollback is pre-authorised by V3 field 9 for the triggers enumerated
there and for nothing else; where an `INCOMPLETE` arose from an `UNAVAILABLE` observation, that trigger is met. This form adds
no other ground for rollback and no discretion over one.

**`ROLLED BACK — NOT PASS`** is the verdict when a rollback ran, with the trigger named.

## 8. Rollback record

**Rollback is pre-authorised by V3 field 9, for these triggers and no others:** `caddy validate` returning non-zero; the
installed file hashing to anything other than `eb4f4448…c725b6`; `MainPID` changing; `NRestarts` rising above `0`; any matrix
row failing, including a `MOVED` `R10` row, an `UNAVAILABLE` observation or an ambiguous nonce correlation; the window expiring
before the run completes; or a step requiring a command outside V3 §2.

**The target is the live file at the time of writing, and nothing else:**

| | |
|---|---|
| Restored to | **`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`** |
| **Not** the target | **`52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`** — expressly excluded, because restoring it would silently remove the live Games routing, which is a different change and is not authorised here |

| Step, in order | Value | Pass |
|---|---|---|
| trigger that fired, from the list above | ⌷ | — |
| staged rollback file `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>` | ⌷ | ⌷ |
| owner and mode `root:root 0644` echoed | ⌷ | ⌷ |
| hash echoed and verified **before** the replacement | ⌷ | ⌷ |
| `mv -f` naming **both** operands | ⌷ | ⌷ |
| hash asserted **after** the rename and **before** any reload | ⌷ | ⌷ |
| `caddy validate` | ⌷ | ⌷ |
| reload — exactly one | ⌷ | ⌷ |
| reloads issued in the window, of `2` total | ⌷ of `2` | ⌷ |
| `MainPID` and `NRestarts` after | ⌷ | ⌷ |
| state of the edge after restore | ⌷ | ⌷ |

**The window's reload budget is two in total** — one for the write, one for the rollback — and **neither is a restart**.

A rollback that was not needed is recorded as `not required, not run`, **never left blank**.

## 9. Deviations, and what each state means

**Five states, never merged into one another.** Recording one as another is itself a deviation.

The right-hand column is a **convention of this form** for writing the verdict down; it is **not an additional requirement and
not a grant** from V3. V3's own conditions are the ones §7 states.

| State | What it asserts | Consequence for the verdict (form convention) |
|---|---|---|
| **`PASS`** | the row was executed and met its criterion | contributes to `PASS`; none on its own |
| **`FAIL`** | the row was executed and did not meet its criterion | **`FAIL`** as a row. Whether the run rolls back depends on field 9's triggers |
| **`INCOMPLETE`** | the row was executed but could not prove its criterion — e.g. `R12` without a readable journal | **the run cannot be `PASS`**; verdict at best `INCOMPLETE` |
| **`UNAVAILABLE`** | the row was **not executed** — timeout, closed port, broken tunnel | **not a result of any kind**; the run cannot be `PASS`. This is also a rollback trigger under field 9 |
| **deviation** | something differed from what V3 describes: an extra reload, a late reference, an expectation restated | must be entered below **with its consequence on the verdict** — none, `INCOMPLETE`, or `FAIL` |

**No row may be re-judged after the run.** A row that could not be executed is `UNAVAILABLE`, never `PASS`; a row that was
executed but proved nothing is `INCOMPLETE`, never `PASS`.

| # | Deviation | Expected | Observed | Consequence for the verdict |
|---|---|---|---|---|
| ⌷ | ⌷ | ⌷ | ⌷ | ⌷ — one of `none`, `INCOMPLETE`, `FAIL` |

## 10. What this form does not establish

* that Records is correct — only that the edge sends its paths to `8096` and not to the node;
* that a `32 769`-byte body never reached the service — unprovable without an access log, and not claimed;
* that the `502`/`413` split in an edge refusal is explained — it is characterised, not explained;
* that the window will be used — the grants authorise one run and schedule nothing;
* that Gate 2 completes — this change routes Records; it does not audit what Records returns.
