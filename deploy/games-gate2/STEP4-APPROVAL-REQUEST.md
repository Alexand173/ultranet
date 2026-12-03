# Approval request — Gate 2, Step 4: the `/api/games/*` route and a Caddy reload

**APPROVED — NOT EXECUTED. Approved 2026-12-03T09:50:51Z under `ULTRANET-GAMES-GATE2-STEP4-2026-12-03` for
`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`, and quoted verbatim in §8.1. Nothing has run: no host was contacted,
no file was edited, and no reload was performed. The window had not opened at the time of this record.**

**What this step is.** Two things and nothing else: **an insertion into `/etc/caddy/Caddyfile`** inside the existing
`api.ultranetwork.cc` site block, and **one `systemctl reload caddy`** so the new configuration takes effect. It is
the step that makes the running `ultranet-games` service reachable at the public origin.

**What it is not:** not a service change (the service keeps running, untouched), not `systemctl enable` (that is
Step 5), not a Cloudflare change (rate limits and edge rules are Step 5 and separately approved), not a CORS
decision (the origin is already fixed in `games.env` by Step 2), and not Gate 2 PASS — the gate row moves only when
the host's answers are recorded against it.

## 1. Identification

| Field | Value |
|---|---|
| Service concerned | `ultranet-games` — already running on `127.0.0.1:8095` since Step 3, unchanged by this step |
| Target host | `ubuntu-4gb-nbg1-2` — and no other host |
| File changed | **`/etc/caddy/Caddyfile`** — one site block, `api.ultranetwork.cc` |
| Change class | **edge routing + reload.** No unit change, no service restart, no Cloudflare change, no code deploy |
| Change / ticket reference (Step 4's own) | **`ULTRANET-GAMES-GATE2-STEP4-2026-12-03`** |
| Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`** — local 11:15–12:15 Europe/Belgrade (CET) |
| Named platform approver | **Vladan Jotov** |
| Named production operator | **Vladan Jotov** |
| Procedure | `INSTALL.md` §6 and §9; validation per `VALIDATE.md` §3.3, §3.4, §6, §8, §9; rollback per `ROLLBACK.md` §2 |
| Authoritative configuration source | `deploy/caddy/api.ultranetwork.cc.games.example` — the whole site in the intended order, with the reasoning in its header. Handlers are copied from it, never retyped |
| Baseline (measured read-only 2026-12-01) | 3 214 bytes, 108 lines, no includes, sha256 `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` |
| Host Caddy | **2.6.2**, unit **`caddy.service`**, configuration `/etc/caddy/Caddyfile` |
| Current public behaviour | `https://api.ultranetwork.cc/api/games/*` answers **`404`** — `/api/*` falls through to the node because no games handler exists |

Step 3's reference (`ULTRANET-GAMES-GATE2-STEP3-2026-12-03`) **does not carry over.** It authorised starting a
process; this authorises changing the file that decides which upstream answers a public path. A reference given for
one step's scope does not extend to the next.

## 2. Exactly what is inserted

Three handlers, copied verbatim from `deploy/caddy/api.ultranetwork.cc.games.example`, placed inside the existing
`api.ultranetwork.cc` block. **Nothing else in the file changes**, and no existing handler is edited or moved.

### 2.1 The `/api/games/*` route — the point of this step

```
	handle /api/games/* {
		request_body {
			max_size 65536
		}
		reverse_proxy 127.0.0.1:8095 {
			import cloudflare-trusted-proxy
			header_up -Authorization
			header_up -Cookie
			header_up -CF-Connecting-IP
			header_up -Forwarded
			header_up -X-Forwarded-Host
			header_up -X-Forwarded-Proto
			header_up -X-Real-IP
			transport http {
				dial_timeout 2s
				response_header_timeout 20s
			}
		}
	}
```

Why each part is what it is:

* **`max_size 65536`** — a bare byte count, never `64KB`. Caddy reads `KB` as 1000 bytes; the services' limits are
  KiB. 64 KiB is above the service's largest shared-route body (48 KiB on `/api/games/events`) and above its normal
  32 KiB, so this cap never refuses something the service would have accepted.
* **`header_up -Authorization` and `-Cookie`** — the service never needs them; `X-Wallet-Session` is the player
  credential and it passes through. `Authorization` **is** preserved on the Records routes, which is why this
  handler must not cover them.
* **`-CF-Connecting-IP`, `-Forwarded`, `-X-Forwarded-*`, `-X-Real-IP`** — the edge supplies client address facts
  itself; a client-forged header must not reach the service.
* **No `Access-Control-Allow-Origin` header here.** The service owns that decision through `GAMES_CORS_ORIGINS`; a
  blanket edge header would make a wildcard real.

### 2.2 The verifier submission handler, which must sit **above** the general one

`POST /api/games/verifiers` legitimately carries 2 162 688 bytes. If it fell under the 65 536 cap above it would be
refused at the edge with a `413` the service never saw, and the developer would be debugging a service that was
never asked.

```
	@games_verifier_submit {
		method POST
		path /api/games/verifiers
	}
	handle @games_verifier_submit {
		request_body {
			max_size 3145728
		}
		reverse_proxy 127.0.0.1:8095 {
			import cloudflare-trusted-proxy
			header_up -Authorization
			header_up -Cookie
			header_up -CF-Connecting-IP
			header_up -Forwarded
			header_up -X-Forwarded-Host
			header_up -X-Forwarded-Proto
			header_up -X-Real-IP
			transport http {
				dial_timeout 2s
				response_header_timeout 20s
			}
		}
	}
```

### 2.3 `/internal/*` closed at the edge

Both services' internal routes are loopback-only. Without this, the catch-all would forward them to the node.

```
	handle /internal/* {
		respond 404
	}
```

### 2.4 Position in the file — this is the security property, not tidiness

Caddy evaluates `handle` routes **in the order written**. The required order inside `api.ultranetwork.cc`:

| # | Handler | Why it must be where it is |
|---|---|---|
| 1 | `@records` — `/api/games/g`, `/api/games/g/*`, `/api/games/registry/*`, `/api/records*`, `/api/apps*` | These are the Records Service's, **not** the Games service's. A games handler above it would take `/api/games/g/*` away from Records, and nothing else in the file would say so |
| 2 | `@games_verifier_submit` | The one large body, above the general cap |
| 3 | `/api/games/*` | Everything else in the games API |
| 4 | `/internal/*` | `404` at the edge |
| 5 | catch-all → `127.0.0.1:8081` | The node, unchanged, **last** |

The Records handler stays exactly where it is. The catch-all stays last. That ordering is checked in the adapted
JSON (§4.2), not by eye.

## 3. Preconditions

1. A change reference for Step 4 specifically.
2. Explicit approval of this scope by the platform authority.
3. A named production operator.
4. An approved execution window, start and end in UTC.
5. `ultranet-games` is `active (running)` and `curl http://127.0.0.1:8095/api/games/status` answers `200` — a route
   to a dead upstream is a `502` generator, not a deployment.
6. `/etc/caddy/Caddyfile` still hashes to `52111a8c…7578bf`. **A different hash is a STOP**, not a baseline to
   adapt to: it means someone changed the file outside this process, and a backup of that would preserve the wrong
   thing.
7. `caddy.service` is active, and the host's Caddy binary is the one that will validate the file (§4.1).
8. The canonical backup of the current file exists and **validates** — the rollback path is proven before the change
   is made, not after.
9. No other production change is scheduled to conflict with the window.

**Any unexpected state is a STOP.** This procedure does not repair Caddy, Cloudflare, the unit or the service, and it
does not "tidy" the file while it is open.

## 4. Execution sequence

### 4.1 Capture and back up, before any edit

```bash
sudo sha256sum /etc/caddy/Caddyfile        # must equal 52111a8c…7578bf
sudo stat -c '%n owner=%U:%G mode=%a size=%s' /etc/caddy/Caddyfile
sudo install -d -m 0700 /root/gate2-backup
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
sudo cp -a /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.$STAMP          # canonical — the only rollback source
sudo cp -a /etc/caddy/Caddyfile /etc/caddy/Caddyfile.pre-$STAMP              # secondary convenience copy
sudo sha256sum /root/gate2-backup/Caddyfile.$STAMP /etc/caddy/Caddyfile.pre-$STAMP
sudo cmp /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.$STAMP && echo "canonical identical"
sudo caddy validate --config /root/gate2-backup/Caddyfile.$STAMP --adapter caddyfile
```

The canonical copy is authoritative; the `.pre-` copy beside the file is a convenience copy and is **never**
promoted to canon, and never restored from. If the canonical copy is missing or mismatched at rollback time, the
answer is operator review, not the secondary copy.

### 4.2 Insert the three handlers

Insert the handlers exactly as §2.1–§2.3, in the order of §2.4, inside `api.ultranetwork.cc`. Copy them from
`deploy/caddy/api.ultranetwork.cc.games.example`; do not retype `max_size`, and never write `64KB`, `3MB` or `32KB`.

### 4.3 Validate before reload

```bash
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile        # reads, does not apply
sudo caddy adapt   --config /etc/caddy/Caddyfile --adapter caddyfile        # compiled order, check below
```

`Valid configuration`, and the adapted JSON must show the compiled order of §2.4: records first, then
`/api/games/verifiers` (POST), then `/api/games/*`, then `/internal/*`, then the node catch-all, with no
`/api/games` matcher appearing before the records handler.

**A validate or adapt failure stops the step before the reload.** The running configuration is still the old one at
that point, so a stop costs nothing but the window.

### 4.4 Reload

```bash
sudo systemctl reload caddy
systemctl is-active caddy
journalctl -u caddy -n 20 --no-pager | grep -i -E "error|warn" || echo "no errors in the last 20 lines"
```

A reload is not a restart: open connections survive, and a configuration that fails to adapt leaves the previous one
running with an error in the journal — which is exactly why the journal is read rather than assumed.

### 4.5 Verify after the reload

| # | Check | Pass condition |
|---|---|---|
| 1 | `curl -si https://api.ultranetwork.cc/api/games/status \| head -1` | **`200`** |
| 2 | `curl -si https://api.ultranetwork.cc/api/games/explore \| head -1` | **`200`** (body `{"success":true,"games":[]}` until a game is published) |
| 3 | `curl -sI https://api.ultranetwork.cc/api/games/explore \| head -1` | **`200`** for `HEAD` too |
| 4 | `curl -si …/api/games/explore/0123456789abcdef0123456789abcdef \| head -1` | **`404`** — a real route, an unknown id |
| 5 | CORS preflight and a real cross-origin read (`VALIDATE.md` §6.1) | the approved origin `https://dashboard.ultranetwork.cc` is allowed; an unapproved origin is not |
| 6 | `curl -si …/internal/*` for `GET` and `POST` | **`404`** at the edge, and nothing reaches either service |
| 7 | `VALIDATE.md` §9 — the rest of the system | `/api/validate`, `/api/records`, `/api/stats`, the faucet host, and the node's own routes answer as before |
| 8 | `/api/games/g/*` and `/api/games/registry/*` | still answered by the **Records** service, not by games |
| 9 | `systemctl is-active ultranet-games` | still `active`; **`UnitFileState`** still `disabled` |
| 10 | Body caps | a 65 537-byte body to a shared route is refused `413`; a 2 162 688-byte verifier submission is accepted through the edge |

## 5. Rollback

**The rollback is `ROLLBACK.md` §2 — partial.** The service keeps running and keeps recording; only the route is
withdrawn. A route problem does not require stopping a healthy service, and stopping it would widen the incident.

Triggered by: any §4.5 check failing, a Caddy journal error after the reload, an unapproved interface or upstream,
or the operator's judgement that the edge is answering something it should not.

```bash
CANONICAL=/root/gate2-backup/Caddyfile.<STAMP from §4.1>
sudo sha256sum "$CANONICAL"                 # must equal the pre-change baseline
sudo cp -a "$CANONICAL" /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
sudo systemctl reload caddy
curl -si https://api.ultranetwork.cc/api/games/explore | head -1        # 404 again — the route is gone
```

`404` on `/api/games/*` is the correct end state of this rollback: it is where the origin started.

**Never, in this procedure:** delete the database; stop, restart, disable or enable `ultranet-games`; promote the
`.pre-` copy to canon; edit the unit; change Cloudflare; or re-attempt the insertion a second time in the same
window without new approval.

**If the service must also be stopped**, that is `ROLLBACK.md` §1 (full), which `systemctl disable --now`s the
service — and that is beyond this step's scope: it would need its own authorisation.

## 6. Evidence to record, at each stage

| Stage | What is recorded |
|---|---|
| Pre-change | `sha256sum` and `stat` of the installed file; the baseline comparison; both backup paths with their hashes and `cmp` result; `caddy validate` on the canonical copy; the Caddy version and unit name |
| Edit | the inserted handlers quoted as written, and where they were placed relative to the records handler and the catch-all |
| Validation | `caddy validate` output; the adapted JSON showing the compiled order of §2.4 |
| Reload | the exact command, its exit status, `is-active caddy`, and the journal lines checked |
| Verification | every §4.5 row with its status code and the timestamp it was taken |
| Rollback (only if used) | the trigger and the stage it fired in, the canonical path and its hash, the restore command and exit, the post-restore `404`, and the untouched-service proof |
| Final | file hash after the change (or after the restore), service state, and whether `/api/games/*` answers `200` or `404` |

Evidence is recorded in a Step 4 evidence form created for the purpose; no row is written from expectation.

## 7. Explicit exclusions

This window does not authorise:

* `systemctl enable` or any persistence change (`UnitFileState` must still read `disabled`);
* `daemon-reload`, or any change to `ultranet-games.service`;
* restarting, stopping or disabling `ultranet-games` — it keeps running throughout;
* **any Cloudflare change**, including the `/api/games/*` rate limits (`VALIDATE.md` §11) — those values are not
  approved by this request and Step 4 does not apply them;
* the apex `https://ultranetwork.cc` redirect, which belongs to the dashboard site's block, not to this one;
* any change to `GAMES_CORS_ORIGINS`, `games.env`, credentials or the binary;
* AppChain registration, ownership, fees, tokens, anchoring (`GAMES_RECORDS_URL` stays unset);
* wallet funding, payments, rewards, payouts or transfers;
* any other production change on the host during the window;
* `git push`, merge or deployment of any artifact.

### 7.1 A gap this step does not close, stated rather than implied

The `/api/games/*` edge rate limits are **not** part of Step 4 and are not approved here. Opening the route without
a limit is a real property of the resulting deployment: the service has body caps and a session requirement, not a
rate limiter, and `CLOUDFLARE_RULES.md` has no `/api/games/*` rule. The reviewed values belong to Step 5
(`VALIDATE.md` §11). Approving Step 4 means accepting a public route with **no edge rate limit yet**, recorded as
such rather than described as complete.

## 8. Approvals required before this window

**All seven fields are recorded, and the approval is quoted in §8.1.** Nothing was inferred from Step 3's approval:
the reference, the window and the acceptance are this step's own.

| # | Field | State | Note |
|---|---|---|---|
| 1 | Change reference (Step 4's own) | **`ULTRANET-GAMES-GATE2-STEP4-2026-12-03`** | its own; not Step 3's |
| 2 | Named platform approver | **Vladan Jotov** | the platform / production capacity, not a game-owner role |
| 3 | Named production operator | **Vladan Jotov** | the person at the console |
| 4 | Approved execution window `[UTC start, UTC end)` | **`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`** — local 11:15–12:15 Europe/Belgrade (CET) | one hour; the change itself is minutes, the rehearsal is the slowest part |
| 5 | Explicit approval of this scope | **GIVEN — 2026-12-03**, quoted verbatim in §8.1 | covers §1–§7 |
| 6 | Approval date/time (UTC) | **`2026-12-03T09:50:51Z`** | recorded 24 m before the window opened |
| 7 | Acceptance of the §7 exclusions and the §7.1 gap | **YES — 2026-12-03** | accepted as part of the approval |

### 8.1 The statement — recorded 2026-12-03T09:50:51Z

> I approve Gate 2 Step 4 for the shared `ultranet-games` platform service, under change reference
> `ULTRANET-GAMES-GATE2-STEP4-2026-12-03`, for the window `[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`, with the
> scope, the handler insertion, the validation, the reload and the rollback of `STEP4-APPROVAL-REQUEST.md` §2–§6 as
> they stand at that time, and accepting the exclusions of §7 and the gap of §7.1. Recorded
> 2026-12-03T09:50:51Z.

This authorises a Caddy configuration change and one reload inside that hour, and nothing else. It does not enable
the service, does not touch Cloudflare, and does not extend to Step 5.

## 9. What this request does not establish

* **It does not establish Gate 2 PASS.** The gate asks whether `/api/games/*` reaches a healthy games service. This
  step can make the route answer; the gate row moves on the recorded answers, not on the intent.
* **It does not enable the service.** `UnitFileState` must still read `disabled`; a reboot takes the service down
  and the route would then answer `502` until Step 5.
* **It does not prove the storefront works.** The dashboard origin is allowed in `games.env`; whether the browser
  accepts the response is measured in §4.5 row 5, and the apex redirect is still missing, so a visitor on the apex
  remains outside the allowlist.
* **It does not add rate limits.** §7.1.
* **It does not authorise anything after the window.** Step 5 (`systemctl enable`, Cloudflare limits, first backup)
  needs its own approval, and a PASS here is not one.

## 10. Sign-off

| Item | Value |
|---|---|
| Approving authority | **UltraNet platform / production infrastructure** — not a game owner |
| Approved by (named platform approver) | **Vladan Jotov** — approved 2026-12-03T09:50:51Z |
| Named production operator | **Vladan Jotov** |
| Change reference | **`ULTRANET-GAMES-GATE2-STEP4-2026-12-03`** |
| Window (UTC start / end) | **`[2026-12-03T10:15:00Z, 2026-12-03T11:15:00Z)`** — local 11:15–12:15 Europe/Belgrade (CET) |
| Approval statement recorded | **yes — quoted verbatim in §8.1** |
| Approval date and time (UTC) | **`2026-12-03T09:50:51Z`** |
| Scope this request covers | Gate 2 Step 4 only: three handlers inserted into `/etc/caddy/Caddyfile`, validated, one reload, verification, and a route-only rollback |
| Execution status | **`NOT EXECUTED` — STOP at Stage 0**, 2026-12-03T10:15:09Z. Window closed unused by decision |
| Exclusions of §7, gap of §7.1 accepted | **YES — 2026-12-03**, as part of the approval in §8.1 |

**Approved 2026-12-03T09:50:51Z, executed to Stage 0, then stopped.** Stage 0 ran read-only inside the window at
`2026-12-03T10:15:09Z` and every precondition passed — the file hashed to the baseline and caddy and games were both
`active`. It then stopped **before any write**, because the installed `api.ultranetwork.cc` block is not the block
§2 assumes: it has no `@records` handler and no `8096` upstream, only a bare `reverse_proxy 127.0.0.1:8081`.

`/etc/caddy/Caddyfile` is unmodified — hash `52111a8c…7578bf`, mtime still `2026-10-31 13:38:53Z`. No backup was
taken, no rehearsal ran, no reload was performed, and no host state changed. The finding is recorded in
`STEP4-EVIDENCE.md` §C.1; the superseding request is `STEP4B-APPROVAL-REQUEST.md`. **This reference is closed.**
