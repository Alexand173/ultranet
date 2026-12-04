# Evidence form — public routing for the Records Service

**UNFILLED TEMPLATE.** Nothing below carries a result or a verdict. It is completed by writing a value into every `⌷` slot
while the window is open, and never afterwards. A form that carries a result before the run is not a form.

This is the form for the change described in `RECORDS-ROUTING-APPROVAL-REQUEST-V2.md`; it mirrors
`STEP4B-STAGE3-RETRY4-EVIDENCE.md` section by section.

## 1. Identity

| Item | Value |
|---|---|
| Change reference | ⌷ |
| Approval request | `RECORDS-ROUTING-APPROVAL-REQUEST-V2.md` — sha256 ⌷, `⌷` lines |
| Proposal bound to the request | ⏹ none — V2 carries no proposal anchor ⌷ |
| Post-image artefact applied | `artefacts/Caddyfile.records.⌷`, sha256 ⌷ |
| Pre-image in the live path at the window | sha256 ⌷ |
| Operator | ⌷ |

## 2. The window

| Item | Value |
|---|---|
| UTC interval, as granted | ⌷ |
| Europe/Belgrade interval | ⌷ |
| Host clock at open / close | ⌷ / ⌷ |
| Applied at | ⌷ |
| Restored or left live at | ⌷ |
| Reload budget used | ⌷ of ⌷ |

## 3. Preconditions `P0`–`P11` — re-read in-window, by the host's clock

