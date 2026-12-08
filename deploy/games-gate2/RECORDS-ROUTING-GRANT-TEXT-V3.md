# Grant text for fields 6–9 — proposal for review

> ## `PROPOSAL FOR REVIEW — NOT A GRANT. NOTHING HERE IS APPROVED.`
>
> This document holds **proposed wording** for fields 6, 7, 8 and 9 of
> `RECORDS-ROUTING-APPROVAL-REQUEST-V3.md`. It gives no grant, names no date, and sets no window. Fields 4–5 are deliberately
> empty and field 10 is deliberately absent — both are decisions for the owner, made separately and after this text is reviewed.
> **A field becomes `GRANTED` only when the owner writes that word into V3 §9; nothing in this file makes it so.**

## 1. What this text would bind to

| Anchor | Value |
|---|---|
| Request this text serves | `RECORDS-ROUTING-APPROVAL-REQUEST-V3.md` — **`PROPOSED — NOT APPROVED`**, fields 1–10 unfilled |
| V3 blob / sha256 / lines | ⌷ — **captured after the V3 edits are committed**; a grant must not cite an uncommitted document |
| Post-image artefact | `artefacts/Caddyfile.records.eb4f4448` — **`eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`**, `5 698` B, `185` lines |
| Pre-image | `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` — `163` lines, `4 888` B |
| Block | `96f4eb312a0c01027f723a36089ebf3d826861620bb75b3702f2b8b36d2c1b53` — `22` lines, `657` B |
| R10 frozen reading | `artefacts/r10-baseline.json`, captured `2026-12-04T12:11:31Z` in the pre-state |
| `P9` today | **holds** — artefact on disk, `artefact.json` and V3 §2 all name the same hash; no re-anchor is needed |

## 2. Field 6 — approval of the exact scope of §2, including the artefact

> **`GRANTED`** ⌷(date) — the exact scope of V3 §2 and nothing else: the artefact
> `eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6` — `5 698` B, `185` lines, `+22/−0` in **one** hunk at the
> anchor on line 9 — applied to `/etc/caddy/Caddyfile` inside the `api.ultranetwork.cc` block, whose pre-image is
> `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` (`163` lines, `4 888` B), built from the block
> `96f4eb312a0c01027f723a36089ebf3d826861620bb75b3702f2b8b36d2c1b53` (`22` lines). **No other byte changes:** no Games route,
> matcher, cap or upstream; no Cloudflare; no unit, `games.env`, credential, binary or database; no application code.
> Method: pre-write copy, stage in `/etc/caddy`, `root:root 0644`, hash and mode echoed before the atomic `mv -f`, validated from
> disk, and committed with **exactly one** `systemctl reload caddy`. The rollback target for this change is `e36983eb…3fb937`,
> **never** `52111a8c…7578bf`.

## 3. Field 7 — acceptance of the matrix of §4 and the exclusions of §7

> **`GRANTED`** ⌷(date) — the matrix of V3 §4 **exactly as worded there**, namely:
>
> **`R1`–`R8`, `R11`** — unchanged from V2: the Records paths answer from `127.0.0.1:8096` at the edge and on loopback with the
> same status, and `/internal/v1/anchor` answers `404` at the edge from the untouched Design A handler.
>
> **`R9`** — the **two** near misses `/api/recordsXYZ` and `/api/appsXYZ` must still be answered by the **node**, identified by
> its `access-control-allow-credentials` header on a `404`. Being answered by Records is a defect.
>
> **`R10`** — the **four** paths that must not move — `/api/games/status`, `/api/games/explore`, `/api/games/grid/day` and
> `/api/games/registryXYZ` — are compared against the frozen reading in `artefacts/r10-baseline.json` and must be unchanged in
> status, origin and content type. **That `registryXYZ` is answered by Games is the expected behaviour before and after this
> change**: it matches `/api/games/*` because `@games_routes` negates `/api/games/registry/*`, which that path does not match.
> The row therefore fails on a **move**, not on the origin it already has.
>
> **`R12`** — run as `runR12()`, which posts a body of exactly `32 768` B and then exactly `32 769` B. At the cap the answer must
> be **service-authored** — non-empty JSON carrying the service's own `code`; an empty edge refusal at exactly the cap fails,
> because it would mean the edge refused one byte early. Above the cap the answer must be a **refusal** — `413` or `502`, either
> shape, both being observed on this build — with an **empty** body, and `journalctl -u ultranet-records` must show no line in
> which that over-cap body was parsed or answered at the application level. `R12` returns `PASS`, `FAIL` or `INCOMPLETE`, and
> **an `INCOMPLETE` `R12` leaves the whole run `INCOMPLETE`, never `PASS`**.
>
> **`R13`/`R14`** — static, not harness rows: `+22/−0`, `185` lines, `@records` `2`, `8096` `1`, Design A's `55` lines
> byte-identical; and from `caddy adapt` of the installed file: `@records` first, the verifier handler, `@games_routes` **with
> its three-path negation intact**, `/internal/*`, catch-all last, and **no path claimed by two handlers**.
>
> **Exclusions of §7** — accepted as written, including no `systemctl enable`, `disable`, `start`, `stop`, `restart` or
> `daemon-reload`; no second insertion attempt in the same window; no `git push` or merge.
>
> **Also accepted:** an observation that does not reach a process — a timeout, a closed port, a broken tunnel — is recorded as
> **`UNAVAILABLE`** and is not a pass; a run containing one cannot end in `PASS`. **No result is re-judged after the run**, and
> the `R9` wording defect of V2 is settled by this matrix, not reopened by it.

