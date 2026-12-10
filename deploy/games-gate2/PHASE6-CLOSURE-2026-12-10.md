# Deployment Gate 2 — closure record (2026-12-10)

**Verdict: `GATE 2 — PASS`.** Phases 0–6 are complete. This document **supersedes**
`PHASE6-ACCEPTANCE-2026-12-10.md`, which stays in place unchanged; that record said Phase 6 was `PARTIAL` because
the only canonical proxy backup predated the Records route. The owner chose the first of its two options — refresh
the canonical copy rather than rehearse a rollback — and that is the one production change recorded here.

## 1. The change that closed Phase 6

One write, inside the backup directory, with no effect on what the proxy serves:

```bash
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
sudo cp -p /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.pre-backuprefresh.${STAMP}
```

| | |
|---|---|
| Copy | `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z` |
| SHA-256 | `eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6` — equal to the live file |
| Owner / mode / size | `root:root`, `0644`, `5 698` B |
| Inode | `10766` |
| Live file after the copy | `eb4f4448…c725b6`, unchanged |
| `caddy` `MainPID` | `1328682` before **and** after — no restart, no reload |
| `caddy` `NRestarts` | `0` before and after |
| Reload lines in the journal after the operation | **0** |
| `ultranet-games` | `active`, `NRestarts 0` — untouched |

No reload, no `daemon-reload`, no `restart`, no configuration edit, no Cloudflare change. The copy is what makes
`ROLLBACK.md` §1.3 usable for **today's** baseline instead of reverting both the Games route and the Records route.

## 2. Phase status at closure

| Phase | State | Evidence |
|---|---|---|
| 0 — Preparation | **PASS** | `WINDOW-EVIDENCE.md` |
| 1 — Installation | **PASS** | `STEP2-EVIDENCE.md`; unit sha256 `4bd47749…0b779a` |
| 2 — Routing | **PASS** | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` — `EXECUTED — PASS`, 27/27, live `2026-12-04T10:03:14Z`; Records `RECORDS-ROUTING-EVIDENCE-V3.md` — 14/14 |
| 3 — CORS | **PASS** | measured 2026-12-10: apex `204` + `access-control-allow-origin`, dashboard and `evil.example` `403` with no header |
| 4 — Edge / Caddy | **PASS** | live file `eb4f4448…c725b6`, `5 698` B; `caddy active`, `MainPID 1328682`, `NRestarts 0` |
| 5 — Enable | **PASS** | `STEP4B-ENABLE-EVIDENCE.md` — `ENABLE — PASS`; unit `active`+`enabled` |
| 6 — Rollback / Acceptance | **PASS** | this document: canonical source refreshed (§1), procedure and assets verified (§4) |

## 3. LIVE verification, unchanged since the acceptance record

| Check | Result |
|---|---|
| `https://ultranetwork.cc/games` | `200`; renders the empty state honestly — "the catalog is connected and answering — it is simply empty" |
| `https://ultranetwork.cc/games/developers` | `200` |
| `GET /api/games/status` | `200`, `accepting:true`, grid and chess both `pays:false` |
| `GET /api/games/explore` | `200`, `games:[]`, `entry_payments_enabled:false`, `rewards_enabled:false` — the real state, not mock data |
| `GET /api/games/explore/1` | `404` — no published game with that id |
| `GET /api/records/status`, `/api/appchain/overview` | `200`, `200` |
| CORS | approved origin only |
| Rate limit | 10 requests / 10 s, active on **GET and POST**, recovery ~10–12 s |
| Caps | over-cap request refused (`413`, `123` B, measured twice on the host); accepted behaviour, `A10` still `NOT TESTED` by design |
| Health | every unit `active`, `NRestarts 0`; `caddy` `MainPID` unchanged across every check |
| Money | payments, rewards and payouts off; no transaction, no payout |

Repeating a green test produces a second result rather than a confirmation of the first, so Phases 0–5 were cited,
not re-run.

## 4. Rollback readiness as accepted

| Asset | Value |
|---|---|
| Live binary | `19 151 320` B, sha256 `a1525b54…b19364` |
| Rollback binary | `ultranet-games.bak-20261209T174228Z`, `19 117 336` B |
| Database backup | `games-20261209T174228Z.db`, `516 096` B, `0600` — opened from a `/tmp` copy: 36 tables, `integrity ok`, every counted table at 0 rows |
| Live database | `games.db` 4 096 B + WAL 1 437 912 B; read as a `/tmp` copy: 36 tables, `integrity ok` |
| Proxy source | **`Caddyfile.pre-backuprefresh.20261210T110155Z`** (§1) |
| Scripts | `/root/p1-rollback.sh`, `deploy/games-gate2/rollback.sh`; procedures `ROLLBACK.md` §1–§5 |

**The one accepted limit, recorded rather than hidden:** no rollback has ever been executed against this release.
The rehearsal that `ROLLBACK.md` would exercise is a stop/restore/start sequence, which needs its own window, and
the owner closed Phase 6 by refreshing the backup source instead (decision of 2026-12-10). The assets above are
verified present, readable and restorable; what is unproven is the execution.

## 5. What this closure does not cover

* Games registration and publication — the owner's own act, unchanged by this record.
* Chess verifier submission and approval (`P3`) — not executed, and outside Gate 2.
* Android readiness — a separate document, and not a Gate 2 phase.
* Cloudflare: the 10/10 rule stays exactly as it is; the POST-only 60/60 proposal remains rejected.

## 6. The amendment to `ROLLBACK.md` that should land with this document

`ROLLBACK.md` §1.3 still names the 2026-12-03 copy. The one-line change, not applied here because this record was
written without touching a procedure an operator follows:

```diff
-**The source is the canonical copy and nothing else:** `/root/gate2-backup/Caddyfile.<the timestamp taken in
-INSTALL.md §6>`. The `/etc/caddy/Caddyfile.pre-<timestamp>` copy taken in the same step is a secondary
-convenience copy, not an equal authority — it is not restored from, and it is not promoted to canon.
+**The source is the canonical copy and nothing else:** `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z`
+(sha256 `eb4f4448…c725b6`, `5 698` B), which is the baseline as of 2026-12-10 — it includes both the Games route and
+the Records route. The `/etc/caddy/Caddyfile.pre-<timestamp>` copies are secondary convenience copies, not equal
+authority — they are not restored from, and they are not promoted to canon.
 ```

Until that lands, an operator reading §1.3 literally would restore `Caddyfile.20261203T110339Z` (`3 214` B) and
lose Records routing along with the Games route.
