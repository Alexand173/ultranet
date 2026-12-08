# Gate 2 window request — blank operator form

**This is the fillable twin of `WINDOW-REQUEST.md` §11.** The policy it implements lives there; if the two ever
disagree, §11 governs and this file is wrong. Nothing in this file is filled in, and nothing in it is a decision.

**An unfilled field is not an approval.** A blank line means "no answer yet", never "agreed". So does a chat
message, a verbal go-ahead, an approval of a different document, or the existence of this package. While any
`[REQUIRED: …]` below is unfilled, nothing on the production host may be touched — no SSH, no `scp`, no `useradd`,
no `install`, no backup, no service action, and no Caddy change.

## How to read the fields

| Marker | Meaning |
|---|---|
| `[REQUIRED: …]` | mandatory. The window does not open until it is filled |
| `[TO BE VERIFIED]` | a host fact that must be measured during the window, not asserted beforehand |
| `[OPERATOR TO COMPLETE]` | filled by the person who runs the commands, in the window, from what they observed |
| `[APPROVER TO COMPLETE]` | filled by the person authorizing the change |
| **DECISION** | requires an explicit `YES` or `NO`. Anything else — blank, "probably", "fine" — is `NO` |
| NAME / TIMESTAMP / HASH / PATH / TEXT | the kind of value expected; each has its own format note |

A `NO` anywhere in a **DECISION** field stops the window. It is not a prompt to ask again with different wording.

## 1. The approval itself

| # | Field | Kind | Required | Value |
|---|---|---|---|---|
| 1.1 | Change / ticket reference | TEXT — the identifier the change is tracked under | **REQUIRED** | `[REQUIRED: change/ticket reference]` |
| 1.2 | Named operator — the person who will run the commands | NAME + a way to reach them | **REQUIRED** | `[REQUIRED: operator name and channel]` |
| 1.3 | Approving owner — the person authorizing the change | NAME | **REQUIRED** | `[REQUIRED: approving owner name]` |
| 1.4 | Maintenance window start | TIMESTAMP — UTC, `YYYY-MM-DDThh:mm:ssZ` | **REQUIRED** | `[REQUIRED: UTC start]` |
| 1.5 | Maintenance window end | TIMESTAMP — UTC, `YYYY-MM-DDThh:mm:ssZ` | **REQUIRED** | `[REQUIRED: UTC end]` |
| 1.6 | **Window explicitly approved** | **DECISION — `YES` / `NO`** | **REQUIRED** | `[REQUIRED: YES / NO]` |
| 1.7 | Where the approval is recorded (ticket, mail, signed note) | EVIDENCE — a location a second person can read | **REQUIRED** | `[APPROVER TO COMPLETE: where it is written down]` |

Only a **`YES` in 1.6**, with 1.1–1.5 and 1.7 filled and the window current, permits sections 2–7 to be executed.

## 2. What the window will act on

Two kinds of row here. The fixed rows are established by evidence in this package — confirm they are still true
rather than re-typing them. The `[TO BE VERIFIED]` rows are host facts that have never been measured, and filling
them from expectation is the mistake this form exists to prevent.