## 4. Field 8 — pre-write copy of §6

> **`GRANTED`** ⌷(date) — the pre-write copy `/root/gate2-backup/Caddyfile.pre-records.<STAMP>`, taken **inside** the window and
> **before** anything is written: `cp -a /etc/caddy/Caddyfile`, verified with `cmp -s` against the source, with the pre-image
> SHA-256 recorded in the evidence form and asserted to equal `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`.
> It is a **second** rollback source: it never replaces the canonical `/root/gate2-backup/Caddyfile.20261203T110339Z`, is never
> promoted to canon, and is preserved after the run. A `cmp` mismatch or a different pre-image hash is a **STOP** before any
> write.

## 5. Field 9 — rollback pre-authorisation

> **`GRANTED`** ⌷(date) — rollback to **`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`**, the live file at the
> time of writing, so that a rollback preserves the live Games routing. **The baseline `52111a8c…7578bf` is expressly not this
> change's rollback target**: restoring it would silently revert the Games route, which is a different change and is not
> authorised here.
>
> Triggered by **any** of: `caddy validate` returning non-zero; the installed file hashing to anything other than `eb4f4448…`;
> `MainPID` changing; `NRestarts` rising above `0`; any matrix row failing, including a `MOVED` `R10` row, an `UNAVAILABLE`
> observation or an ambiguous nonce correlation; the window expiring before the run completes; or a step requiring a command
> outside V3 §2.
>
> Procedure: stage to `/etc/caddy/.Caddyfile.rollback.<STAMP>.<PID>`, `root:root 0644`, hash echoed and verified **before** the
> replacement, `mv -f` naming **both** operands, post-rename hash assertion **before** any reload, `caddy validate`, and
> **exactly one** reload. The window's reload budget is **two** in total — one for the write, one for the rollback — and neither
> is a restart.

## 6. What this proposal deliberately leaves open

| | |
|---|---|
| Field 1 — change reference | ⌷ — not named here; naming is administrative and belongs to the grant |
| Fields 2–3 — approver / operator | ⌷ — not named here; **naming grants nothing** |
| Fields 4–5 — date and window | **empty by design.** No date, no interval, no timezone pair. The window is chosen after this text is reviewed, and a grant must not be written against a window that does not exist |
| Field 10 — execution authorisation | **absent from this document.** It is a separate, single, one-run grant for that exact interval, made after fields 4–5 exist. A grant of 6–9 schedules nothing and authorises nothing to run |

## 7. What this document does not do

* it does not make V3 approved, and does not change V3's state from `PROPOSED — NOT APPROVED`;
* it does not grant field 6, 7, 8 or 9 — it proposes the words the owner would grant, and stops there;
* it does not choose a window, a date, or a Europe/Belgrade pair;
* it does not prepare field 10, which remains a separate decision;
* it does not touch `/etc/caddy/Caddyfile`, run a reload, or reach the production host beyond the read-only probes already
  recorded in `RECORDS-ROUTING-PREP-REPORT.md`.

**The next act belongs to the owner:** review these four paragraphs, then either grant them into V3 §9 with a date, or send them
back changed.
