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

| Check | Host value | Timestamp (UTC) | Result |
|---|---|---|---|
| `sha256sum /etc/caddy/Caddyfile` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| `stat` owner/group/mode/size | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| `caddy version` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| `systemctl is-active caddy` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| `systemctl is-active ultranet-games` | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| `curl http://127.0.0.1:8095/api/games/status` HTTP code | `NOT RUN` | `NOT RUN` | `NOT RUN` |
| `GAMES_CORS_ORIGINS` read back from `games.env` | `NOT RUN` | `NOT RUN` | `NOT RUN` |

Any mismatch against §B is a STOP.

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
- [ ] `NOT EXECUTED` — the window did not run.
- [ ] `INCOMPLETE` — the window ran but ended before a verdict; name what is missing.

| Field | Value |
|---|---|
| Final `/etc/caddy/Caddyfile` sha256 | `NOT RUN` |
| `caddy` state | `NOT RUN` |
| `/api/games/*` at the public edge | `NOT RUN` |
| `ultranet-games` state (`is-active`, `UnitFileState`) | `NOT RUN` |
| Unresolved issues | `NOT RUN` |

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