| Gate | What it asserts | Value read | Time | Pass |
|---|---|---|---|---|
| `P0` | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` records `PASS`; `/api/games/status` answers `200` at the edge | ⌷ | ⌷ | ⌷ |
| `P1` | live file `e36983eb…3fb937`, `163` lines, `4 888` B, `root:root 644`, `@records=0`, `8096=0` | ⌷ | ⌷ | ⌷ |
| `P2` | `/root/gate2-backup/Caddyfile.20261203T110339Z` present, hashes `52111a8c…7578bf` | ⌷ | ⌷ | ⌷ |
| `P3` | Caddy `active`, `MainPID 117984`, `NRestarts 0` | ⌷ | ⌷ | ⌷ |
| `P4` | configuration in force `a6e96315…0541`, `5 815` B normalised, admin API `200` | ⌷ | ⌷ | ⌷ |
| `P5` | `ultranet-records` `active`, `MainPID` recorded in-window, `:8096` owned by that PID | ⌷ | ⌷ | ⌷ |
| `P6` | the §5.1 probe agrees with the `10:21:14Z` recording | ⌷ | ⌷ | ⌷ |
| `P7` | frozen pre-window readings for `R9`, `R10`, `R11` captured | ⌷ | ⌷ | ⌷ |
| `P8` | node-header discriminator confirmed on `/api/validate` | ⌷ | ⌷ | ⌷ |
| `P9` | artefact hashes `eb4f4448…`, `+22/−0`, `185` lines, `caddy validate` `rc=0` | ⌷ | ⌷ | ⌷ |
| `P10` | ≥ `1 MiB` free; no `.Caddyfile.*` left by an earlier run; no `Caddyfile.pre-records.*` present | ⌷ | ⌷ | ⌷ |
| `P11` | window open by the host's clock with ≥ `900` s remaining | ⌷ | ⌷ | ⌷ |

**STOP** is the outcome if any value in the last column is not `pass`. A STOP is recorded here, with the gate that stopped it,
and no write follows.

## 4. The write, and the reload

| Step | What was done | Value | Pass |
|---|---|---|---|
| pre-write copy | `cp -a` to `/root/gate2-backup/Caddyfile.pre-records.⌷`, `cmp -s` against the source | ⌷ | ⌷ |
| staged | `/etc/caddy/.Caddyfile.⌷`, owner and mode echoed | ⌷ | ⌷ |
| staged hash | must equal `eb4f4448…` **before** the rename | ⌷ | ⌷ |
| validate from disk | `caddy validate` on the staged file | ⌷ | ⌷ |
| rename | `mv -f` naming **both** operands | ⌷ | ⌷ |
| live hash after rename | must equal `eb4f4448…`, asserted **before** any reload | ⌷ | ⌷ |
| reload | exactly one `systemctl reload caddy`; `MainPID` and `NRestarts` after it | ⌷ | ⌷ |

## 5. The matrix `R1`–`R14`

Every request carries a fresh `?probe=<16 hex>`; requests are serial. The records of this table are
`records-gate.mjs --state post`, run on the host, with its `run.json` and `run.tsv` attached to this form.

| Row | Request | Nonce | Edge | Loopback | Body | Journal lines | Class | Result |
|---|---|---|---|---|---|---|---|---|
| `R1` | `GET /api/records/status` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R2` | `GET /api/games/g` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R3` | `GET /api/games/g/{id}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R4` | `POST /api/games/g`, `{}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R5` | `POST /api/records`, `{}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R6` | `POST /api/apps`, `{}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R7` | `GET /api/games/registry/days/{date}` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R8` | `GET /api/records/v1/status` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R9` | `/api/recordsXYZ`, `/api/appsXYZ`, `/api/games/registryXYZ` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R10` | `/api/games/status`, `/api/games/explore`, `/api/games/grid/day` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R11` | `/internal/v1/anchor`, `GET` and `POST` | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | — | ⌷ |
| `R12` | `POST /api/records` at `32 768` B, then `32 769` B | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |
| `R13` | design integrity | — | — | — | — | — | — | ⌷ |
| `R14` | `caddy adapt` of the installed file | — | — | — | — | — | — | ⌷ |

**`R9` carries a known defect of wording.** V2 §4 asks for all three near misses to be "still the **node**, with its header".
`/api/games/registryXYZ` is not, and was not before the change either: it matches `@games_routes`' `/api/games/*` because the
three-path negation names `/api/games/registry/*`, which that path does not match. Measured, not assumed —
`artefacts/route-map.txt` and the `--state pre` run both put it on Games, edge `404` **without** the node header. Until V2 is
corrected, this row is filled against **the measured behaviour**, and the deviation is recorded in §9, not silently re-judged.

**`R12` is a refusal row**, and the status is not stable on 2.6.2: `413` or `502`, either shape, with
`journalctl -u ultranet-records` showing no complete over-cap body. A `2xx`, or a service entry reading a `32 769`-byte body in
full, fails it.

## 6. The adapted configuration — `R13` and `R14`

| Assertion | Expected | Read |
|---|---|---|
| diff arithmetic of the installed file against the pre-image | `+22/−0` | ⌷ |
| `git diff --no-index --numstat` | `22  0` | ⌷ |
| line count | `185` | ⌷ |
| `@records` tokens | `2` | ⌷ |
| `8096` tokens | `1` | ⌷ |
| Design A's `55` lines, byte-identical | yes | ⌷ |
| handler order from `adapt` | `@records` → verifier → `@games_routes` **with its three-path negation** → `/internal/*` → catch-all last | ⌷ |
| any path claimed by two handlers | none | ⌷ |
| catch-all byte-identical to the pre-image's | yes | ⌷ |

**`caddy fmt` reports the pre-image too.** The complaint about space indentation is present before the change; it is not
introduced by the block and is not evidence against it. `R13` is about the diff, not about `fmt`'s opinion of the file's style.

## 7. Verdict

| Item | Value |
|---|---|
| Verdict | ⌷ — one of `PASS`, `ROLLED BACK — NOT PASS` |
| Rows passed / failed | ⌷ / ⌷ |
| Which row failed, and what it showed | ⌷ |
| Was any expectation edited after the run | ⌷ — the answer is `no`; `R9`'s wording defect is recorded in §9, not edited away |

## 8. Rollback record

| Item | Value |
|---|---|
| Was rollback needed | ⌷ |
| Trigger | ⌷ |
| Source restored from | ⌷ |
| Hash after restore | ⌷ |
| Reloads issued | ⌷ |
| `MainPID` and `NRestarts` after | ⌷ |
| State of the edge after restore | ⌷ |

Filled only if a rollback ran. A rollback that was not needed is recorded as `not required, not run`, never left blank.

## 9. Deviations

**Present whether or not it has content.** One entry per deviation, each with what was expected, what happened, and why the
run was not stopped.

| # | Deviation | Expected | Observed | Why the run continued |
|---|---|---|---|---|
| ⌷ | ⌷ | ⌷ | ⌷ | ⌷ |

## 10. What this form does not establish

* that Records is correct — only that the edge sends its paths to `8096` and not to the node;
* that the `32 769`-byte body never reached the service — unprovable without an access log, and not claimed;
* that the `502`/`413` split in an edge refusal is explained — it is characterised, not explained;
* that Gate 2 completes — this change routes Records; it does not audit what Records returns.
