# Step 4 — evidence form

**Status: APPROVED — NOT EXECUTED. This is the blank evidence form for the approved window; every row below is
`NOT RUN` until it is filled from what the host answers.** Approval is `STEP4-APPROVAL-REQUEST.md` §8.1; the
procedure is `plan-step4-games-route-20261203_092700.md`.

## A. Approval and execution identity

| Field | Value |
|---|---|
| Change reference | `ULTRANET-GAMES-GATE2-STEP4-2026-12-03` |
| Platform Owner / Approver | Vladan Jotov |
| Production Operator | Vladan Jotov |
| Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`** — local 11:15–12:15 Europe/Belgrade (CET) |
| Approval recorded (UTC) | `2026-12-03T09:50:51Z` — `STEP4-APPROVAL-REQUEST.md` §8.1 |
| Target host | `ubuntu-4gb-nbg1-2` |
| Execution status | `NOT EXECUTED` |

## B. Pre-change baseline

| Fact | Expected value | Source |
|---|---|---|
| `/etc/caddy/Caddyfile` sha256 | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | Phase A, 2026-12-01 |
| Size / lines | 3 214 B, 108 lines, no includes | Phase A |
| Caddy | version 2.6.2, unit `caddy.service` | Phase A |
| `ultranet-games` | `active`, `UnitFileState=disabled`, `MainPID=1066538` | `STEP3-EVIDENCE.md` (commit `5a38d30`) |
| `/api/games/*` at the public edge | `404` — **last read-only measurement 2026-12-01; not re-measured before this change by decision** | Phase A |

## C. Stage 0 — preconditions

Stage 0 ran read-only at host `2026-12-03T10:15:09Z`, inside the approved window.

| Check | Host value | Timestamp (UTC) | Result |
|---|---|---|---|
| `sha256sum /etc/caddy/Caddyfile` | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | 10:15:09Z | **PASS** — equals the §B baseline |
| `stat` owner/group/mode/size | `root:root mode=644 size=3214 mtime=2026-10-31 13:38:53Z` | 10:15:09Z | **PASS** — 3 214 B, as §B |
| line count | `108` | 10:15:09Z | **PASS** |
| `caddy version` | `2.6.2` | 10:15:09Z | **PASS** |
| `systemctl is-active caddy` | `active` / `running`, `MainPID=117984` | 10:15:09Z | **PASS** |
| `systemctl is-active ultranet-games` | `active` / `running`, `MainPID=1066538`, `UnitFileState=disabled`, `NRestarts=0` | 10:15:09Z | **PASS** — matches `STEP3-EVIDENCE.md` |
| `curl http://127.0.0.1:8095/api/games/status` HTTP code | `200` | 10:15:09Z | **PASS** |
| `GAMES_CORS_ORIGINS` read back from `games.env` | exactly one line: `GAMES_CORS_ORIGINS=https://dashboard.ultranetwork.cc` | 10:15:09Z | **PASS** — the approved origin, no substitution needed |

The public edge was **not** re-measured, by decision. Every Stage 0 row passed against §B.

### C.1 STOP — the installed site block is not the block the approved plan describes

Stage 0 passed, but reading the block to prepare Stage 3 found a material mismatch between the installed
`api.ultranetwork.cc` block and the premise the approved plan fixes. **Nothing was written; the window stopped here.**

The installed block, verbatim — 12 lines, one handler:

```
 9  api.ultranetwork.cc {
10      reverse_proxy 127.0.0.1:8081 {
11          import cloudflare-trusted-proxy
12          # Caddy rebuilds X-Forwarded-For from trusted proxy metadata.
13          # Direct-origin requests cannot choose the client identity.
14          header_up -CF-Connecting-IP
15          header_up -Forwarded
16          header_up -X-Forwarded-For
17          header_up -X-Forwarded-Host
18          header_up -X-Forwarded-Proto
19          header_up -X-Real-IP
20      }
21  }
```

| The plan fixes | Installed | Consequence |
|---|---|---|
| handler 1 `@records` → `127.0.0.1:8096`, `max_size 32768` | **absent** — no `@records`, no 8096 upstream, no `encode` | there is no "position 2–4" to insert at; the third-party-relevant ordering the plan calls *the* security property does not exist on the host |
| handler 5 catch-all `handle { reverse_proxy 8081 }` | a bare `reverse_proxy 127.0.0.1:8081` (implicit catch-all) | `handle /api/games/*` inserted before it would move `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*` off the node, which §4.5 check 8 expects to stay on Records |

The Records Service **is** deployed and listening: `127.0.0.1:8096`, `users:(("ultranet-record",pid=641137))`,
alongside `8081` (UltraNet node), `8090` (ultranet-faucet) and `8095` (ultranet-games). It is referenced by
`deploy/caddy/api.ultranetwork.cc.games.example` and by the plan, but **not by the installed Caddyfile** — so those
paths are proxied to the node today and answer `404`:

| Path | `127.0.0.1:8081` (node) | `127.0.0.1:8095` (games) |
|---|---|---|
| `/api/records` | `404` | — |
| `/api/apps` | `404` | — |
| `/api/games/g` | `404` | `404` |
| `/api/games/registry/x` | `404` | `404` |

So the example file is a **target** configuration, not a description of production, and the approved insertion
cannot be applied as written: doing so would require inventing the `@records` handler and routing to `8096`, which
the plan lists as fixed and not to be redesigned.

**Verdict: STOP at Stage 0. No backup taken, no rehearsal, no insertion, no reload, no host modification.**

## D. Stage 1 — backup

| Field | Value |
|---|---|
| `STAMP` | `NOT RUN` |
| Canonical path `/root/gate2-backup/Caddyfile.$STAMP` | `NOT RUN` |
| Secondary path `/etc/caddy/Caddyfile.pre-$STAMP` | `NOT RUN` |
| `sha256sum` of both copies | `NOT RUN` |
| `cmp` results | `NOT RUN` |
| `stat` comparison | `NOT RUN` |
| `caddy validate --config "$CANONICAL" --adapter caddyfile` | `NOT RUN` |
| Result | `NOT RUN` |

## E. Stage 2 — rehearsal on a temporary copy

| Field | Value |
|---|---|
| Rehearsal path `/root/gate2-backup/Caddyfile.rehearsal.$STAMP` | `NOT RUN` |
| `caddy validate --config "$REHEARSAL" --adapter caddyfile` | `NOT RUN` |
| `caddy adapt --config "$REHEARSAL" --adapter caddyfile` → `step4-rehearsal-adapt.json` | `NOT RUN` |
| Compiled order read from the JSON | `NOT RUN` |
| `/etc/caddy/Caddyfile` hash after the rehearsal — must still be the baseline | `NOT RUN` |
| Result | `NOT RUN` |

Expected compiled order: records → `/api/games/verifiers` (POST) → `/api/games/*` → `/internal/*` → node catch-all.

## F. Stage 3 — insertion into the live file

| Field | Value |
|---|---|
| Timestamp (host UTC) | `NOT RUN` |
| Handlers inserted, and where | `NOT RUN` |
| `diff -u "$CANONICAL" /etc/caddy/Caddyfile` → `step4-diff.txt` | `NOT RUN` |
| Diff shows additions only? | `NOT RUN` |
| Result | `NOT RUN` |

## G. Stage 4 — validation of the installed file

| Field | Value |
|---|---|
| Timestamp (host UTC) | `NOT RUN` |
| `caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` output | `NOT RUN` |
| `caddy adapt --config /etc/caddy/Caddyfile --adapter caddyfile`, compiled order | `NOT RUN` |
| Result | `NOT RUN` |

## H. Stage 5 — reload

| Field | Value |
|---|---|
| Cursor taken before the reload (`journalctl -n 1 --show-cursor`) — pre-reload read exit status | `NOT RUN` |
| Reload command and timestamp | `NOT RUN` |
| `reload_rc` | `NOT RUN` |
| `systemctl is-active caddy` | `NOT RUN` |
| Journal collection exit status; `captured_lines` | `NOT RUN` |
| Every `error`/`warn` line, classified reload-related or unrelated | `NOT RUN` |
| Result | `NOT RUN` |

`COLLECT_FAILED`, an unreadable file, `reload_rc` non-zero or caddy not `active` is a STOP or a rollback.
`captured_lines=0` is a recorded outcome, not a failure, and proves nothing about the reload on its own.

## I. Stage 6 — verification through the public edge

| # | Check | Host/edge answer | Timestamp (UTC) | Result |
|---|---|---|---|---|
| 1 | `GET /api/games/status` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 2 | `GET /api/games/explore` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 3 | `GET /api/games/explore` body | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 4 | `GET /api/games/explore/<unknown 32-hex>` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 5 | `HEAD /api/games/explore` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 6 | CORS — see §I.1 | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 7 | `/internal/*` `GET` and `POST` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 8 | `/api/games/g/*`, `/api/games/registry/*` still Records | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 9 | `VALIDATE.md` §9 routes unchanged | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| 10 | `ultranet-games` still `active`, still `disabled` | `NOT RUN` | `NOT RUN` | `NOT RUN` |

### I.1 CORS — captured, then asserted

Each row is a `grab … || exit 1` capture followed by an assertion on the saved files. `COLLECT_FAILED` is
inconclusive and is re-run; it is never recorded as `ABSENT`.

| Check | Capture status | Assertion | Result |
|---|---|---|---|
| No `Origin` sent | `NOT RUN` | `ABSENT` expected | `NOT RUN` |
| Approved origin echoed | `NOT RUN` | `access-control-allow-origin: https://dashboard.ultranetwork.cc`, `vary: Origin` | `NOT RUN` |
| No credentials header | `NOT RUN` | count `0` | `NOT RUN` |
| Never a wildcard | `NOT RUN` | count `0` | `NOT RUN` |
| Unapproved origin gets nothing | `NOT RUN` | `200`, then `ABSENT` | `NOT RUN` |
| Preflight, approved | `NOT RUN` | `204`, `GET, OPTIONS`, `Accept`, `max-age: 600` | `NOT RUN` |
| Preflight, unapproved | `NOT RUN` | `403`, `cors_origin_not_allowed` | `NOT RUN` |
| Preflight, non-GET | `NOT RUN` | `403`, `cors_method_not_allowed` | `NOT RUN` |

### I.2 Body caps — oversized requests refused at the edge

| Test | Body size | Expected | Observed | Result |
|---|---|---|---|---|
| Shared-route cap, `/api/games/events` | 65 537 | `413` at the edge | `NOT RUN` | `NOT RUN` |
| Verifier cap, `/api/games/verifiers` | 3 145 729 | `413` at the edge | `NOT RUN` | `NOT RUN` |
| Records cap, `/api/records` | 32 769 | `413` at the edge | `NOT RUN` | `NOT RUN` |

**Large-body acceptance is not measured here.** The `2 162 688`-byte verifier submission is deliberately **not**
sent to the live service. Its acceptance through the production edge is recorded as **unverified in production**,
supported only by the adapted `max_size 3145728` from §G and the harness evidence in `VALIDATION-RESULTS.md`. This
is a limitation, not a pass.

## J. Stage 7 — rollback (only if triggered)

| Field | Value |
|---|---|
| Trigger and stage | `NOT RUN` |
| Canonical path and its hash | `NOT RUN` |
| `cp -a "$CANONICAL" /etc/caddy/Caddyfile` exit | `NOT RUN` |
| `caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` | `NOT RUN` |
| `systemctl reload caddy` exit | `NOT RUN` |
| `/api/games/*` answers `404` again | `NOT RUN` |
| Other routes unchanged | `NOT RUN` |
| `ultranet-games` still `active`, `disabled`, untouched | `NOT RUN` |

Not used unless a Stage 0–6 check fails. An empty section here is not a pass — the verdict is §K.

## K. Final outcome

Mark exactly one:

- [ ] `PASS` — the route answers, all Stage 6 checks passed.
- [ ] `PASS WITH LIMITATION` — the route answers, and the only open item is the large-body acceptance of §I.2.
- [ ] `ROLLED BACK` — a check failed and the configuration was restored; the origin answers `404`.
- [x] `NOT EXECUTED` — the window ran, Stage 0 ran and passed, and the change stopped at §C.1 before any write. No
      insertion was attempted, so there is nothing to roll back. **Closed by decision on 2026-12-03: abort this
      window, re-plan Step 4 against the installed 12-line block, and seek a new approval and a new window.** The
      remaining minutes of `[10:15:00Z, 11:15:00Z)` were deliberately not used.
- [ ] `INCOMPLETE` — the window ran but ended before a verdict; name what is missing.

| Field | Value |
|---|---|
| Final `/etc/caddy/Caddyfile` sha256 | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` — **unchanged**; the file was never written (mtime still `2026-10-31 13:38:53Z`) |
| `caddy` state | `active`/`running`, `MainPID=117984` — never reloaded |
| `/api/games/*` at the public edge | **not measured** — by decision, and unmeasured again here; the window changed nothing at the edge |
| `ultranet-games` state (`is-active`, `UnitFileState`) | `active`/`running`, `disabled`, `MainPID=1066538`, `NRestarts=0` — untouched |
| Backups | none taken — Stage 1 was not reached |
| Unresolved issues | **`api.ultranetwork.cc` has no `@records` handler and never had one in this file**, so `/api/records`, `/api/apps`, `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*` are proxied to the node and answer `404` while the Records Service listens on `8096` unrouted. This is a pre-existing production finding, independent of Games, and it invalidates the approved plan's insertion premise. Needs a re-planned Step 4 and a new approval |

### Sign-off

| Role | Name | Date (UTC) | Signature / reference |
|---|---|---|---|
| Operator | Vladan Jotov | | |
| Approver | Vladan Jotov | | |

Both signature fields are blank: an approval to run is not a signature after the fact.

## L. Scope confirmation

Step 4 did not authorise, and this form must not be used to record: `systemctl enable` or any persistence change;
`daemon-reload`; unit edits; restarting or stopping `ultranet-games`; any Cloudflare change including the
`/api/games/*` rate limits; the apex redirect; `games.env`, credential or binary changes; AppChain registration,
ownership, fees, tokens or anchoring; wallet, payout, reward or transfer activity; `git push` or merge.

**This document is a blank form for an approved window.** No stage has run and nothing here proves the route was
ever changed.