| # | Field | Kind | Value |
|---|---|---|---|
| 2.1 | Production host | PATH/HOST — fixed by Phase A | `ubuntu-4gb-nbg1-2`, reached as `production-faucet` — **confirm at 3.1** |
| 2.2 | Target service / unit | NAME — fixed by the package | `ultranet-games`, **not installed** — confirm at 3.2 |
| 2.3 | Artifact on the build host | PATH — fixed by the cold build | `/home/valerian/.kombai/artifacts/games-gate2/ultranet-games-41339e9-cold-20261201` |
| 2.4 | Source revision of the artifact | HASH/REV — fixed | `41339e9` (cold build; `WINDOW-EVIDENCE.md`, Phase B) |
| 2.5 | Expected SHA-256 of the artifact | HASH — fixed, 64 hex characters | `3553058842686e94738b8350ca9dfab3295aa4deb70e7416e7d47a8a830103c1` |
| 2.6 | Artifact shape | TEXT — fixed | 19 082 416 bytes, x86-64 ELF, needs `GLIBC_2.34`; host has 2.39 (COMPATIBLE) |
| 2.7 | Service account state | NAME + **`[TO BE VERIFIED]`** | `ultranet-games` — `[REQUIRED: OPERATOR TO RECORD `getent passwd` / `getent group` output]` |
| 2.8 | Install directory state | PATH + **`[TO BE VERIFIED]`** | `/opt/ultranet-games` — `[REQUIRED: OPERATOR TO RECORD owner, group, mode from `stat`]` |
| 2.9 | Caddyfile | PATH — fixed by Phase A | `/etc/caddy/Caddyfile` |
| 2.10 | Caddyfile baseline hash | HASH — fixed, 64 hex characters | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` — **re-measure at 3.6** |
| 2.11 | **Canonical** rollback backup | PATH — pattern, `<stamp>` is `YYYYMMDDThhmmssZ` | `/root/gate2-backup/Caddyfile.<stamp>` — **the authoritative rollback source**; `ROLLBACK.md` §1.3 and §2 restore from this and nothing else |
| 2.12 | **Secondary** operational copy | PATH — pattern, same `<stamp>` | `/etc/caddy/Caddyfile.pre-<stamp>` — **not** an equal authority; never restored from, never a silent fallback |

## 3. Verification to be recorded before the window continues

Every row is a **REQUIRED** measurement. The command is in the authoritative procedure; the value is written here
by the operator, from what the command actually printed.

| # | Check | Command source | Expected | Recorded result |
|---|---|---|---|---|
| 3.1 | Host identity — the machine reached is the machine named | `TRANSFER.md` §0 / `WINDOW-EVIDENCE.md` Phase A | `hostname` returns the name in 2.1 | `[OPERATOR TO COMPLETE: hostname output]` |
| 3.2 | Unit not already installed | `TRANSFER.md` step 3 | no `ultranet-games` unit, nothing on `8095` | `[OPERATOR TO COMPLETE]` |
| 3.3 | Service account | `TRANSFER.md` step 1 | absent on a first installation, and recorded either way | `[TO BE VERIFIED: `getent` output]` |
| 3.4 | `/opt` and `/opt/ultranet-games` | `TRANSFER.md` step 3 | `/opt` exists; the install directory is recorded, not assumed | `[TO BE VERIFIED: `ls -ld` and `df -h /opt`]` |
| 3.5 | Free space under `/opt` and `/tmp` | `TRANSFER.md` step 3 | comfortably above 19 082 416 bytes on both | `[OPERATOR TO COMPLETE]` |
| 3.6 | Caddyfile still at the baseline | `TRANSFER.md` step 10 | `sha256sum` equals 2.10 | `[OPERATOR TO COMPLETE: hash]` |
| 3.7 | Staged copy matches the artifact | `TRANSFER.md` step 7 | `sha256sum` equals 2.5 | `[OPERATOR TO COMPLETE: hash]` |
| 3.8 | Installed binary matches the staged copy | `TRANSFER.md` step 9 | `sha256sum` equals 2.5 **and** `cmp -s` exits 0 | `[OPERATOR TO COMPLETE: hash + cmp result]` |
| 3.9 | Installed metadata | `TRANSFER.md` step 9 | `root:root 0755`, size 19 082 416 | `[OPERATOR TO COMPLETE: stat output]` |
| 3.10 | Canonical backup verified | `TRANSFER.md` steps 10–11 | `cmp` vs source, `sha256sum` equals 2.10, `stat` matches the source's owner/group/mode | `[OPERATOR TO COMPLETE: hash + stat]` |
| 3.11 | Secondary copy verified | `TRANSFER.md` steps 10–11 | the same three, **plus** `cmp` against the canonical copy | `[OPERATOR TO COMPLETE: hash + stat]` |

A mismatch in any row **stops the window**. It is not a prompt to install the file that is already there, or to
re-copy until the hashes agree with something.

## 4. What this approval covers

**Operator and approver confirm this scope: `[REQUIRED: YES / NO]`.** A `NO` here means the approval does not match
this package, and nothing runs.

| In scope, once 1.6 is `YES` | Order | Kind of action |
|---|---|---|
| Check, create and verify the service account and `/opt/ultranet-games` | `TRANSFER.md` 1–5 | production write |
| Transfer the binary to `/tmp` and verify the staged hash | `TRANSFER.md` 6–7 | production write |
| Install `root:root 0755` and verify the installed hash and bytes | `TRANSFER.md` 8–9 | production write |
| Create and verify the canonical and secondary Caddyfile backups | `TRANSFER.md` 10–11 | production write |
| Record every result above | `TRANSFER.md` 12 / `WINDOW-EVIDENCE.md` | local and documentation |

## 5. What this approval does **not** authorize

Approving the transfer, the installation, or the backups **does not** authorize any of the following. Each needs its
own explicit approval, recorded separately, and none is implied by this one.

**Approver acknowledges this exclusion list: `[REQUIRED: YES / NO]`.**

| Excluded | Needs its own approval |
|---|---|
| Starting, stopping or restarting `ultranet-games`; loading or enabling the unit | yes — separate gate |
| Editing `/etc/caddy/Caddyfile` in any way | yes — separate gate |
| `caddy validate`, `caddy adapt`, `systemctl reload caddy`, or any Caddy restart | yes — separate gate |
| Any Cloudflare rule, rate limit or DNS change | yes |
| Payments, payouts, wallet funding, entry payments, or any ledger or database operation | yes |
| Credential creation, `systemd-creds encrypt`, or `shred` of any plaintext key | yes |
| Exposing any public route | yes |

`GAMES_GRID_PAYS` and `GAMES_CHESS_PAYS` stay `false`, `GAMES_OPERATOR_TOKEN` stays unset, and the payout wallet
stays `DISABLED` and unfunded. **Operator confirms these four states unchanged: `[REQUIRED: YES / NO]`.**

## 6. Before the window: rollback readiness

| # | Check | Required | Confirmed |
|---|---|---|---|
| 6.1 | Canonical backup location understood: `/root/gate2-backup`, `0700`, created in the window itself | **REQUIRED** | `[REQUIRED: YES / NO]` |
| 6.2 | `ROLLBACK.md` §1.3 read by the operator | **REQUIRED** | `[REQUIRED: YES / NO]` |
| 6.3 | Rule understood: a missing or mismatched **canonical** backup stops the rollback for operator review; the secondary copy is **never** a silent fallback | **REQUIRED** | `[REQUIRED: YES / NO]` |
| 6.4 | Known rollback target state: `/api/games/*` answers `404`, every other origin behaves as before | **REQUIRED** | `[REQUIRED: YES / NO]` |
| 6.5 | Database, credentials and journals preserved through any rollback | **REQUIRED** | `[REQUIRED: YES / NO]` |

## 7. Stop conditions, escalation and sign-off

| # | Field | Kind | Required | Value |
|---|---|---|---|---|
| 7.1 | Stop conditions acknowledged | **DECISION** | **REQUIRED** | `[REQUIRED: YES / NO]` — every STOP in `TRANSFER.md` (§0 gates, steps 2, 5, 7, 9, 10) plus: hash mismatch anywhere, an unexpected owner/mode on an existing directory, a Caddyfile not at the baseline, an account that exists when it should not, and any request to proceed past a failed check |
| 7.2 | Escalation contact — who is woken, and how | NAME + reachable channel | **REQUIRED** | `[REQUIRED: name and channel]` |
| 7.3 | Operator declaration | TEXT — `[OPERATOR TO COMPLETE]` | **REQUIRED** | `[OPERATOR TO COMPLETE: "I ran these steps in this window and recorded the results as written"]` |
| 7.4 | Operator signature / name | NAME | **REQUIRED** | `[REQUIRED: operator signature]` |
| 7.5 | Sign-off timestamp | TIMESTAMP — UTC, `YYYY-MM-DDThh:mm:ssZ` | **REQUIRED** | `[REQUIRED: UTC timestamp]` |

## 8. What happens if this form stays blank

Nothing. `WINDOW-EVIDENCE.md` keeps its rows unanswered, Gate 2 stays **`NOT EXECUTED / PARTIAL`**, and the
production host is not contacted — which is the correct state until a named operator, an approving owner, a change
reference and a `YES` exist on the same page.
