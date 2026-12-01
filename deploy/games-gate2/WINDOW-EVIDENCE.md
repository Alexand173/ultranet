# Gate 2 — production installation and validation evidence

**This is a blank form.** It is filled on the host, during an approved maintenance window, by the operator who
ran each check. Nothing in it is pre-filled, and no value may be copied from `VALIDATION-RESULTS.md`, from a
workstation run of `validate.mjs`, or from any other local pass — those prove the artifact, not the host.

Three rules govern every row:

1. **A check that was not performed is recorded as `NOT PERFORMED`, never as `PASS`.** An empty cell is a
   missing answer, not a passing one.
2. **Every `Actual result` needs evidence beside it** that a second person could re-read: a command and its
   output, a journal excerpt, an HTTP status and the body that came with it, a screenshot of the edge rule.
   "Confirmed" is not evidence.
3. **Gate 2 is not PASS on the strength of a successful start, a local test, or this package's documentation.**
   The decision is made from the host's answers below.

Execution status: ☐ NOT STARTED  ☐ IN PROGRESS  ☐ COMPLETED  — state today: **NOT STARTED**, nothing in this
package has ever been run against a production host.

| Field | Value |
|---|---|
| Date and time | `[UTC timestamp]` |
| Operator | `[name or role]` |
| Host | `[hostname]` |
| Approved maintenance window | `[approval reference]` |

## The checks

| Check | Expected result | Actual result | Evidence |
|---|---|---|---|
| Pre-deployment snapshot | Existing services and configuration recorded | `[fill in]` | `[log/reference]` |
| Games binary | Correct version and SHA-256 | `[fill in]` | `[hash]` |
| Dedicated system user | Correct ownership and permissions | `[fill in]` | `[command output]` |
| Environment file | All required variables present; secrets not printed | `[fill in]` | `[redacted validation]` |
| Four required credentials | All four exist and are readable by the service | `[fill in]` | `[credential names/status only]` |
| Payout wallet | `PAYOUT WALLET STATUS: DISABLED` — the printed address matches `GAMES_PAYOUT_ADDRESS`, and the balance is zero; nothing was funded | `[fill in]` | `[redacted: the address and a zero balance; no key material]` |
| Ledger access | Service can read the production ledger before listening | `[fill in]` | `[startup log]` |
| AppChain ownership | Required owner/chain relationships verified | `[fill in]` | `[ledger evidence]` |
| Service startup | Active; no restart loop or StartLimitBurst exhaustion | `[fill in]` | `[systemctl status/log]` |
| Loopback API | Expected Games endpoints respond | `[fill in]` | `[HTTP status/body summary]` |
| Caddy configuration | Actual production configuration validates | `[fill in]` | `[validation output]` |
| Reverse proxy | Public Games routes reach the service | `[fill in]` | `[HTTP results]` |
| CORS | Exact approved storefront origin accepted; unapproved origin rejected | `[fill in]` | `[browser/curl evidence]` |
| Authentication | Anonymous and invalid sessions rejected where required | `[fill in]` | `[HTTP results]` |
| Public explore | Published/active visibility rules preserved | `[fill in]` | `[HTTP result]` |
| Rate limiting | Required edge limits verified | `[fill in]` | `[Cloudflare evidence]` |
| Logs | No credentials, tokens, or private keys exposed | `[fill in]` | `[redacted log review]` |
| Rollback readiness | Documented rollback path available and verified | `[fill in]` | `[rollback evidence]` |

## Where each check is performed

This table says which procedure produces each answer. It is not a substitute for the procedure, and it is not
evidence by itself.

| Check | Procedure that produces it |
|---|---|
| Pre-deployment snapshot | `INSTALL.md` §6 (proxy configuration backed up before editing), `ROLLBACK.md` §1.1 |
| Games binary | `INSTALL.md` §1 — built on the build host; the SHA-256 recorded there is the one compared here |
| Dedicated system user | `INSTALL.md` §2, §3 |
| Environment file | `INSTALL.md` §4; the variable inventory is the one `validate.mjs` asserts |
| Four required credentials | `INSTALL.md` §5 to §5.3; `VALIDATE.md` §2 for why none of them is optional |
| Payout wallet | `INSTALL.md` §5.1; the funding position is `SECURITY.md` §3 |
| Ledger access | `INSTALL.md` §8, `VALIDATE.md` §4 — read the first start's journal, not the exit code |
| AppChain ownership | `docs/runbooks/games-go-live-checklist.md` §C; `SECURITY.md` §6 item 6 |
| Service startup | `VALIDATE.md` §4; the StartLimitBurst failure mode is `SECURITY.md` §6 item 5 |
| Loopback API | `VALIDATE.md` §5 (`ss -ltnp` and the local health calls) |
| Caddy configuration | `VALIDATE.md` §3.1–§3.3 — **the installed file on the host, not the example in this repo** |
| Reverse proxy | `VALIDATE.md` §3.4 then §6 |
| CORS | `VALIDATE.md` §6.1 — both halves: the approved origin works and an unapproved one does not — and §6.2, which is what makes a single-origin allowlist safe |
| Authentication | `VALIDATE.md` §7, and §10 for the owner catalog's three answers |
| Public explore | `VALIDATE.md` §6; the visibility rule is `SECURITY.md` §4's last paragraph |
| Rate limiting | `WINDOW-REQUEST.md` §8 (the proposal and its blank fields) and `VALIDATE.md` §11 (the test sequence). Nothing yet: no `/api/games/*` rule exists, and the numbers are an owner decision (`SECURITY.md` §6 item 8). This row is answered by a rule identifier plus both test outputs, never by a number chosen during the window |
| Logs | `VALIDATE.md` §4 and §5 journals; the exposure it is checking for is `SECURITY.md` §1 rows 6–7 |
| Rollback readiness | `ROLLBACK.md` §1.1–§1.4, rehearsed before the route is opened — not after |

Two rows deserve their own sentence, because they are the ones most easily answered too quickly:

* **Caddy configuration** is the *installed* file. `deploy/caddy/api.ultranetwork.cc.games.example` is a
  reviewed shape, not the host's config; and the production unit and config path are not in this repository
  (`SECURITY.md` §6 item 7). Record the path that was actually validated.
* **Authentication** must show the owner catalog's three answers from `VALIDATE.md` §10 — `401` anonymous,
  `200` for the holder, `404` for a stranger — because that is the behaviour Option C changed, and a `200`
  without a session would mean the deployed binary predates it.

## Final gate decision

- [ ] **PASS** — all required production checks passed.
- [ ] **PARTIAL** — service installed, but one or more required checks remain.
- [ ] **FAIL** — a critical check failed; rollback or remediation required.

| Field | Value |
|---|---|
| Outstanding blockers | `[list]` |
| Rollback performed | `YES / NO` |
| Production configuration changed | `YES / NO` |
| Final approval for public activation | `PENDING / APPROVED / NOT APPROVED` |

Once filled, the answers here are what `docs/GAMES_LIVE_RELEASE_GATES.md` gate 2 is updated from — in the
gate row's own words, with the host's numbers, not with this package's expectations.
