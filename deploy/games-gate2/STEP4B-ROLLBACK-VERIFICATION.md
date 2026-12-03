# Verification of the Step 4B Stage 3–6 rollback against §7

**Scope: audit only. No host command was run to produce this document, nothing was changed, and no historical result
was rewritten.** Every row is judged against evidence that was captured while the rollback ran, or measured
immediately afterwards. Where a value was never written down, the row says so instead of being called verified.

Sources:

| ID | Source |
|---|---|
| **S1** | `/tmp/stage3/rollback.20261203T124825Z.log` — the rollback run's own output |
| **S2** | `/tmp/stage3/change.20261203T124507Z.log` — the Stage 3–6 run's own output, for the pre-rollback state |
| **S3** | Host reads taken immediately after the rollback: `sha256sum`, `stat`, `systemctl`, admin API, `ls` |
| **S4** | Public-edge measurements taken immediately after the rollback (ten paths) |
| **S5** | `STEP4B-EVIDENCE.md` §C.5 and §C.6 — what the record claims |
| **S6** | `STEP4B-STAGE3-APPROVAL-REQUEST.md` §7 — what was required |
| **S7** | `/tmp/stage3/rollback.sh` — the script that ran |

## 1. Requirement-by-requirement

| # | Requirement (§7 or the audit list) | Recorded value | Evidence | Status |
|---|---|---|---|---|
| 1 | The **canonical copy** was the restore source (§7.1) | `rollback_hash=52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | S7 `cp -a "$CANON" "$T"` with `CANON=/root/gate2-backup/Caddyfile.20261203T110339Z`; S1 | **VERIFIED** |
| 2 | The staged file's own **hash and mode** were established before it was used | asserted by the script (`ROLLBACK STAGED HASH IS NOT THE BASELINE`, `… MODE IS NOT root:root 644`) but **no value was echoed** — only absence of the failure line is recorded | S7, S1 | **MISSING** — the checks ran, their values were never written down |
| 3 | **Atomic replacement** of the live path | script stages then `mv -f "$T" "$LIVE"` | S7, S1 | **VERIFIED** |
| 4 | The mechanism **matches §7 step 1 literally** | §7.1 prescribes `cp -a /root/gate2-backup/… /etc/caddy/Caddyfile` — a copy **onto the live path**; the run staged to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>` and renamed | S6 §7.1 vs S7 | **INCONSISTENT** — stricter and safer, but not what the approved text says; corrected in §2 below |
| 5 | **Inode changed** | `live_inode_before=1446105` → `live_inode_after=1422108` | S1; S3 | **VERIFIED** |
| 6 | **SHA-256 restored to `52111a8c…7578bf`** | `rollback_hash=` and `live_sha_final=` both baseline; independent re-read afterwards | S1, S3 | **VERIFIED** |
| 7 | **Ownership and permissions** | `root:root 644 3214` after the rollback | S3 `stat -c '%U:%G %a %s'` — taken **after** the run, not echoed by it | **VERIFIED** (by post-check, not by the run's own output) |
| 8 | `caddy validate` on the restored file → `rc=0` | `rollback_validate_rc=0`, `Valid configuration` | S1 | **VERIFIED** |
| 9 | **Exactly one rollback reload** | `rollback_reload_rc=0`; journal contains exactly one `Reloading caddy.service` / `Reloaded caddy.service` pair in the rollback window | S1 | **VERIFIED** |
| 10 | The record states the **total reload count** for the window | §C.5 says "one" for Stage 5, §C.6 says "one" for the rollback; the **total of two** is derivable but never stated | S5 | **MISSING** — supplied in §3 below; the record is not amended |
| 11 | **Journal cursor** captured before the reload | `--- journal since 2026-12-03 12:48:02 ---` | S1 | **VERIFIED** |
| 12 | **Journal entries** for the reload | `Reloading caddy.service` → `admin.api … "/load"` with `Content-Length 3823` → `load complete` → `Reloaded caddy.service`; no error line | S1 | **VERIFIED** — the `3823` is the baseline configuration, so the journal itself corroborates the restore |
| 13 | **`MainPID` unchanged, `NRestarts` 0** | `mainpid=117984`, `nrestarts=0` immediately after; identical on re-read | S1, S3 | **VERIFIED** |
| 14 | **Baseline routes and their HTTP results** | `/api/games/status` `404`, `/explore` `404`, `/grid/day` `404`, `/g` `404`, `/registry/x` `404`, `/internal/secret` `404`, `/api/records` `404`, `/api/apps` `404`, `/api/validate` `200`, `/` `200`; `/api/games/g` still carries the node's `allow-credentials` header | S4 | **VERIFIED** |
| 15 | **State before and after** | before: `e36983eb…3fb937`, inode `1446105`, 4 888 B, in-force config `5 815` B `a6e96315…`; after: `52111a8c…7578bf`, inode `1422108`, 3 214 B, in-force config `3 823` B `86e0a26d…` | S2, S1, S3 | **VERIFIED** |
| 16 | **Executed inside the approved window** | host journal timestamps `12:48:02`; window `[2026-12-03T12:40:00Z, 2026-12-03T13:10:00Z)` closes 22 minutes later | S1, S6 | **VERIFIED** — with the caveat in §4 |
| 17 | **No `stage3` or `rollback` temporary file left** | count `0` for `.Caddyfile.stage3*` and `.Caddyfile.rollback*` under `/etc/caddy` | S3 | **VERIFIED** |
| 18 | The Stage 7 record contains **observed results, not conclusions drawn without evidence** | §C.6 states one interpretation explicitly as an interpretation (the inode number being reused) and does not present it as a measurement | S5 §C.6 | **VERIFIED** |

**Totals: 15 `VERIFIED`, 2 `MISSING`, 1 `INCONSISTENT`.**

## 2. The one inconsistency, stated plainly

§7 step 1 authorises a copy **onto the live path**. The run instead staged the canonical bytes to a temporary file in
the same directory, set `root:root 0644`, checked the hash, and renamed it over `/etc/caddy/Caddyfile`. The outcome is
byte-identical to what §7 intended and the replacement is atomic, which is why it was done — but **the approved text
was not what executed**, and that is recorded here rather than smoothed over.

The correction is to the procedure, not to the history: a future rollback must either be written as stage-and-rename,
or execute `cp -a` as §7 says. §7 itself is unchanged in this audit; the discrepancy is the owner's to resolve.

**Disposition — recorded 2026-12-03, after this audit was written.** The owner resolved it in favour of the procedure:
§7.1 of `STEP4B-STAGE3-APPROVAL-REQUEST.md` now prescribes stage-and-rename, which is the mechanism the run used. Row 4
stays `INCONSISTENT`, because it judges the text that was in force at `12:48:02Z`, and a later alignment does not make
the earlier execution match the earlier text. The amendment also closes the two gaps for any future rollback — step 3
requires the staged file's hash and mode to be echoed (row 2) and step 7 requires the window's reload total to be stated
(row 10) — and adds a window gate the run did not have (§4 above). No value in this table was changed.

## 3. The two gaps, and what would close them

* **Row 10 — the reload total.** The window saw **two** reloads: one in Stage 5 (`12:44:44`) and one in the rollback
  (`12:48:02`), which §7 step 3 explicitly permits ("the second and last reload permitted in the window"). Neither
  was a restart: `MainPID` stayed `117984` and `NRestarts` stayed `0` across both. The record states each reload
  separately but never the total.
* **Row 2 — the staged file's hash and mode.** The script compared them and would have printed a warning had they been
  wrong; no warning appears in S1, so both matched. That is an **inference from the absence of a warning**, not a
  recorded value. A future rollback should echo `sha256sum` and `stat` of the staged file before the rename, so the
  row reads a number instead of a silence.

## 4. The one caveat on the window

The rollback script has **no window gate of its own**; it does not compute the remaining time or refuse to run outside
the window. The bound was enforced by the operator deciding to run it while the window was open, and the host's own
journal timestamps (`12:48:02`) place it inside. That is sufficient evidence that it *did* run inside, but it is not
the self-enforcing gate that §4 asks of the forward change, and a future rollback procedure should carry the same gate
the write does.

**Nothing in this audit was repaired, re-run, or re-measured on the host.**
