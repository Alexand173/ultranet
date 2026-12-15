# Review diffs — PR #30 and PR #31 (2026-12-10, regenerated)

The complete diffs of both open pull requests, for review without a GitHub connection. **Nothing here is retyped:**
each section is the byte-for-byte stdout of `git diff` on the branch it names, wrapped in a four-backtick fence so the
triple-backtick fences inside the documentation do not terminate it. The SHA-256 printed for each section is of the
diff text alone, and §4 shows how to check it against the branch.

**This supersedes the earlier copy of this file**, which stopped at PR #31's first commit (`63a99e2`). §0 lists the
commits each section now covers.

Producing this file changed nothing: it is untracked, uncommitted and unpushed, part of no branch, and production was
not touched. Neither PR was modified.

## 0. Provenance

| | PR #30 | PR #31 |
|---|---|---|
| Branch | `docs/gate2-closure` | `fix/android-games-catalog-and-lock` |
| Head commit | `1da472f` | `bd7eba8` |
| Base | `dd41dde` | `dd41dde` |
| Files changed | 6 | 10 |
| Diff lines | 570 | 1529 |
| Diff SHA-256 | `e59c09deb26f0619d6c76a50e25404a14fe46a2be23581900e8d84e01677e433` | `0e000994c2cbb5d80c9f3160e2dd845b325093aaac7b855b6b59e06606e67409` |

Commits covered:

| PR | Commits |
|---|---|
| #30 | `13861b7` closure record and rollback repoint · `52ce987` apksigner correction and the split verdict · `1da472f` `TRANSFER.md` |
| #31 | `63a99e2` catalog read and lock-ended session · `bd7eba8` catalog-only directory, checked-server rule, strict types, ULTRA wording |

The command, run in each branch's own worktree:

```bash
git diff origin/main...HEAD
```

Both branches fork from the same `origin/main`, so the three-dot range is the change set GitHub shows in each PR: LF
endings, no colour, no pager, paths relative to the repository root.

## 1. PR #30 — Gate 2 documentation, rollback and Android readiness

Four files are new; `ROLLBACK.md` and `TRANSFER.md` are modifications.

| File | Insertions | Deletions |
|---|---|---|
| `android-app/docs/release-signing-procedure.md` | 138 | 0 |
| `deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md` | 78 | 0 |
| `deploy/games-gate2/PHASE6-ACCEPTANCE-2026-12-10.md` | 133 | 0 |
| `deploy/games-gate2/PHASE6-CLOSURE-2026-12-10.md` | 113 | 0 |
| `deploy/games-gate2/ROLLBACK.md` | 15 | 6 |
| `deploy/games-gate2/TRANSFER.md` | 9 | 2 |

`release-signing-procedure.md` is a **new file**, so its diff carries the whole document, §4 included — the section
that replaces the false claim with the certificate-digest comparison. Nothing is elided anywhere in either diff.

## 2. PR #31 — Android: the catalog decides the list, and only a checked server opens

Two files are new (`GamesCatalogScreenTest.kt` is new in `bd7eba8`; `GamesCatalog.kt` in `63a99e2`). The rest are
modifications.

| File | Insertions | Deletions |
|---|---|---|
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/ChessScreenTest.kt` | 16 | 21 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/FakeGamesServer.kt` | 58 | 2 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesCatalogScreenTest.kt` | 244 | 0 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesDirectoryTest.kt` | 28 | 19 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesRewardsTest.kt` | 5 | 2 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesApi.kt` | 32 | 0 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesCatalog.kt` | 279 | 0 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/ui/UltraVerseApp.kt` | 17 | 3 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/ui/games/GamesScreen.kt` | 206 | 44 |
| `android-app/app/src/test/java/cc/ultranet/ultraverse/data/GamesCatalogTest.kt` | 330 | 0 |

<!-- BEGIN PR30 -->
````diff
diff --git a/android-app/docs/release-signing-procedure.md b/android-app/docs/release-signing-procedure.md
new file mode 100644
index 0000000..b981cfc
--- /dev/null
+++ b/android-app/docs/release-signing-procedure.md
@@ -0,0 +1,138 @@
+# Release signing procedure
+
+What to run, in order, when a signed APK is approved. Nothing in this document has been executed: no keystore
+exists, no `ANDROID_RELEASE_*` variable is set anywhere, and no release APK has been built.
+
+The build already reads four environment variables (`android-app/app/build.gradle.kts`). With all four present,
+`release` is signed with that key; with any missing, the release variant falls back to the **debug** key and Gradle
+prints, on every build:
+
+```
+ANDROID_RELEASE_* is not set: the release variant is debug-signed and must not be distributed.
+```
+
+That warning is the only thing standing between a debug-signed artefact and a distribution channel, so step 4 exists
+to prove **which key** signed the artefact — against a fingerprint recorded before the build — rather than trust the
+absence of a warning, or a tool that was never designed to tell the two keys apart.
+
+## 0. Decisions that must exist first
+
+| Decision | Why it blocks |
+|---|---|
+| Distribution channel (own host or a store) | determines minSdk, the listing, and the crash-reporting answer |
+| Who holds the keystore and where the offline copy lives | a lost keystore cannot be recreated; the app can never be updated under the same identity |
+| Versioning policy | `versionCode` must increase on every upload or the store refuses the second one |
+
+## 1. The keystore — generated by the owner, offline, once
+
+On a machine that is not the build workstation, with the output written to removable media, not to this repository:
+
+```bash
+keytool -genkeypair -v \
+  -keystore ultranet-release.jks \
+  -alias ultranet-release \
+  -keyalg RSA -keysize 4096 -validity 10000
+```
+
+Then record the certificate identity, which is what a future build is proved against:
+
+```bash
+keytool -list -v -keystore ultranet-release.jks -alias ultranet-release | sed -n '/SHA256:/p'
+```
+
+Two copies minimum: one offline, one in a safe whose access is recorded. Neither is a file in this repository, and
+neither belongs in a CI secret that a fork of a public repo could read — this repository is public.
+
+## 2. The four variables — one shell, never committed
+
+```bash
+export ANDROID_RELEASE_STORE_FILE=/secure/path/ultranet-release.jks
+export ANDROID_RELEASE_STORE_PASSWORD='…'
+export ANDROID_RELEASE_KEY_ALIAS=ultranet-release
+export ANDROID_RELEASE_KEY_PASSWORD='…'
+```
+
+Rules that the build does not enforce for you: no keystore, `.jks`, `.keystore` or password file under the working
+tree; `git status` clean of them before any commit; never `echo` a password into a log or a shell history that is
+kept.
+
+## 3. The signed build
+
+```bash
+cd android-app
+. ./env.sh
+./gradlew --no-daemon clean assembleRelease
+```
+
+Expected: the `ANDROID_RELEASE_* is not set` warning is **absent** from the output, and
+`app/build/outputs/apk/release/app-release.apk` exists.
+
+## 4. Prove the signature before the artefact leaves the machine
+
+```bash
+APK=app/build/outputs/apk/release/app-release.apk
+BUILD_TOOLS="$ANDROID_HOME/build-tools/$(ls "$ANDROID_HOME/build-tools" | sort -V | tail -1)"
+"$BUILD_TOOLS/apksigner" verify --print-certs "$APK"
+```
+
+**What `verify` proves, and what it does not.** It proves the APK carries a signature that is cryptographically valid
+over the bytes on disk — nothing was altered after signing — and it exits non-zero when a signature is missing or
+broken. It says nothing about *whose* key signed the artefact: a debug-signed APK verifies exactly as successfully as
+a release-signed one, because `apksigner` has no notion of "debug" or "release". **So a zero exit code is not
+evidence that step 3 avoided the fallback**, and a passing `verify` must never be read as one.
+
+**The check that decides is the certificate digest, compared mechanically.** The printed `Signer #1 certificate
+SHA-256 digest` must equal the value recorded in step 1:
+
+```bash
+normalise() { tr -d ':' | tr 'A-F' 'a-f' | tr -d '[:space:]'; }
+EXPECTED=$(printf '%s' '<the SHA256 value from step 1>' | normalise)
+ACTUAL=$("$BUILD_TOOLS/apksigner" verify --print-certs "$APK" \
+         | sed -n 's/^Signer #1 certificate SHA-256 digest: //p' | normalise)
+[ -n "$ACTUAL" ] && [ "$ACTUAL" = "$EXPECTED" ] \
+  || { echo "REFUSING: signer ${ACTUAL:-<none>} is not the recorded release certificate"; exit 1; }
+```
+
+A debug certificate reaches that comparison as a different digest (`CN=Android Debug, O=Android, C=US` is the
+default debug certificate, and its digest is not the recorded one), so the command above stops the build rather than
+letting it through. The printed **DN** is a useful diagnostic — seeing `CN=Android Debug` tells you the fallback
+happened — but the digest is the authority, never the DN, which anyone can put any text into.
+
+A different property worth checking separately, if the distribution channel cares: `aapt2 dump badging "$APK"` lists
+`application-debuggable` when the APK is debuggable. That is the `debuggable` flag, not the signing key, so it neither
+proves nor replaces the digest comparison above.
+
+## 5. Record the artefact
+
+One line per build, in the release record kept beside this procedure, with no secrets in it:
+
+```bash
+sha256sum "$APK"
+ls -l "$APK"
+```
+
+| Field | Source |
+|---|---|
+| APK SHA-256 and byte size | `sha256sum`, `ls -l` |
+| `versionCode`, `versionName` | `android-app/app/build.gradle.kts` at the built commit |
+| Signing certificate SHA-256 | step 4 |
+| Commit SHA the APK was built from | `git rev-parse HEAD` |
+| Date and initials of who signed | manual |
+
+## 6. One device pass, once per release
+
+Install the signed APK (`adb install -r`) on a real device, and run the instrumented suite from the same commit
+(`./run-instrumented-tests.sh`) against it. A signature proves origin; it proves nothing about the app starting.
+
+## 7. The next release
+
+Bump `versionCode` by at least one and `versionName` with it, rebuild, and repeat steps 3–6. An upload with an
+unchanged `versionCode` is refused, and a build with the wrong key is refused by every device that already has the
+app — both failures appear only at install time, which is why steps 4 and 5 are mandatory rather than advisory.
+
+## 8. What must never happen
+
+* A keystore, its password, or a `.jks` file in a commit, a PR, a CI log or a chat message.
+* A debug-signed APK distributed to anyone, even for testing outside the team.
+* A second keystore generated "because the first is lost" and published under it — that is a different app to every
+  device that installed the first one.
diff --git a/deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md b/deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md
new file mode 100644
index 0000000..07b312f
--- /dev/null
+++ b/deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md
@@ -0,0 +1,78 @@
+# Android release readiness — preparation record (2026-12-10)
+
+**Nothing here was released.** No keystore was generated, no `ANDROID_RELEASE_*` variable was set, no release APK
+was built, no store listing exists. This document records what signing needs, what the build does today without it,
+and what the two functional gaps were and now are.
+
+## 1. What the build does today
+
+`android-app/app/build.gradle.kts` reads four environment variables and is already wired to use them:
+
+| Variable | Used for |
+|---|---|
+| `ANDROID_RELEASE_STORE_FILE` | the keystore path |
+| `ANDROID_RELEASE_STORE_PASSWORD` | keystore password |
+| `ANDROID_RELEASE_KEY_ALIAS` | key alias |
+| `ANDROID_RELEASE_KEY_PASSWORD` | key password |
+
+With all four set, `release` is signed with that key. With any of them missing, the release variant falls back to
+the debug key and Gradle prints, on every build:
+
+```
+ANDROID_RELEASE_* is not set: the release variant is debug-signed and must not be distributed.
+```
+
+That is the honest failure mode — a build that says what it is — and it is why the debug APK on this workstation
+must not be handed to anyone. Current identity: `versionCode 2`, `versionName 0.2.0`.
+
+## 2. What signing needs, before any APK is produced for distribution
+
+1. **A keystore, generated by the owner, offline.** Not in this repository, not in a CI variable that a fork can
+   read, not on the workstation that builds debug APKs. Losing it means the app can never be updated under the same
+   identity, and there is no recovery.
+2. **The four variables present only for the release invocation**, e.g. a local `~/.gradle/gradle.properties`-style
+   file kept out of git, or an export in one shell. They must not be committed and must not be echoed into a log.
+3. **A versioning policy** before the first release build: `versionCode` monotonic per upload, `versionName` derived
+   from the same number the release log uses. Without it the second upload is refused by the store.
+4. **A fingerprint record** — the SHA-256 of the signing certificate — written into the release log, so a future
+   build can be proved to be the same app.
+5. **A decision on distribution** (own site vs store) and, if a store, the crash-reporting and privacy answers that
+   go with the listing. It is not a build setting.
+
+None of the five is done, because each needs the owner's key or the owner's decision. This is preparation, not a
+blocked step.
+
+## 3. The two functional gaps, and their state
+
+| Gap | Before | Now |
+|---|---|---|
+| The catalog was never read: no Android code called `/api/games/explore`, so the phone could not show what the website shows | one incidental reference to `explore` in the whole app | `GamesApi.explore()` reads `GET /api/games/explore` and `GamesCatalog.kt` parses it with the same refusals the website applies (a bad row is dropped, an unknown enum is not read as healthy, an `http://` or credential-bearing endpoint never becomes a link, and "rows arrived but none could be read" is an error rather than "no games") |
+| Locking the wallet left the Games session alive: `authLogout()` existed with zero call sites | token outlived the key it was issued for | `UltraVerseApp` ends the session on the lock transition — `endSessionOnLock()` drops the token in every branch, including when the service cannot be reached, and tells the service best-effort |
+
+Covered by 13 new JVM tests in `GamesCatalogTest` (empty vs unreadable catalog, owner-hosted launch rules, `http`
+and credential refusal, dropping bad rows, newest-first ordering, and "a declared ULTRA model is never shown as an
+enabled one"). Whole suite: **91 tests, 0 failures**; `assembleDebug` succeeds; `compileDebugAndroidTestKotlin`
+succeeds. The instrumented suite was **not executed** — the emulator was not started for this change.
+
+## 4. Still open on the phone, stated plainly
+
+* **Instrumented tests not run** for the new catalog section. The fake server in `FakeGamesServer` now answers
+  `/explore` with an empty catalog by default, so the screen is deterministic in tests, but that has not been
+  exercised on a device.
+* **A full sign-in round trip** (challenge → the wallet signs the 32 bytes → verify → session) has not been executed
+  against production from this workstation. The route is live and refuses an empty body (`400`), the preflight
+  answers `204` for the apex origin, and the orchestration exists (`GamesAuth.signIn`), but the signed exchange is
+  unproven.
+* **A real catalog row** has never been rendered on a device, because production publishes no games yet. The parser
+  is tested against the service's documented payload; the device path is not.
+* **No release APK**, no store listing, no distribution decision.
+* The 10/10 edge rate limit can surface as `429` mid-session; the app reports it as an unexpected answer rather than
+  retrying, which is honest but not friendly. Left as is — the threshold is the owner's decision.
+
+## 5. Order of operations when signing is approved
+
+1. Owner generates the keystore offline and records its fingerprint.
+2. Export the four variables in one shell; `./gradlew assembleRelease`.
+3. Verify the APK's signing certificate equals the recorded fingerprint before it leaves the machine.
+4. Install on a device and run the instrumented suite against it once.
+5. Only then a distribution channel, and only then a version bump for the next upload.
diff --git a/deploy/games-gate2/PHASE6-ACCEPTANCE-2026-12-10.md b/deploy/games-gate2/PHASE6-ACCEPTANCE-2026-12-10.md
new file mode 100644
index 0000000..a49ea0b
--- /dev/null
+++ b/deploy/games-gate2/PHASE6-ACCEPTANCE-2026-12-10.md
@@ -0,0 +1,133 @@
+# Deployment Gate 2 — Phase 6 acceptance record (2026-12-10)
+
+**Scope of this record: verification only.** No production change was executed: no write to
+`/etc/caddy/Caddyfile`, no service start/stop/restart, no restart of any unit, no Cloudflare change, no
+deployment, no commit, no push, no merge, no payment, no payout, no transaction, no APK release. Every
+production read was either an HTTP request any visitor could make or a read-only host query (`systemctl show`,
+`sha256sum`, `ls`, `stat`, and a copy of the state directory into `/tmp` which was deleted after reading).
+
+Three conventions, used the same way throughout:
+
+* **PASS** — an executed check whose evidence is written down here or in a named document.
+* **WARNING** — a real, recorded gap that does not by itself forbid LIVE, with what would close it.
+* **BLOCKER** — a real gap that forbids the LIVE verdict until it is resolved.
+
+Phases 0–5 are **not re-run**. Their evidence is cited, because re-running an executed gate produces a second
+result rather than a confirmation of the first.
+
+## 1. Phase status
+
+| Phase | State in this record | Evidence |
+|---|---|---|
+| 0 — Preparation | **PASS** | `GATE2-STATUS.md` Step 1; `WINDOW-EVIDENCE.md` |
+| 1 — Installation | **PASS** | `STEP2-EVIDENCE.md` (credentials, `games.env`, transient `check-config`); unit sha256 `4bd47749…0b779a` |
+| 2 — Routing | **PASS** | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` — `EXECUTED — PASS`, `27/27`, window `[10:00:00Z, 10:30:00Z)`, live `10:03:14Z` |
+| 3 — CORS | **PASS** | measured today, §3; origin decision recorded in `games.env` (apex since 2026-12-09) |
+| 4 — Edge / Caddy | **PASS** | live `/etc/caddy/Caddyfile` `eb4f4448…c725b6`, `5 698` B; `caddy` `active`, `MainPID 1328682`, `NRestarts 0` |
+| 5 — Enable | **PASS** | `STEP4B-ENABLE-EVIDENCE.md` — `ENABLE — PASS` 2026-12-03T14:30:53Z; unit now `active`+`enabled`, started `2026-12-09T19:42:28Z` |
+| 6 — Rollback / Acceptance | **PARTIAL — WARNING** (§4, §5) | rollback assets verified present and restorable today; the procedure has never been executed against this release |
+
+Phase 2's routing also includes the Records change executed separately on 2026-12-04:
+`RECORDS-ROUTING-EVIDENCE-V3.md`, `EXECUTED — PASS`, 14/14, file `eb4f4448…c725b6`, `5 698` B, `185` lines.
+
+## 2. Rate limit — 10/10 confirmed active, unchanged
+
+The rule was **not** touched. Measured from outside, 2026-12-10, against `https://api.ultranetwork.cc/api/games/*`:
+
+| Method | Sequence | Reading |
+|---|---|---|
+| `GET /api/games/status`, 12 in a burst | `200 200 200 200 429 429 429 429 429 429 429 429` | 4 accepted because earlier probes in the same window had already spent 5 of the 10 |
+| `GET`, isolation retry | `200 200 200 200 200 200 200 200 200 429 429 429` | exactly 10 accepted, then refused |
+| `POST /api/games/auth/challenge` (empty body), 12 in a burst | `400 400 400 429 …` | **POST counts in the same bucket**; `400` is the service refusing an empty body |
+| Recovery after refusal | first `200` after ~10–12 s | consistent with a 10-second window |
+
+State: **PASS — the rule is active, applies to GET and POST alike, and is unchanged.** The POST-only 60/60
+proposal was not applied and is not referenced anywhere as pending.
+
+**WARNING, accepted risk, not a defect of this phase:** ten requests per ten seconds is a ceiling an interactive
+session can reach. A Developer Portal walkthrough spends several requests per step, so a real user can see `429`
+inside a working minute. This is recorded, not changed, because the threshold is an owner decision.
+
+## 3. LIVE verification
+
+| Check | Result | Evidence |
+|---|---|---|
+| `https://ultranetwork.cc/games` | **PASS** | `200`, 21 747 B; rendered state verified in a browser: "NO GAMES ARE PUBLISHED YET — the catalog is connected and answering — it is simply empty" |
+| `https://ultranetwork.cc/games/developers` | **PASS** | `200`, 20 172 B, contract/registration copy present |
+| `https://ultranetwork.cc/docs/whitepaper` | **PASS** | `200`, 26 141 B |
+| `GET /api/games/status` | **PASS** | `200 {"accepting":true,"date":"2026-12-10",…}`, both games `pays:false` |
+| `GET /api/games/explore` | **PASS** | `200 {"economics":{"entry_payments_enabled":false,"rewards_enabled":false},"games":[],"success":true}` — the real state, not mock data |
+| `GET /api/games/explore/1` | **PASS** | `404` — an id that names no published game |
+| `GET /api/records/status` | **PASS** | `200`, records routing intact |
+| `GET /api/appchain/overview` | **PASS** | `200`, AppChains 1/2/3 |
+| CORS, approved origin `https://ultranetwork.cc` | **PASS** | `OPTIONS /api/games/auth/challenge` → `204`, `access-control-allow-origin: https://ultranetwork.cc` |
+| CORS, `https://dashboard.ultranetwork.cc` | **PASS** | `403`, no ACAO — refused, as decided on 2026-12-09 |
+| CORS, `https://evil.example` | **PASS** | `403`, no ACAO |
+| No mock data presented as real | **PASS** | empty catalog renders an explicit empty state; `explore` returns `games:[]` |
+| Service health | **PASS** | `ultranet-games` `active`/`running`, `NRestarts 0`, started `2026-12-09T19:42:28Z`; binary sha256 `a1525b54…b19364` |
+| Proxy health | **PASS** | `caddy active`, `MainPID 1328682`, `NRestarts 0` (unchanged across the checks) |
+| Payments / rewards / payouts off | **PASS** | `pays:false` for grid and chess; `entry_payments_enabled:false`, `rewards_enabled:false`; no payout, withdraw or transaction was issued |
+
+## 4. Caps — refusal is the accepted behaviour
+
+The existing result stands and was re-read: `STEP4B-STAGE3-RETRY4-EVIDENCE.md` §3, **27/27 requests, 0 failures**,
+`A10` `NOT TESTED` by design. The over-cap rows are refusals with no complete body delivered.
+
+One confirmation repeat today, issued on the host against Caddy itself (the same path Retry 4 used), `65 537` B
+to `/api/games/events`, twice:
+
+```
+attempt 1: 413, 123 B body
+attempt 2: 413, 123 B body
+```
+
+State: **PASS — accepted refusal.** Nothing was implemented, widened or "fixed". The record keeps the original
+characterisation, including that the status varies between `413` and `502` run to run and that `A6`'s chunked
+refusal names no layer.
+
+## 5. Rollback — assets verified, procedure never executed on this release
+
+What is present on the host today, read-only:
+
+| Asset | Value |
+|---|---|
+| Live binary | `/opt/ultranet-games/ultranet-games`, `19 151 320` B, sha256 `a1525b5439873d87…b19364`, dated `Dec 9 17:45` |
+| Rollback binary | `ultranet-games.bak-20261209T174228Z`, `19 117 336` B, dated `Dec 6 11:26` |
+| Database backup | `/var/backups/ultranet-games/games-20261209T174228Z.db`, `516 096` B, mode `0600` |
+| Backup restorability | opened from a copy in `/tmp`: **36 tables**, `integrity_check ok`, `wins 0`, `signed_events 0`, `balances 0`, `verifier_registry 0`, `platform_games 0` |
+| Rollback script | `/root/p1-rollback.sh` (2 978 B) and the repository copy `deploy/games-gate2/rollback.sh` |
+| Canonical Caddy copies | 11 files in `/root/gate2-backup`, nothing deleted |
+| Procedure | `ROLLBACK.md` §1 full, §2 partial (route only), §3 kill switch, §4 binary upgrade, §5 stuck unit |
+
+Two honest limits, both recorded rather than smoothed over:
+
+**WARNING — the procedure has never been run against this release.** `P1-CLOSEOUT.md` says it plainly: "No
+rollback log, because no rollback was executed. `ROLLBACK.md` and `rollback.sh` describe what it would do; neither
+has been run against this release." The only rollback ever executed was the proxy file on `2026-12-03T12:48:02Z`
+(`STEP4B-ROLLBACK-VERIFICATION.md`: 15 `VERIFIED`, 2 `MISSING`, 1 `INCONSISTENT`, all three then closed in the
+procedure). Closing this needs a rehearsal window, which is a production intervention and therefore an owner
+decision, not something this record can assert.
+
+**WARNING — the full-rollback source predates the current baseline.** `ROLLBACK.md` §1.3 makes
+`/root/gate2-backup/Caddyfile.<timestamp>` the only restore source, and the canonical baseline there is
+`Caddyfile.20261203T110339Z`, `3 214` B — the file *before* the games route and before the Records route. The
+live file today is `eb4f4448…c725b6`, `5 698` B. Restoring the recorded canonical copy would therefore also
+remove Records routing, which is more than a Games rollback should do. Closing this is one read-only copy of the
+current file into `/root/gate2-backup/Caddyfile.pre-<stamp>` before any future change — a write, so it is listed
+in §7 rather than performed.
+
+## 6. Exit criteria
+
+| Criterion | State |
+|---|---|
+| Binary installed and hashed on the host | met — `a1525b54…`, matches the build from `0501e20` |
+| Unit loaded, enabled, no restart loop | met — `active`, `enabled`, `NRestarts 0` |
+| Service answers on loopback and through the edge | met — `/api/games/status` `200` both paths |
+| Routing in force | met — live file `eb4f4448…`, games and records both routed |
+| CORS: approved origin allowed, others refused | met |
+| Rate limiting | met as decided — 10/10 active on GET and POST |
+| Caps refusal | met — accepted behaviour, 27/27 on record |
+| Database integrity | met — `integrity_check ok`, 36 tables |
+| Rollback documented and assets present | met |
+| Rollback rehearsed on this release | **not met** — WARNING |
+| Payments, rewards, payouts off | met |
diff --git a/deploy/games-gate2/PHASE6-CLOSURE-2026-12-10.md b/deploy/games-gate2/PHASE6-CLOSURE-2026-12-10.md
new file mode 100644
index 0000000..c85f105
--- /dev/null
+++ b/deploy/games-gate2/PHASE6-CLOSURE-2026-12-10.md
@@ -0,0 +1,113 @@
+# Deployment Gate 2 — closure record (2026-12-10)
+
+**Verdict: `GATE 2 — PASS`.** Two results, kept separate on purpose:
+
+| Result | State |
+|---|---|
+| Deployment Gate 2 — LIVE acceptance: phases 0–5 proven, LIVE checks green (§3) | **PASS** |
+| Rollback procedure executed against this release | **NOT TESTED — accepted limitation** (§4) |
+
+The PASS is a verdict on what was proven. It is **not** a claim that a rollback was rehearsed: none has been run
+against this release, and §4 records that as the closure's one accepted limit instead of counting it as a passed
+check. A reader who needs the rollback tested must treat that line as open, whatever the Gate 2 verdict says.
+
+This document **supersedes** `PHASE6-ACCEPTANCE-2026-12-10.md`, which stays in place unchanged. That record's
+`Phase 6 — PARTIAL — WARNING` remains an accurate description of the same fact — rollback assets verified, procedure
+never executed — and nothing here contradicts it. What the owner changed was the rollback **source**: the only
+canonical proxy backup predated the Records route, so the first of that record's two options was taken — refresh the
+canonical copy rather than rehearse a rollback. That single copy is the one production change recorded here.
+
+## 1. The change that closed Phase 6
+
+One write, inside the backup directory, with no effect on what the proxy serves:
+
+```bash
+STAMP=$(date -u +%Y%m%dT%H%M%SZ)
+sudo cp -p /etc/caddy/Caddyfile /root/gate2-backup/Caddyfile.pre-backuprefresh.${STAMP}
+```
+
+| | |
+|---|---|
+| Copy | `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z` |
+| SHA-256 | `eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6` — equal to the live file |
+| Owner / mode / size | `root:root`, `0644`, `5 698` B |
+| Inode | `10766` |
+| Live file after the copy | `eb4f4448…c725b6`, unchanged |
+| `caddy` `MainPID` | `1328682` before **and** after — no restart, no reload |
+| `caddy` `NRestarts` | `0` before and after |
+| Reload lines in the journal after the operation | **0** |
+| `ultranet-games` | `active`, `NRestarts 0` — untouched |
+
+No reload, no `daemon-reload`, no `restart`, no configuration edit, no Cloudflare change. The copy is what makes
+`ROLLBACK.md` §1.3 usable for **today's** baseline instead of reverting both the Games route and the Records route.
+
+## 2. Phase status at closure
+
+| Phase | State | Evidence |
+|---|---|---|
+| 0 — Preparation | **PASS** | `WINDOW-EVIDENCE.md` |
+| 1 — Installation | **PASS** | `STEP2-EVIDENCE.md`; unit sha256 `4bd47749…0b779a` |
+| 2 — Routing | **PASS** | `STEP4B-STAGE3-RETRY4-EVIDENCE.md` — `EXECUTED — PASS`, 27/27, live `2026-12-04T10:03:14Z`; Records `RECORDS-ROUTING-EVIDENCE-V3.md` — 14/14 |
+| 3 — CORS | **PASS** | measured 2026-12-10: apex `204` + `access-control-allow-origin`, dashboard and `evil.example` `403` with no header |
+| 4 — Edge / Caddy | **PASS** | live file `eb4f4448…c725b6`, `5 698` B; `caddy active`, `MainPID 1328682`, `NRestarts 0` |
+| 5 — Enable | **PASS** | `STEP4B-ENABLE-EVIDENCE.md` — `ENABLE — PASS`; unit `active`+`enabled` |
+| 6 — Rollback readiness: source and assets | **PASS** | canonical source refreshed (§1); assets verified present, readable and restorable (§4) |
+| 6 — Rollback execution | **NOT TESTED — accepted limit** | no rollback run against this release (§4); the superseded record's `PARTIAL — WARNING` describes this line |
+
+## 3. LIVE verification, unchanged since the acceptance record
+
+| Check | Result |
+|---|---|
+| `https://ultranetwork.cc/games` | `200`; renders the empty state honestly — "the catalog is connected and answering — it is simply empty" |
+| `https://ultranetwork.cc/games/developers` | `200` |
+| `GET /api/games/status` | `200`, `accepting:true`, grid and chess both `pays:false` |
+| `GET /api/games/explore` | `200`, `games:[]`, `entry_payments_enabled:false`, `rewards_enabled:false` — the real state, not mock data |
+| `GET /api/games/explore/1` | `404` — no published game with that id |
+| `GET /api/records/status`, `/api/appchain/overview` | `200`, `200` |
+| CORS | approved origin only |
+| Rate limit | 10 requests / 10 s, active on **GET and POST**, recovery ~10–12 s |
+| Caps | over-cap request refused (`413`, `123` B, measured twice on the host); accepted behaviour, `A10` still `NOT TESTED` by design |
+| Health | every unit `active`, `NRestarts 0`; `caddy` `MainPID` unchanged across every check |
+| Money | payments, rewards and payouts off; no transaction, no payout |
+
+Repeating a green test produces a second result rather than a confirmation of the first, so Phases 0–5 were cited,
+not re-run.
+
+## 4. Rollback readiness — verified; rollback execution — not tested
+
+| Asset | Value |
+|---|---|
+| Live binary | `19 151 320` B, sha256 `a1525b54…b19364` |
+| Rollback binary | `ultranet-games.bak-20261209T174228Z`, `19 117 336` B |
+| Database backup | `games-20261209T174228Z.db`, `516 096` B, `0600` — opened from a `/tmp` copy: 36 tables, `integrity ok`, every counted table at 0 rows |
+| Live database | `games.db` 4 096 B + WAL 1 437 912 B; read as a `/tmp` copy: 36 tables, `integrity ok` |
+| Proxy source | **`Caddyfile.pre-backuprefresh.20261210T110155Z`** (§1) |
+| Scripts | `/root/p1-rollback.sh`, `deploy/games-gate2/rollback.sh`; procedures `ROLLBACK.md` §1–§5 |
+
+**The one accepted limit, recorded rather than hidden:** no rollback has ever been executed against this release.
+The rehearsal that `ROLLBACK.md` would exercise is a stop/restore/start sequence, which needs its own window, and
+the owner closed Phase 6 by refreshing the backup source instead (decision of 2026-12-10). The assets above are
+verified present, readable and restorable; what is unproven is the execution.
+
+## 5. What this closure does not cover
+
+* Games registration and publication — the owner's own act, unchanged by this record.
+* Chess verifier submission and approval (`P3`) — not executed, and outside Gate 2.
+* Android readiness — a separate document, and not a Gate 2 phase.
+* Cloudflare: the 10/10 rule stays exactly as it is; the POST-only 60/60 proposal remains rejected.
+
+## 6. The amendment to `ROLLBACK.md`, applied with this record
+
+`ROLLBACK.md` now names the 2026-12-10 baseline wherever an operator would act on it, in the same branch as this
+record rather than in a follow-up:
+
+| Place | What it now says |
+|---|---|
+| §1.3 source | `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z`, `5 698` B, sha256 `eb4f4448…c725b6` |
+| §1.3 restore script | `CANONICAL=/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z` |
+| §2 hash check | expects `eb4f4448…c725b6` for the current baseline; the retired 2026-12-03 digest stays listed beside it |
+| Retired baseline | `Caddyfile.20261203T110339Z`, `3 214` B — still on disk, not restored from, not promoted to canon |
+
+The amendment is dated inside §1.3 rather than back-dated, and no earlier copy was deleted. Before it, an operator
+reading §1.3 literally would have restored `Caddyfile.20261203T110339Z` and lost Records routing along with the Games
+route — a wider rollback than §1 describes.
diff --git a/deploy/games-gate2/ROLLBACK.md b/deploy/games-gate2/ROLLBACK.md
index 16b49df..362aed9 100644
--- a/deploy/games-gate2/ROLLBACK.md
+++ b/deploy/games-gate2/ROLLBACK.md
@@ -43,9 +43,17 @@ exactly where they were.
 
 ### 1.3 Restore the proxy file
 
-**The source is the canonical copy and nothing else:** `/root/gate2-backup/Caddyfile.<the timestamp taken in
-INSTALL.md §6>`. The `/etc/caddy/Caddyfile.pre-<timestamp>` copy taken in the same step is a secondary
-convenience copy, not an equal authority — it is not restored from, and it is not promoted to canon.
+**The source is the canonical copy and nothing else:** `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z`
+(`5 698` B, sha256 `eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`), which is the baseline as of
+**2026-12-10**. It is the only copy that carries **both** routes: the Games handler and the Records handler added on
+2026-12-04. The `/etc/caddy/Caddyfile.pre-<timestamp>` copies are secondary convenience copies, not equal authority —
+they are not restored from, and they are not promoted to canon.
+
+**Why this line changed, dated rather than back-dated.** Until 2026-12-10 this paragraph named the 2026-12-03 baseline
+(`Caddyfile.20261203T110339Z`, `3 214` B, `52111a8c…7578bf`), which predates Records routing. Restoring it would have
+removed the Records handler along with the Games route — a wider rollback than §1 describes. The fresh copy was taken
+on 2026-12-10 under `PHASE6-CLOSURE-2026-12-10.md` §1: one `cp -p`, no reload, `caddy` `MainPID` unchanged before and
+after, no configuration edit. The earlier baseline copies stay where they are; nothing was deleted.
 
 **This restore step was realigned on 2026-12-03, and the alignment is dated rather than back-dated.** Until then this
 section prescribed `cp -a "$CANONICAL" /etc/caddy/Caddyfile` — a copy straight onto the live path. The rollback that
@@ -55,7 +63,7 @@ the mechanism that ran, matching `STEP4B-STAGE3-APPROVAL-REQUEST.md` §7.1. It d
 earlier difference, and it changes no recorded result.
 
 ```bash
-CANONICAL=/root/gate2-backup/Caddyfile.<timestamp>
+CANONICAL=/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z   # the 2026-12-10 baseline, §1.3
 LIVE=/etc/caddy/Caddyfile
 STAMP=$(date -u +%Y%m%dT%H%M%SZ)
 STAGED="/etc/caddy/.Caddyfile.rollback.${STAMP}.$$"
@@ -79,7 +87,8 @@ sudo sha256sum "$STAGED"                       # printed, not merely compared
 sudo stat -c '%U:%G %a %s' "$STAGED"           # root:root 644, same byte count as the canonical copy
 ```
 
-The hash must equal the canonical baseline — for the 2026-12-03 baseline that value is
+The hash must equal the canonical baseline — for the 2026-12-10 baseline that value is
+`eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`, and for the retired 2026-12-03 baseline it is
 `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` — and the values are echoed into the capture. A
 check whose result is never written down leaves nothing to review later
 (`STEP4B-ROLLBACK-VERIFICATION.md` row 2). **If the staged hash differs, delete the staged file and stop; nothing is
@@ -157,7 +166,7 @@ The restore is §1.3 with nothing done to the service: same canonical source, sa
 single reload. It is reproduced here so this section can be followed without reading the other one.
 
 ```bash
-CANONICAL=/root/gate2-backup/Caddyfile.<timestamp>
+CANONICAL=/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z   # the 2026-12-10 baseline, §1.3
 LIVE=/etc/caddy/Caddyfile
 STAGED="/etc/caddy/.Caddyfile.rollback.$(date -u +%Y%m%dT%H%M%SZ).$$"
 
diff --git a/deploy/games-gate2/TRANSFER.md b/deploy/games-gate2/TRANSFER.md
index 15cdeff..83bdf9d 100644
--- a/deploy/games-gate2/TRANSFER.md
+++ b/deploy/games-gate2/TRANSFER.md
@@ -51,7 +51,7 @@ in neither is listed as unresolved at the end rather than invented.
 | Configuration directory | `/etc/ultranet-games` and `/etc/ultranet-games/secrets`, `root:ultranet-games 0750` | `INSTALL.md` §3 |
 | Caddyfile | `/etc/caddy/Caddyfile` | Phase A, measured 2026-12-01 |
 | Caddyfile baseline hash | `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf` | Phase A, `WINDOW-EVIDENCE.md` row 4 |
-| **Canonical** rollback backup | `/root/gate2-backup/Caddyfile.<timestamp>` — the only source `ROLLBACK.md` restores from | `INSTALL.md` §6; `ROLLBACK.md` §1.3, §2 |
+| **Canonical** rollback backup | `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z` — the only source `ROLLBACK.md` restores from | `PHASE6-CLOSURE-2026-12-10.md` §1; `ROLLBACK.md` §1.3, §2 |
 | **Secondary** operational copy | `/etc/caddy/Caddyfile.pre-<timestamp>` — a convenience copy, **not** an equal authority | the host's existing `Caddyfile.pre-*` convention |
 
 **Correction 1 — the binary is not owned by the service user.** A draft of this transfer installed it with
@@ -68,9 +68,16 @@ pointing at a file that would not exist. The policy adopted here, and applied ac
 
 | Copy | Path | Authority |
 |---|---|---|
-| **Canonical** | `/root/gate2-backup/Caddyfile.<timestamp>` | **the authoritative rollback source**; `ROLLBACK.md` restores only from this |
+| **Canonical** | `/root/gate2-backup/Caddyfile.pre-backuprefresh.20261210T110155Z` | **the authoritative rollback source**; `ROLLBACK.md` restores only from this |
 | **Secondary** | `/etc/caddy/Caddyfile.pre-<timestamp>` | a convenience copy next to the file it copies. It is **not** an equal authority |
 
+**Which file that path resolves to changed on 2026-12-10.** The canonical copy is now
+`Caddyfile.pre-backuprefresh.20261210T110155Z` (`5 698` B, `eb4f4448…c725b6`) — the first one that carries both the
+Games route and the Records route added on 2026-12-04. Its predecessor, `Caddyfile.20261203T110339Z` (`3 214` B,
+`52111a8c…7578bf`, the hash still recorded in the row above as the Gate 2 starting point), stays on disk and is no
+longer restored from: restoring it would remove Records routing as well. `PHASE6-CLOSURE-2026-12-10.md` §1 records the
+copy and why it was taken; `ROLLBACK.md` §1.3 dates the change inside the procedure.
+
 Both are created from the same verified pre-change source, in the same step, and both must be byte-identical to
 it and to each other (`cmp`), hash-identical (`sha256sum`), and carry the same owner, group and mode as the
 source. If the canonical copy is missing, unreadable or fails its check, the rollback is **stopped for operator
````
<!-- END PR30 -->

## 3. PR #31 diff

<!-- BEGIN PR31 -->
````diff
diff --git a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/ChessScreenTest.kt b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/ChessScreenTest.kt
index 2a750df..2e9803d 100644
--- a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/ChessScreenTest.kt
+++ b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/ChessScreenTest.kt
@@ -1,46 +1,41 @@
 package cc.ultranet.ultraverse
 
-import androidx.compose.ui.test.junit4.createEmptyComposeRule
+import androidx.compose.ui.test.junit4.createComposeRule
 import androidx.compose.ui.test.onNodeWithContentDescription
 import androidx.compose.ui.test.onNodeWithTag
 import androidx.compose.ui.test.onNodeWithText
 import androidx.compose.ui.test.performClick
-import androidx.compose.ui.test.performScrollToIndex
-import androidx.test.core.app.ActivityScenario
 import androidx.test.ext.junit.runners.AndroidJUnit4
-import org.junit.After
+import cc.ultranet.ultraverse.ui.chess.ChessScreen
+import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
 import org.junit.Rule
 import org.junit.Test
 import org.junit.runner.RunWith
 
 /**
- * The game as a player meets it: the tile opens the board, the three modes are there, a move lands,
- * the computer answers, and New game clears the plate.
+ * The game as a player meets it: the board, the three modes, a move that lands, the computer answering, and
+ * New game clearing the plate.
+ *
+ * The screen is composed directly. It used to be reached through the Games directory, but that directory is
+ * now the published catalog and Ultra Chess is not published — so a test that walked through it would be
+ * asserting the catalogue, not the game. The game itself is unchanged and is what these tests are about.
  */
 @RunWith(AndroidJUnit4::class)
 class ChessScreenTest {
     @get:Rule
-    val compose = createEmptyComposeRule()
-
-    private var scenario: ActivityScenario<MainActivity>? = null
-
-    @After
-    fun close() = scenario?.close() ?: Unit
+    val compose = createComposeRule()
 
     private fun openChess() {
-        scenario = ActivityScenario.launch(MainActivity::class.java)
-        compose.waitUntil(30_000) { tagExists("ultraverse-home") }
-        // The Applications group is the last one, after the three payments/build groups.
-        compose.onNodeWithTag("ultraverse-home").performScrollToIndex(6)
-        // Ultra Chess now sits in the Games directory, one tap behind the Applications tile.
-        compose.onNodeWithContentDescription("Games. Supported path.", substring = true).performClick()
-        compose.waitUntil(15_000) { tagExists("games-entry-ultra-chess") }
-        compose.onNodeWithTag("games-entry-ultra-chess").performClick()
+        compose.setContent {
+            UltraVerseTheme(darkTheme = true) {
+                ChessScreen(onBack = {})
+            }
+        }
         compose.waitUntil(15_000) { tagExists("chess-board") }
     }
 
     @Test
-    fun tileOpensTheBoardWithAllThreeModes() {
+    fun theBoardOpensWithAllThreeModes() {
         openChess()
         compose.onNodeWithText("Ultra Chess").assertExists()
         compose.onNodeWithTag("chess-mode-Classic").assertExists()
diff --git a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/FakeGamesServer.kt b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/FakeGamesServer.kt
index c152a67..6bebe3d 100644
--- a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/FakeGamesServer.kt
+++ b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/FakeGamesServer.kt
@@ -27,9 +27,21 @@ class FakeGamesServer : AutoCloseable {
     private val server = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
     val requests = CopyOnWriteArrayList<Request>()
 
-    /** Status and JSON body for a request. Replace it mid-test to change the server's mind. */
+    /**
+     * Status and JSON body for a request. Replace it mid-test to change the server's mind.
+     *
+     * `/explore` answers an empty catalog out of the box, because the Games screen reads it on composition:
+     * a test that says nothing about the catalog then gets the honest "no games are published yet" state
+     * instead of a `no route` refusal it never asked for.
+     */
     @Volatile
-    var handler: (Request) -> Pair<Int, String> = { 404 to """{"success":false,"code":"not_found","message":"no route"}""" }
+    var handler: (Request) -> Pair<Int, String> = { request ->
+        if (request.method == "GET" && request.path.endsWith("/explore")) {
+            200 to emptyCatalog()
+        } else {
+            404 to """{"success":false,"code":"not_found","message":"no route"}"""
+        }
+    }
 
     val baseUrl: String get() = "http://127.0.0.1:${server.localPort}/api/games"
 
@@ -89,6 +101,15 @@ class FakeGamesServer : AutoCloseable {
 
     fun posts(path: String): List<Request> = requests.filter { it.method == "POST" && it.path.endsWith(path) }
 
+    /**
+     * Everything except the public catalog read.
+     *
+     * The Games directory asks `/explore` whenever it is on screen, wallet or not, so a test that asserts what
+     * the rewards card did or did not ask for is about the other requests. Filtering here keeps that assertion
+     * exact instead of weakening it to "at least one request happened".
+     */
+    fun requestsExceptCatalog(): List<Request> = requests.filterNot { it.path.endsWith("/explore") }
+
     override fun close() {
         server.close()
     }
@@ -130,5 +151,40 @@ class FakeGamesServer : AutoCloseable {
 
         fun refusal(code: String, message: String, extra: String = ""): String =
             """{"success":false,"code":"$code","message":"$message"$extra}"""
+
+        /** The catalog as the deployed service answers it today: connected, and empty. */
+        fun emptyCatalog(): String =
+            """{"success":true,"economics":{"entry_payments_enabled":false,"rewards_enabled":false},"games":[]}"""
+
+        /** One published row, in the shape `PublicGame` serialises to. */
+        fun row(
+            gameId: String = "0123456789abcdef0123456789abcdef",
+            name: String = "Signal Run",
+            hosting: String = "owner_hosted",
+            endpoint: String? = "https://games.example/signal",
+            status: String? = "healthy",
+            category: String = "puzzle",
+            tokenModel: String = "reward",
+            publishedAt: Long = 1_766_000_000,
+        ): String = buildString {
+            append("""{"game_id":"$gameId","chain_id":1,"name":"$name","description":"Route the signal",""")
+            append(""""category":"$category","hosting_model":"$hosting","token_model":"$tokenModel",""")
+            append(""""endpoint":${endpoint?.let { "\"$it\"" } ?: "null"},"results_verified":true,""")
+            append(""""published_at":$publishedAt,""")
+            append(""""endpoint_status":${status?.let { "\"$it\"" } ?: "null"},""")
+            append(""""endpoint_checked_at":1766000100,"endpoint_source":"probe"}""")
+        }
+
+        /** A catalog envelope holding exactly these rows — no more, no fewer. */
+        fun catalog(vararg rows: String): String =
+            """{"success":true,"economics":{"entry_payments_enabled":false,"rewards_enabled":false},""" +
+                """"games":[${rows.joinToString(",")}]}"""
+
+        /** A catalog of [count] published games, for the "however many the service lists" cases. */
+        fun catalogOf(count: Int): String = catalog(
+            *Array(count) { index ->
+                row(gameId = "%032x".format(index + 1), name = "Game ${index + 1}", publishedAt = 1_766_000_000L + index)
+            },
+        )
     }
 }
diff --git a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesCatalogScreenTest.kt b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesCatalogScreenTest.kt
new file mode 100644
index 0000000..ddcfaef
--- /dev/null
+++ b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesCatalogScreenTest.kt
@@ -0,0 +1,244 @@
+package cc.ultranet.ultraverse
+
+import androidx.compose.ui.test.assertIsEnabled
+import androidx.compose.ui.test.assertIsNotEnabled
+import androidx.compose.ui.test.junit4.createComposeRule
+import androidx.compose.ui.test.onNodeWithTag
+import androidx.compose.ui.test.onNodeWithText
+import androidx.compose.ui.test.onNodeWithContentDescription
+import androidx.compose.ui.test.performClick
+import androidx.test.ext.junit.runners.AndroidJUnit4
+import cc.ultranet.ultraverse.data.UltraNetGamesApi
+import cc.ultranet.ultraverse.ui.games.GamesScreen
+import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
+import org.junit.After
+import org.junit.Assert.assertEquals
+import org.junit.Before
+import org.junit.Rule
+import org.junit.Test
+import org.junit.runner.RunWith
+
+/**
+ * The Games directory against the catalog the service actually sends.
+ *
+ * The rule under test is the one thing this app may not decide for itself: which games exist. Every list
+ * below comes from the fake service, so a row that is not in the answer cannot appear, and the number of
+ * rows is never a number the app assumes. The states are kept apart on purpose — an empty marketplace, an
+ * unreachable service and an unreadable answer are three different things to tell a player, and only one of
+ * them means "no games".
+ */
+@RunWith(AndroidJUnit4::class)
+class GamesCatalogScreenTest {
+    @get:Rule
+    val compose = createComposeRule()
+
+    private lateinit var server: FakeGamesServer
+    private lateinit var api: UltraNetGamesApi
+
+    /** Every wait covers a real round trip on a software-rendered emulator. */
+    private val WAIT_MS = 20_000L
+
+    @Before
+    fun start() {
+        server = FakeGamesServer()
+        api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 3_000, readTimeoutMillis = 5_000)
+    }
+
+    @After
+    fun stop() = server.close()
+
+    private fun showDirectory() {
+        compose.setContent {
+            UltraVerseTheme(darkTheme = true) {
+                GamesScreen(onBack = {}, onOpen = {}, walletAddress = null, gamesApi = api)
+            }
+        }
+    }
+
+    private fun tagExists(tag: String): Boolean = runCatching {
+        compose.onNodeWithTag(tag).assertExists()
+        true
+    }.getOrDefault(false)
+
+    private fun textExists(text: String, substring: Boolean = false): Boolean = runCatching {
+        compose.onNodeWithText(text, substring = substring).assertExists()
+        true
+    }.getOrDefault(false)
+
+    private fun catalogReads(): Int = server.requests.count { it.path.endsWith("/explore") }
+
+    // --- A. published games are listed, exactly -----------------------------------------------
+
+    @Test
+    fun twoPublishedGamesAreListedAndOnlyThoseTwo() {
+        server.handler = { 200 to FakeGamesServer.catalogOf(2) }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { textExists("2 PUBLISHED") }
+        compose.onNodeWithText("Game 1").assertExists()
+        compose.onNodeWithText("Game 2").assertExists()
+        compose.onNodeWithText("Game 3").assertDoesNotExist()
+    }
+
+    @Test
+    fun fivePublishedGamesAreAllListed() {
+        server.handler = { 200 to FakeGamesServer.catalogOf(5) }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { textExists("5 PUBLISHED") }
+        for (index in 1..5) compose.onNodeWithText("Game $index").assertExists()
+        compose.onNodeWithText("Game 6").assertDoesNotExist()
+    }
+
+    // --- B. an empty catalog is an empty marketplace, not a failure ----------------------------
+
+    @Test
+    fun anEmptyCatalogSaysNoPublishedGamesAvailable() {
+        // The deployed service answers exactly this today: connected, and zero published games.
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { textExists("No published games available") || textExists("Games catalog unavailable") }
+        // This test is about the empty answer, so prove the service answered rather than failed.
+        compose.onNodeWithTag("games-catalog-empty").assertExists()
+        compose.onNodeWithTag("games-catalog-unavailable").assertDoesNotExist()
+        compose.onNodeWithText("0 PUBLISHED").assertExists()
+    }
+
+    // --- C. an unavailable catalog is never shown as an empty one ------------------------------
+
+    @Test
+    fun anUnreachableCatalogSaysUnavailableAndNeverEmpty() {
+        server.handler = { 503 to """{"success":false,"code":"unavailable","message":"maintenance"}""" }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-unavailable") }
+        compose.onNodeWithText("Games catalog unavailable").assertExists()
+        compose.onNodeWithText("No published games available").assertDoesNotExist()
+        compose.onNodeWithTag("games-catalog-retry").assertExists()
+    }
+
+    @Test
+    fun retryReadsTheCatalogAgainAndShowsWhatCameBack() {
+        server.handler = { 500 to "<html>no</html>" }
+        showDirectory()
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-unavailable") }
+        assertEquals("the catalog was read once", 1, catalogReads())
+
+        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(name = "Signal Run")) }
+        compose.onNodeWithTag("games-catalog-retry").performClick()
+
+        compose.waitUntil(WAIT_MS) { textExists("Signal Run") }
+        assertEquals("the retry is a second read, not a redraw", 2, catalogReads())
+        compose.onNodeWithTag("games-catalog-unavailable").assertDoesNotExist()
+    }
+
+    // --- wrong types are safe, and never become games -------------------------------------------
+
+    @Test
+    fun anAnswerWithWrongTypesIsUnavailableRatherThanEmpty() {
+        // Rows arrived; none of them can be read. Claiming "no games are published" from that would be a
+        // statement about the marketplace made out of bytes this app could not parse.
+        server.handler = {
+            200 to """{"success":true,"games":[{"game_id":123,"name":5},{"game_id":"${"a".repeat(32)}","name":null}]}"""
+        }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-unavailable") }
+        compose.onNodeWithText("No published games available").assertDoesNotExist()
+    }
+
+    @Test
+    fun oneUnreadableRowIsDroppedAndTheRestStand() {
+        server.handler = {
+            200 to FakeGamesServer.catalog(
+                FakeGamesServer.row(name = "Readable"),
+                """{"game_id":123,"name":"Numeric id"}""",
+                """{"game_id":"${"b".repeat(32)}"}""",
+            )
+        }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { textExists("Readable") }
+        compose.onNodeWithText("Numeric id").assertDoesNotExist()
+        compose.onNodeWithText("1 PUBLISHED").assertExists()
+    }
+
+    // --- what a row may do ------------------------------------------------------------------------
+
+    @Test
+    fun anOwnerHostedGameWhoseServerIsNotCheckedHasNoLaunch() {
+        // The defect this replaces: an unobserved server was read as "nothing says it is down" and the row
+        // opened the player's browser at an address the platform had never reached.
+        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(status = "unknown")) }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
+        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsNotEnabled()
+        compose.onNodeWithText("confirmed answering", substring = true).assertExists()
+    }
+
+    @Test
+    fun aCheckedAndAnsweringServerIsOffered() {
+        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(status = "healthy")) }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
+        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsEnabled()
+        compose.onNodeWithText("Not answering").assertDoesNotExist()
+    }
+
+    @Test
+    fun aServerThatIsDownSaysWhyAndIsNotOffered() {
+        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(status = "unavailable")) }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
+        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsNotEnabled()
+        compose.onNodeWithText("Not answering", substring = true).assertExists()
+    }
+
+    @Test
+    fun anUltraNetHostedGameSaysItDoesNotRunOnAndroidYet() {
+        server.handler = {
+            200 to FakeGamesServer.catalog(FakeGamesServer.row(hosting = "ultranet_hosted", endpoint = null))
+        }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
+        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsNotEnabled()
+        compose.onNodeWithText("Not available on Android yet", substring = true).assertExists()
+    }
+
+    // --- no hardcoded game list --------------------------------------------------------------------
+
+    @Test
+    fun theGamesThisAppCarriesAreNotListedWhileTheCatalogDoesNotPublishThem() {
+        showDirectory()
+        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-empty") }
+
+        // The directory used to open with these two, whether or not the platform had published them. A game
+        // the app happens to contain is not a game the catalog offers.
+        compose.onNodeWithTag("games-entry-ultra-chess").assertDoesNotExist()
+        compose.onNodeWithTag("games-entry-ultragrid").assertDoesNotExist()
+        compose.onNodeWithText("Ultra Chess").assertDoesNotExist()
+        compose.onNodeWithText("UltraGrid").assertDoesNotExist()
+    }
+
+    @Test
+    fun everyRowCarriesTheCatalogItsOwnDataAndNoMore() {
+        server.handler = {
+            200 to FakeGamesServer.catalog(
+                FakeGamesServer.row(name = "Signal Run", category = "puzzle", status = "healthy"),
+            )
+        }
+        showDirectory()
+
+        compose.waitUntil(WAIT_MS) { textExists("Signal Run") }
+        // Category, hosting, chain and the declared ULTRA model, in the same words the website uses.
+        compose.onNodeWithText("Puzzle", substring = true).assertExists()
+        compose.onNodeWithText("Owner-hosted", substring = true).assertExists()
+        compose.onNodeWithText("AppChain #1", substring = true).assertExists()
+        compose.onNodeWithText("ULTRA rewards declared — not enabled", substring = true).assertExists()
+        compose.onNodeWithContentDescription("Open", substring = true).assertDoesNotExist()
+    }
+}
diff --git a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesDirectoryTest.kt b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesDirectoryTest.kt
index 324de4f..3f2332f 100644
--- a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesDirectoryTest.kt
+++ b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesDirectoryTest.kt
@@ -13,7 +13,15 @@ import org.junit.Rule
 import org.junit.Test
 import org.junit.runner.RunWith
 
-/** The Games tile opens a directory holding both games, and Back from a game returns to it. */
+/**
+ * The Applications tile opens the Games directory, and the directory lists the catalog — not the games this
+ * app happens to carry.
+ *
+ * This runs against the deployed service (the app's own base URL, as every screen test does), so it does not
+ * assert how many games are published: that number is the owner's to change. What it does assert is the rule
+ * that does not depend on the number — no built-in game is ever offered as available just because the app
+ * contains it.
+ */
 @RunWith(AndroidJUnit4::class)
 class GamesDirectoryTest {
     @get:Rule
@@ -29,41 +37,42 @@ class GamesDirectoryTest {
         true
     }.getOrDefault(false)
 
+    private fun textExists(text: String, substring: Boolean = false): Boolean = runCatching {
+        compose.onNodeWithText(text, substring = substring).assertExists()
+        true
+    }.getOrDefault(false)
+
     private fun openDirectory() {
         scenario = ActivityScenario.launch(MainActivity::class.java)
         compose.waitUntil(30_000) { tagExists("ultraverse-home") }
         compose.onNodeWithTag("ultraverse-home").performScrollToIndex(6)
         compose.onNodeWithContentDescription("Games. Supported path.", substring = true).performClick()
-        compose.waitUntil(15_000) { tagExists("games-entry-ultra-chess") }
+        compose.waitUntil(30_000) { textExists("PUBLISHED", substring = true) }
     }
 
     @Test
-    fun theDirectoryListsUltraChessAndUltraGrid() {
+    fun theTileOpensTheDirectoryAndItStopsLoading() {
         openDirectory()
-        compose.onNodeWithTag("games-entry-ultra-chess").assertExists()
-        compose.onNodeWithTag("games-entry-ultragrid").assertExists()
-        compose.onNodeWithText("Ultra Chess").assertExists()
-        compose.onNodeWithText("UltraGrid").assertExists()
+        // Whichever the service answers, the screen leaves the loading state and says one of the three
+        // things a catalog can come to rather than sitting on a spinner.
+        compose.waitUntil(30_000) { !tagExists("games-catalog-loading") }
+        compose.onNodeWithTag("games-catalog-loading").assertDoesNotExist()
     }
 
     @Test
-    fun ultraChessStillOpensItsBoardAndBackReturnsToTheDirectory() {
+    fun anUnpublishedGameIsNotOfferedJustBecauseThisAppCarriesIt() {
         openDirectory()
-        compose.onNodeWithTag("games-entry-ultra-chess").performClick()
-        compose.waitUntil(15_000) { tagExists("chess-board") }
-        compose.onNodeWithContentDescription("Back").performClick()
-        compose.waitUntil(15_000) { tagExists("games-entry-ultragrid") }
+        compose.waitUntil(30_000) { !tagExists("games-catalog-loading") }
+
+        // Neither of the screens this build contains may appear as an available game while the catalog does
+        // not publish it. The app is not the source of truth about what exists.
+        compose.onNodeWithTag("games-entry-ultra-chess").assertDoesNotExist()
+        compose.onNodeWithTag("games-entry-ultragrid").assertDoesNotExist()
     }
 
     @Test
-    fun ultraGridOpensABoardEvenWithoutTheChainAndBackReturnsToTheDirectory() {
+    fun backFromTheDirectoryReturnsToTheApplicationsGroup() {
         openDirectory()
-        compose.onNodeWithTag("games-entry-ultragrid").performClick()
-        // Official or practice, a board appears: an unreadable ledger must never leave an empty screen.
-        compose.waitUntil(60_000) { tagExists("grid-board") }
-        compose.onNodeWithTag("grid-day").assertExists()
-        compose.onNodeWithContentDescription("Back").performClick()
-        compose.waitUntil(15_000) { tagExists("games-entry-ultra-chess") }
         compose.onNodeWithContentDescription("Back").performClick()
         compose.waitUntil(15_000) { tagExists("ultraverse-home") }
     }
diff --git a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesRewardsTest.kt b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesRewardsTest.kt
index 1e16228..13fb2b9 100644
--- a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesRewardsTest.kt
+++ b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesRewardsTest.kt
@@ -309,7 +309,7 @@ class GamesRewardsTest {
         compose.onNodeWithTag("rewards-withdraw").assertIsEnabled()
         // The disclaimer is always on screen: these are small test rewards, and chess is reported by the phone.
         compose.onNodeWithText("chess results are reported by your phone", substring = true).assertExists()
-        assertEquals("/api/games/wallet/$address", server.requests.first().path)
+        assertEquals("/api/games/wallet/$address", server.requestsExceptCatalog().first().path)
     }
 
     @Test
@@ -366,7 +366,10 @@ class GamesRewardsTest {
     fun withoutAWalletTheCardInvitesOneAndAsksTheServerNothing() {
         showGames(null)
         compose.waitUntil(5_000) { textExists("Create a wallet to collect rewards.") }
-        assertTrue(server.requests.isEmpty())
+        // The published catalog is a public read and is asked whether or not a wallet exists — that is what makes
+        // the Games directory useful before anyone signs in. What must not happen without a wallet is a wallet,
+        // session or result request: this asserts the card, not the whole screen.
+        assertTrue(server.requestsExceptCatalog().isEmpty())
     }
 
     @Test
diff --git a/android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesApi.kt b/android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesApi.kt
index d9a4058..8f98a22 100644
--- a/android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesApi.kt
+++ b/android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesApi.kt
@@ -180,6 +180,38 @@ internal class UltraNetGamesApi(
         return result
     }
 
+    /**
+     * The wallet was locked, so the session it authorised must stop being used.
+     *
+     * The token is dropped in every branch, including a failure: a bearer credential that outlives the key it
+     * was issued for is the one thing a lock exists to prevent. Telling the service is best-effort, because
+     * the token is never used again either way and expires on its own an hour after it was issued.
+     */
+    suspend fun endSessionOnLock() {
+        if (session.current() == null) {
+            session.clear()
+            return
+        }
+        authLogout()
+    }
+
+    /**
+     * The public catalog: `GET /api/games/explore`, the same read the website makes.
+     *
+     * Returned as [GamesResult] rather than thrown, because the three outcomes mean different things to a
+     * player: `Refused` is the service applying a rule, `Unavailable` is an outage or an answer this app
+     * cannot read, and only `Ok` with an empty list is an empty marketplace.
+     */
+    suspend fun explore(): GamesResult<CatalogSnapshot> =
+        when (val answer = call("GET", "/explore", null, ::parseCatalogEnvelope)) {
+            is GamesResult.Ok -> when (val read = answer.value) {
+                is CatalogRead.Readable -> GamesResult.Ok(read.snapshot)
+                is CatalogRead.Unreadable -> GamesResult.Unavailable(read.reason)
+            }
+            is GamesResult.Refused -> answer
+            is GamesResult.Unavailable -> answer
+        }
+
     /**
      * Declare a match, or accept one that is waiting for this player.
      *
diff --git a/android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesCatalog.kt b/android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesCatalog.kt
new file mode 100644
index 0000000..4317509
--- /dev/null
+++ b/android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesCatalog.kt
@@ -0,0 +1,279 @@
+package cc.ultranet.ultraverse.data
+
+import org.json.JSONArray
+import org.json.JSONObject
+import kotlin.math.floor
+
+/**
+ * The public Games catalog, read from the same service the website reads.
+ *
+ * One endpoint carries it — `GET /api/games/explore`, the published-and-active games — and the payload is
+ * the one `website/src/lib/games.ts` reads, so the phone and the site cannot drift into showing different
+ * catalogs. "Published" is not a decision this app makes: the service returns only games whose owner has
+ * published them, and a game with no `published_at` never appears here at all.
+ *
+ * The rule is copied on purpose: this layer **refuses to add anything**, and refuses to coerce. The
+ * website's reader is written in a language where `typeof` decides, so a field of the wrong JSON type is
+ * ignored rather than converted — `"name": 12345` is not the name "12345", `"chain_id": "3"` is not
+ * chain 3, and `"results_verified": "true"` is not a verified scheme. This reader applies the same
+ * strictness with `as?` instead of trusting `optString`/`optLong`, which would happily coerce all three.
+ * A row with no usable id or name is dropped rather than shown with a placeholder, an unrecognised enum is
+ * carried as unknown rather than guessed, and an absent deployment flag is read as false.
+ */
+internal enum class CatalogHosting { ULTRANET_HOSTED, OWNER_HOSTED, UNKNOWN }
+
+/** What the platform last observed about an owner-hosted endpoint. Unknown is the honest default. */
+internal enum class CatalogEndpointStatus { HEALTHY, UNAVAILABLE, TIMEOUT, INVALID_RESPONSE, UNKNOWN }
+
+internal data class CatalogGame(
+    val gameId: String,
+    val chainId: Long?,
+    val name: String,
+    val description: String,
+    val category: String,
+    val hosting: CatalogHosting,
+    /** `none`, `entry`, `reward`, `entry_and_reward`, or `unknown`. A declared model is not an enabled one. */
+    val tokenModel: String,
+    /** The owner's registered entry point. Only ever an `https` URL with no embedded credentials. */
+    val endpoint: String?,
+    val resultsVerified: Boolean,
+    val publishedAt: Long?,
+    val endpointStatus: CatalogEndpointStatus,
+    val endpointCheckedAt: Long?,
+    /** `probe`, `announcement`, or `unknown`: who made the observation above. */
+    val endpointSource: String,
+)
+
+/** The catalog plus the deployment's own ULTRA flags, which travel with the data rather than being assumed. */
+internal data class CatalogSnapshot(
+    val games: List<CatalogGame>,
+    val entryPaymentsEnabled: Boolean,
+    val rewardsEnabled: Boolean,
+)
+
+/** Why an answer could not be read. Kept as its own type so the screen can say what happened. */
+internal sealed interface CatalogRead {
+    data class Readable(val snapshot: CatalogSnapshot) : CatalogRead
+    data class Unreadable(val reason: String) : CatalogRead
+}
+
+/**
+ * What tapping a published game can do.
+ *
+ * [InApp] is a game this build carries a screen for; [External] is a game that runs on its owner's server;
+ * [NotOffered] carries the reason a row has no action, which is shown in place of a button rather than
+ * leaving a tap that does nothing.
+ */
+internal sealed interface LaunchVerdict {
+    data class InApp(val screen: String) : LaunchVerdict
+    data class External(val url: String) : LaunchVerdict
+    data class NotOffered(val reason: String) : LaunchVerdict
+}
+
+private val GAME_ID_PATTERN = Regex("^[0-9a-f]{32}$")
+
+/** The largest integer a JSON number can carry without losing precision — the web client's own ceiling. */
+private const val MAX_SAFE_INTEGER = 9_007_199_254_740_991.0
+
+private const val MAX_ENDPOINT_LENGTH = 300
+
+/**
+ * The raw value, or `null` when the key is absent or holds JSON `null`.
+ *
+ * Everything else below narrows the *type* rather than converting it. `optString` returns `"12345"` for
+ * the number 12345 and `optLong` returns 3 for the string "3"; both would let a malformed payload become a
+ * game the app then shows as real.
+ */
+private fun JSONObject.raw(name: String): Any? = if (has(name) && !isNull(name)) opt(name) else null
+
+private fun JSONObject.text(name: String): String? = raw(name) as? String
+
+private fun JSONObject.number(name: String): Long? {
+    val value = raw(name) as? Number ?: return null
+    val asDouble = value.toDouble()
+    if (asDouble.isNaN() || asDouble.isInfinite()) return null
+    if (asDouble < 0 || asDouble != floor(asDouble)) return null
+    if (asDouble > MAX_SAFE_INTEGER) return null
+    return value.toLong()
+}
+
+/** Only `true` is true: a string, a number or a missing key is not a verified result scheme. */
+private fun JSONObject.boolean(name: String): Boolean = raw(name) as? Boolean ?: false
+
+private fun hostingOf(value: String?): CatalogHosting = when (value) {
+    "ultranet_hosted" -> CatalogHosting.ULTRANET_HOSTED
+    "owner_hosted" -> CatalogHosting.OWNER_HOSTED
+    else -> CatalogHosting.UNKNOWN
+}
+
+private fun tokenModelOf(value: String?): String = when (value) {
+    "none", "entry", "reward", "entry_and_reward" -> value
+    else -> "unknown"
+}
+
+private fun endpointStatusOf(value: String?): CatalogEndpointStatus = when (value) {
+    "healthy" -> CatalogEndpointStatus.HEALTHY
+    "unavailable" -> CatalogEndpointStatus.UNAVAILABLE
+    "timeout" -> CatalogEndpointStatus.TIMEOUT
+    "invalid_response" -> CatalogEndpointStatus.INVALID_RESPONSE
+    else -> CatalogEndpointStatus.UNKNOWN
+}
+
+private fun endpointSourceOf(value: String?): String = when (value) {
+    "probe", "announcement" -> value
+    else -> "unknown"
+}
+
+/**
+ * The owner's URL, or `null` when it must not be offered.
+ *
+ * Only `https` survives, and only without embedded credentials: `https://user:pass@host` would put
+ * someone's password into an address bar this app opens. The same three refusals the web client makes.
+ */
+internal fun acceptedEndpoint(raw: String?): String? {
+    val trimmed = raw?.trim().orEmpty()
+    if (trimmed.isEmpty()) return null
+    if (trimmed.length > MAX_ENDPOINT_LENGTH) return null
+    val uri = runCatching { java.net.URI(trimmed) }.getOrNull() ?: return null
+    if (!uri.scheme.equals("https", ignoreCase = true)) return null
+    if (uri.host.isNullOrBlank()) return null
+    if (uri.userInfo != null) return null
+    return trimmed
+}
+
+internal fun parseGame(row: JSONObject): CatalogGame? {
+    val gameId = row.text("game_id")?.trim().orEmpty()
+    if (!GAME_ID_PATTERN.matches(gameId)) return null
+    val name = row.text("name")?.trim().orEmpty()
+    if (name.isEmpty()) return null
+    val hosting = hostingOf(row.text("hosting_model")?.trim())
+    return CatalogGame(
+        gameId = gameId,
+        chainId = row.number("chain_id"),
+        name = name,
+        description = row.text("description")?.trim().orEmpty(),
+        category = row.text("category")?.trim()?.takeIf { it.isNotEmpty() } ?: "other",
+        hosting = hosting,
+        tokenModel = tokenModelOf(row.text("token_model")?.trim()),
+        // The endpoint is only meaningful for a game somebody else hosts: on our own, it is an address the
+        // platform does not run, and offering it would send a player somewhere the catalog never claimed.
+        endpoint = if (hosting == CatalogHosting.OWNER_HOSTED) acceptedEndpoint(row.text("endpoint")) else null,
+        resultsVerified = row.boolean("results_verified"),
+        publishedAt = row.number("published_at"),
+        endpointStatus = endpointStatusOf(row.text("endpoint_status")?.trim()),
+        endpointCheckedAt = row.number("endpoint_checked_at"),
+        endpointSource = endpointSourceOf(row.text("endpoint_source")?.trim()),
+    )
+}
+
+/** Newest first, and a game with no `published_at` sorts last instead of jumping to the top. */
+internal fun sortedByNewest(games: List<CatalogGame>): List<CatalogGame> = games.sortedByDescending { it.publishedAt ?: -1L }
+
+/**
+ * The whole answer, read exactly once.
+ *
+ * `Unreadable` is returned for the two failures that must not be flattened into "no games": a body with no
+ * `games` array at all, and a body whose every row failed to read.
+ */
+internal fun parseCatalogEnvelope(payload: JSONObject): CatalogRead {
+    val rows = payload.raw("games") as? JSONArray
+        ?: return CatalogRead.Unreadable("The games service returned no catalog list")
+    val economics = payload.raw("economics") as? JSONObject
+    val parsed = ArrayList<CatalogGame>(rows.length())
+    for (index in 0 until rows.length()) {
+        (rows.opt(index) as? JSONObject)?.let { row -> parseGame(row)?.let(parsed::add) }
+    }
+    if (parsed.isEmpty() && rows.length() > 0) {
+        return CatalogRead.Unreadable("The games service returned a catalog this app cannot read")
+    }
+    return CatalogRead.Readable(
+        CatalogSnapshot(
+            games = sortedByNewest(parsed),
+            entryPaymentsEnabled = economics?.boolean("entry_payments_enabled") ?: false,
+            rewardsEnabled = economics?.boolean("rewards_enabled") ?: false,
+        ),
+    )
+}
+
+/** The closed category set the service accepts, with the same labels the website uses. */
+private val CATEGORY_LABELS = mapOf(
+    "action" to "Action",
+    "puzzle" to "Puzzle",
+    "board" to "Board",
+    "strategy" to "Strategy",
+    "sports" to "Sports",
+    "racing" to "Racing",
+    "card" to "Card",
+    "casual" to "Casual",
+    "other" to "Other",
+)
+
+internal fun categoryLabel(category: String): String = CATEGORY_LABELS[category] ?: "Other"
+
+internal fun hostingLabel(hosting: CatalogHosting): String = when (hosting) {
+    CatalogHosting.ULTRANET_HOSTED -> "UltraNet-hosted"
+    CatalogHosting.OWNER_HOSTED -> "Owner-hosted"
+    CatalogHosting.UNKNOWN -> "Hosting unavailable"
+}
+
+/** What a player is told about the owner's server, in the service's own vocabulary. */
+internal fun endpointStatusLabel(status: CatalogEndpointStatus): String = when (status) {
+    CatalogEndpointStatus.HEALTHY -> "Answering"
+    CatalogEndpointStatus.UNAVAILABLE -> "Not answering"
+    CatalogEndpointStatus.TIMEOUT -> "No answer in time"
+    CatalogEndpointStatus.INVALID_RESPONSE -> "Answered, but not to this protocol"
+    CatalogEndpointStatus.UNKNOWN -> "Not checked yet"
+}
+
+/**
+ * Whether a player may be sent to the owner's server, and to what.
+ *
+ * Only a server the platform has **confirmed answering** is opened. An unchecked or unrecognised status is
+ * not permission: it is the absence of an observation, and handing a player's browser to an address nobody
+ * has reached yet is how a catalog row becomes a dead end. The website can afford to be looser because it
+ * opens its own game page, which carries the same status and a way back; this app opens somebody else's
+ * server directly, so it asks for a confirmed answer first.
+ *
+ * [InApp] and [External] are the only two things a tap can do. Everything else returns the reason, so the
+ * row explains itself instead of carrying a button that cannot work.
+ */
+internal fun CatalogGame.launchVerdict(nativeScreens: Map<String, String>): LaunchVerdict {
+    nativeScreens[gameId]?.let { return LaunchVerdict.InApp(it) }
+    if (hosting != CatalogHosting.OWNER_HOSTED) {
+        // UltraNet-hosted, or a hosting model this app does not recognise: nothing on this device runs it,
+        // and there is no owner's address to hand off to.
+        return LaunchVerdict.NotOffered("Not available on Android yet")
+    }
+    val address = endpoint ?: return LaunchVerdict.NotOffered("The owner registered no usable address")
+    return when (endpointStatus) {
+        CatalogEndpointStatus.HEALTHY -> LaunchVerdict.External(address)
+        CatalogEndpointStatus.UNKNOWN ->
+            LaunchVerdict.NotOffered("Not checked yet: this app opens a server the platform has confirmed answering")
+        else -> LaunchVerdict.NotOffered(endpointStatusLabel(endpointStatus))
+    }
+}
+
+/**
+ * What the player is told about ULTRA, in the website's own words.
+ *
+ * A declared model is not an enabled one, and the combined model is the case where a single "off" would
+ * lie: `entry_and_reward` with payments enabled and rewards disabled is neither "on" nor "off", so each
+ * half is stated. The wording is copied from `website/src/lib/games.ts` so the two apps cannot describe
+ * the same deployment differently.
+ */
+internal fun tokenLabel(
+    tokenModel: String,
+    entryPaymentsEnabled: Boolean,
+    rewardsEnabled: Boolean,
+): String = when (tokenModel) {
+    "none" -> "Free to play"
+    "entry" -> if (entryPaymentsEnabled) "ULTRA entry payment" else "ULTRA entry declared — payments not enabled"
+    "reward" -> if (rewardsEnabled) "ULTRA rewards for verified wins" else "ULTRA rewards declared — not enabled"
+    "entry_and_reward" -> when {
+        entryPaymentsEnabled && rewardsEnabled -> "ULTRA entry + rewards"
+        entryPaymentsEnabled -> "ULTRA entry enabled — rewards not enabled"
+        rewardsEnabled -> "ULTRA entry declared — not enabled, rewards enabled"
+        else -> "ULTRA entry + rewards declared — not enabled"
+    }
+    else -> "ULTRA usage not reported"
+}
diff --git a/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/UltraVerseApp.kt b/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/UltraVerseApp.kt
index ec0a5ee..39a7f8d 100644
--- a/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/UltraVerseApp.kt
+++ b/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/UltraVerseApp.kt
@@ -58,7 +58,7 @@ import cc.ultranet.ultraverse.ui.chess.ChessScreen
 import cc.ultranet.ultraverse.data.UltraNetGamesApi
 import cc.ultranet.ultraverse.wallet.ScreenOffLock
 import cc.ultranet.ultraverse.ui.games.GamesSigner
-import cc.ultranet.ultraverse.ui.games.GameCatalog
+import cc.ultranet.ultraverse.ui.games.NativeGameScreens
 import cc.ultranet.ultraverse.ui.games.resignChessGame
 import cc.ultranet.ultraverse.ui.games.submitChessReward
 import cc.ultranet.ultraverse.ui.games.GamesScreen
@@ -169,6 +169,20 @@ internal fun UltraVerseApp(
         onDispose { ScreenOffLock.unregister(context.applicationContext, receiver) }
     }
 
+    // A locked wallet must not leave a games session behind it. The token was issued for the key that just
+    // went out of memory, and a bearer credential that outlives it can still write as this player — the same
+    // rule the website applies. The effect fires only on the transition, so a cold start with a locked wallet
+    // does not spend a request signing out of nothing.
+    var sawUnlockedWallet by remember { mutableStateOf(false) }
+    LaunchedEffect(controller.state.unlocked) {
+        if (controller.state.unlocked) {
+            sawUnlockedWallet = true
+        } else if (sawUnlockedWallet) {
+            sawUnlockedWallet = false
+            gamesApi.endSessionOnLock()
+        }
+    }
+
     // An unlocked session that is left alone locks itself. Backgrounding is already covered above;
     // what this bounds is how long a seed stays in memory on a device that was put down mid-screen.
     LaunchedEffect(controller.state.unlocked) {
@@ -395,8 +409,8 @@ internal fun UltraVerseApp(
                 onBack = { section = HomeSection.Apps },
                 onOpen = { gameId ->
                     when (gameId) {
-                        GameCatalog.CHESS_ID -> section = HomeSection.Chess
-                        GameCatalog.GRID_ID -> section = HomeSection.Grid
+                        NativeGameScreens.CHESS -> section = HomeSection.Chess
+                        NativeGameScreens.GRID -> section = HomeSection.Grid
                     }
                 },
                 modifier = Modifier.padding(scaffoldPadding),
diff --git a/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/games/GamesScreen.kt b/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/games/GamesScreen.kt
index 0cdca59..88d731d 100644
--- a/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/games/GamesScreen.kt
+++ b/android-app/app/src/main/java/cc/ultranet/ultraverse/ui/games/GamesScreen.kt
@@ -1,61 +1,86 @@
 package cc.ultranet.ultraverse.ui.games
 
+import android.content.Context
+import android.content.Intent
+import android.net.Uri
 import androidx.compose.foundation.background
 import androidx.compose.foundation.layout.Column
 import androidx.compose.foundation.layout.Spacer
 import androidx.compose.foundation.layout.fillMaxSize
+import androidx.compose.foundation.layout.fillMaxWidth
 import androidx.compose.foundation.layout.height
 import androidx.compose.foundation.layout.padding
 import androidx.compose.foundation.rememberScrollState
 import androidx.compose.foundation.verticalScroll
 import androidx.compose.material.icons.Icons
-import androidx.compose.material.icons.outlined.GridView
+import androidx.compose.material.icons.outlined.Public
 import androidx.compose.material.icons.outlined.SportsEsports
 import androidx.compose.material3.HorizontalDivider
+import androidx.compose.material3.LinearProgressIndicator
 import androidx.compose.material3.Text
+import androidx.compose.material3.TextButton
 import androidx.compose.runtime.Composable
+import androidx.compose.runtime.LaunchedEffect
+import androidx.compose.runtime.getValue
+import androidx.compose.runtime.mutableIntStateOf
+import androidx.compose.runtime.mutableStateOf
+import androidx.compose.runtime.remember
+import androidx.compose.runtime.setValue
 import androidx.compose.ui.Modifier
-import androidx.compose.ui.graphics.vector.ImageVector
+import androidx.compose.ui.platform.LocalContext
 import androidx.compose.ui.platform.testTag
 import androidx.compose.ui.unit.dp
 import androidx.compose.ui.unit.sp
+import cc.ultranet.ultraverse.data.CatalogGame
+import cc.ultranet.ultraverse.data.CatalogHosting
+import cc.ultranet.ultraverse.data.CatalogSnapshot
+import cc.ultranet.ultraverse.data.GamesResult
+import cc.ultranet.ultraverse.data.LaunchVerdict
 import cc.ultranet.ultraverse.data.UltraNetGamesApi
-import androidx.compose.runtime.remember
+import cc.ultranet.ultraverse.data.categoryLabel
+import cc.ultranet.ultraverse.data.hostingLabel
+import cc.ultranet.ultraverse.data.launchVerdict
+import cc.ultranet.ultraverse.data.tokenLabel
 import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
 import cc.ultranet.ultraverse.ui.tool.ToolActionRow
 import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
 import cc.ultranet.ultraverse.ui.tool.ToolTopBar
 
-/** One game in the directory. The id is the routing key the app shell switches on. */
-internal data class GameEntry(
-    val id: String,
-    val title: String,
-    val description: String,
-    val icon: ImageVector,
-)
+/**
+ * The screens this build carries, keyed by the local id the app shell switches on.
+ *
+ * [published] is the map from a catalog game id to the screen that runs it, and it is the only thing that
+ * makes the app claim it can run a published game. It is empty on purpose: no game is published today, and
+ * filling it from a *name* would be the hardcoded game list this directory no longer has — a name is a
+ * label, never an identity. When the owner publishes one of these games, its catalog id is recorded here
+ * and the row becomes playable without touching anything else.
+ */
+internal object NativeGameScreens {
+    const val CHESS = "ultra-chess"
+    const val GRID = "ultragrid"
 
-internal object GameCatalog {
-    const val CHESS_ID = "ultra-chess"
-    const val GRID_ID = "ultragrid"
+    val published: Map<String, String> = emptyMap()
+}
 
-    /** In the order they are listed. Each is a native screen inside this app; none opens a browser. */
-    val entries = listOf(
-        GameEntry(
-            id = CHESS_ID,
-            title = "Ultra Chess",
-            description = "Classic, Random and Anti-Chess against the computer",
-            icon = Icons.Outlined.SportsEsports,
-        ),
-        GameEntry(
-            id = GRID_ID,
-            title = "UltraGrid",
-            description = "A daily route-the-signal puzzle, tied to AppChain #1",
-            icon = Icons.Outlined.GridView,
-        ),
-    )
+/**
+ * What the catalog read came to. The same three states the website shows, kept apart for the same reason: a
+ * failed read rendered as "no games" would be a statement about the marketplace made out of an outage.
+ */
+private sealed interface CatalogState {
+    data object Loading : CatalogState
+    data class Live(val snapshot: CatalogSnapshot) : CatalogState
+    data class Unavailable(val message: String) : CatalogState
 }
 
-/** The Games directory: a list of the games the app carries, each one tap from playing. */
+/**
+ * The Games directory: the published catalog, and nothing else.
+ *
+ * The catalog is the web platform's, read from the service the website reads, so this list cannot contain a
+ * game the platform has not published and cannot omit one it has. What a row can do is decided by
+ * [LaunchVerdict]: a game this build carries a screen for opens inside the app, an owner-hosted game whose
+ * server the platform has *confirmed answering* opens on that server, and everything else says why it
+ * cannot be opened instead of pretending to be tappable.
+ */
 @Composable
 internal fun GamesScreen(
     onBack: () -> Unit,
@@ -64,7 +89,25 @@ internal fun GamesScreen(
     /** The address rewards are credited to; null when the phone has no wallet. */
     walletAddress: String? = null,
     gamesApi: UltraNetGamesApi = remember { UltraNetGamesApi() },
+    /** Catalog game id to the local screen that runs it. Empty until a published id is known. */
+    nativeScreens: Map<String, String> = NativeGameScreens.published,
 ) {
+    val context = LocalContext.current
+    var reload by remember { mutableIntStateOf(0) }
+    var catalog by remember { mutableStateOf<CatalogState>(CatalogState.Loading) }
+
+    // Re-read on every entry and on every retry, so a game published since the last visit appears and a
+    // withdrawn one disappears. Nothing is cached across visits: a stale row would present an unlisted game
+    // as still on offer.
+    LaunchedEffect(gamesApi, reload) {
+        catalog = CatalogState.Loading
+        catalog = when (val answer = gamesApi.explore()) {
+            is GamesResult.Ok -> CatalogState.Live(answer.value)
+            is GamesResult.Refused -> CatalogState.Unavailable(answer.message)
+            is GamesResult.Unavailable -> CatalogState.Unavailable(answer.message)
+        }
+    }
+
     Column(modifier = modifier.fillMaxSize().background(UltraVerseColors.background)) {
         ToolTopBar(title = "Games", subtitle = "Applications", onBack = onBack)
         Column(
@@ -79,26 +122,28 @@ internal fun GamesScreen(
                 modifier = Modifier.padding(horizontal = 16.dp),
             )
             Spacer(Modifier.height(16.dp))
-            ToolSectionLabel("${GameCatalog.entries.size} GAMES", modifier = Modifier.padding(horizontal = 16.dp))
+            ToolSectionLabel(
+                when (val state = catalog) {
+                    is CatalogState.Live -> "${state.snapshot.games.size} PUBLISHED"
+                    else -> "PUBLISHED GAMES"
+                },
+                modifier = Modifier.padding(horizontal = 16.dp),
+            )
             Spacer(Modifier.height(4.dp))
-            GameCatalog.entries.forEachIndexed { position, game ->
-                if (position > 0) {
-                    HorizontalDivider(
-                        color = UltraVerseColors.outline.copy(alpha = 0.4f),
-                        modifier = Modifier.padding(start = 52.dp),
-                    )
-                }
-                ToolActionRow(
-                    title = game.title,
-                    description = game.description,
-                    icon = game.icon,
-                    onClick = { onOpen(game.id) },
-                    modifier = Modifier.testTag("games-entry-${game.id}"),
+            when (val state = catalog) {
+                CatalogState.Loading -> CatalogLoading()
+                is CatalogState.Unavailable -> CatalogUnavailable(message = state.message, onRetry = { reload++ })
+                is CatalogState.Live -> CatalogList(
+                    snapshot = state.snapshot,
+                    nativeScreens = nativeScreens,
+                    onOpenNative = onOpen,
+                    onOpenEndpoint = { url -> openEndpoint(context, url) },
                 )
             }
             Spacer(Modifier.height(16.dp))
             Text(
-                text = "Every game here is a screen inside this app. Nothing opens a browser.",
+                text = "This is the same public catalog the website shows. A game appears here once its " +
+                    "owner has registered it against their AppChain and published it.",
                 modifier = Modifier.padding(horizontal = 16.dp),
                 color = UltraVerseColors.dim,
                 fontSize = 11.sp,
@@ -107,3 +152,120 @@ internal fun GamesScreen(
         }
     }
 }
+
+@Composable
+private fun CatalogLoading() {
+    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
+        LinearProgressIndicator(modifier = Modifier.fillMaxWidth().testTag("games-catalog-loading"))
+        Spacer(Modifier.height(8.dp))
+        Text(
+            text = "Reading the catalog from the games service…",
+            color = UltraVerseColors.dim,
+            fontSize = 11.sp,
+        )
+    }
+}
+
+@Composable
+private fun CatalogUnavailable(message: String, onRetry: () -> Unit) {
+    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
+        Text(
+            text = "Games catalog unavailable",
+            color = UltraVerseColors.ink,
+            fontSize = 13.sp,
+            modifier = Modifier.testTag("games-catalog-unavailable"),
+        )
+        Spacer(Modifier.height(4.dp))
+        Text(
+            text = "$message Nothing is listed while the service cannot be read, because a game withdrawn a " +
+                "minute ago would still look playable.",
+            color = UltraVerseColors.dim,
+            fontSize = 11.sp,
+            lineHeight = 16.sp,
+        )
+        // Deliberately not "Try again": the rewards card above carries that label for its own retry, and two
+        // identical buttons on one screen make the reader guess which one they pressed.
+        TextButton(onClick = onRetry, modifier = Modifier.testTag("games-catalog-retry")) {
+            Text("Read it again", fontSize = 12.sp)
+        }
+    }
+}
+
+@Composable
+private fun CatalogList(
+    snapshot: CatalogSnapshot,
+    nativeScreens: Map<String, String>,
+    onOpenNative: (String) -> Unit,
+    onOpenEndpoint: (String) -> Unit,
+) {
+    if (snapshot.games.isEmpty()) {
+        Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
+            Text(
+                text = "No published games available",
+                color = UltraVerseColors.ink,
+                fontSize = 13.sp,
+                modifier = Modifier.testTag("games-catalog-empty"),
+            )
+            Spacer(Modifier.height(4.dp))
+            Text(
+                text = "The catalog is connected and answering — it is simply empty. A game appears here " +
+                    "after its owner registers it against their AppChain and publishes it.",
+                color = UltraVerseColors.dim,
+                fontSize = 11.sp,
+                lineHeight = 16.sp,
+            )
+        }
+        return
+    }
+    snapshot.games.forEachIndexed { position, game ->
+        if (position > 0) {
+            HorizontalDivider(
+                color = UltraVerseColors.outline.copy(alpha = 0.4f),
+                modifier = Modifier.padding(start = 52.dp),
+            )
+        }
+        val verdict = game.launchVerdict(nativeScreens)
+        ToolActionRow(
+            title = game.name,
+            description = gameRowDescription(game, snapshot, verdict),
+            icon = if (game.hosting == CatalogHosting.OWNER_HOSTED) Icons.Outlined.Public else Icons.Outlined.SportsEsports,
+            onClick = {
+                when (verdict) {
+                    is LaunchVerdict.InApp -> onOpenNative(verdict.screen)
+                    is LaunchVerdict.External -> onOpenEndpoint(verdict.url)
+                    is LaunchVerdict.NotOffered -> Unit
+                }
+            },
+            enabled = verdict !is LaunchVerdict.NotOffered,
+            modifier = Modifier.testTag("games-catalog-row-${game.gameId}"),
+        )
+    }
+}
+
+/**
+ * One line, in the order a player decides by: what it is, where it runs, and what ULTRA does with it — then
+ * the one caveat that would stop them tapping. Nothing here is a metric the service does not return.
+ */
+private fun gameRowDescription(
+    game: CatalogGame,
+    snapshot: CatalogSnapshot,
+    verdict: LaunchVerdict,
+): String {
+    val parts = mutableListOf(categoryLabel(game.category), hostingLabel(game.hosting))
+    game.chainId?.let { parts.add("AppChain #$it") }
+    parts.add(
+        tokenLabel(
+            tokenModel = game.tokenModel,
+            entryPaymentsEnabled = snapshot.entryPaymentsEnabled,
+            rewardsEnabled = snapshot.rewardsEnabled,
+        ),
+    )
+    if (game.resultsVerified) parts.add("results verified")
+    if (verdict is LaunchVerdict.NotOffered) parts.add(verdict.reason)
+    return parts.joinToString(" · ")
+}
+
+private fun openEndpoint(context: Context, url: String) {
+    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
+    runCatching { context.startActivity(intent) }
+}
diff --git a/android-app/app/src/test/java/cc/ultranet/ultraverse/data/GamesCatalogTest.kt b/android-app/app/src/test/java/cc/ultranet/ultraverse/data/GamesCatalogTest.kt
new file mode 100644
index 0000000..4563b3c
--- /dev/null
+++ b/android-app/app/src/test/java/cc/ultranet/ultraverse/data/GamesCatalogTest.kt
@@ -0,0 +1,330 @@
+package cc.ultranet.ultraverse.data
+
+import org.json.JSONArray
+import org.json.JSONObject
+import org.junit.Assert.assertEquals
+import org.junit.Assert.assertFalse
+import org.junit.Assert.assertNull
+import org.junit.Assert.assertTrue
+import org.junit.Test
+
+/**
+ * The catalog reader, against the payload the service actually sends.
+ *
+ * Two things are being proved here. First, what the reader *refuses*: an empty catalog and an unreadable
+ * one are different answers, an unknown enum is not guessed into a healthy one, and a URL that is not
+ * `https`, or that carries credentials, never becomes a button. Second, that it refuses to **coerce**: the
+ * website's reader is written in a language where `typeof` decides, so a field of the wrong JSON type is
+ * ignored rather than converted, and this reader has to match it or the two apps will show different
+ * catalogs from the same bytes.
+ */
+class GamesCatalogTest {
+
+    private val idA = "0123456789abcdef0123456789abcdef"
+    private val idB = "fedcba9876543210fedcba9876543210"
+    private val idC = "aaaabbbbccccddddeeeeffff00001111"
+    private val idD = "11112222333344445555666677778888"
+    private val idE = "99998888777766665555444433332222"
+
+    private fun ownerHosted(
+        id: String = idA,
+        name: String = "Signal Run",
+        endpoint: String? = "https://games.example/signal",
+        status: String? = "healthy",
+        publishedAt: Long? = 1_766_000_000,
+        chainId: Long? = 1,
+    ): JSONObject = JSONObject()
+        .put("game_id", id)
+        .put("name", name)
+        .put("description", "Route the signal before the tide")
+        .put("category", "puzzle")
+        .put("hosting_model", "owner_hosted")
+        .put("token_model", "reward")
+        .put("results_verified", true)
+        .apply {
+            chainId?.let { put("chain_id", it) }
+            endpoint?.let { put("endpoint", it) }
+            status?.let { put("endpoint_status", it) }
+            publishedAt?.let { put("published_at", it) }
+        }
+
+    private fun envelope(vararg games: JSONObject): JSONObject = JSONObject()
+        .put("success", true)
+        .put("games", JSONArray().also { array -> games.forEach(array::put) })
+        .put("economics", JSONObject().put("entry_payments_enabled", false).put("rewards_enabled", false))
+
+    private fun readable(payload: JSONObject): CatalogSnapshot =
+        (parseCatalogEnvelope(payload) as CatalogRead.Readable).snapshot
+
+    private fun firstGame(payload: JSONObject): CatalogGame = readable(payload).games.single()
+
+    // --- the catalog is the server's, and this reader adds nothing ------------------------------
+
+    @Test
+    fun `an empty catalog is an empty marketplace, not a failure`() {
+        val read = parseCatalogEnvelope(envelope())
+        assertTrue(read is CatalogRead.Readable)
+        val snapshot = (read as CatalogRead.Readable).snapshot
+        assertTrue("no game may be invented to fill an empty catalog", snapshot.games.isEmpty())
+        assertFalse(snapshot.entryPaymentsEnabled)
+        assertFalse(snapshot.rewardsEnabled)
+    }
+
+    @Test
+    fun `exactly the published games the service returned are listed, and nothing else`() {
+        // The service returns published games only. Two rows in, two games out.
+        val two = readable(envelope(ownerHosted(id = idA, name = "Signal Run"), ownerHosted(id = idB, name = "Tide")))
+        assertEquals(listOf("Signal Run", "Tide").sorted(), two.games.map { it.name }.sorted())
+        assertEquals(2, two.games.size)
+
+        // Five in, five out: the list is whatever the catalog holds, not a size this app expects.
+        val five = readable(
+            envelope(
+                ownerHosted(id = idA, name = "A", publishedAt = 1),
+                ownerHosted(id = idB, name = "B", publishedAt = 2),
+                ownerHosted(id = idC, name = "C", publishedAt = 3),
+                ownerHosted(id = idD, name = "D", publishedAt = 4),
+                ownerHosted(id = idE, name = "E", publishedAt = 5),
+            ),
+        )
+        assertEquals(5, five.games.size)
+    }
+
+    @Test
+    fun `a game the catalog does not list is not listed here, whatever the app knows about it`() {
+        // Nothing about chess or grid exists in this reader: no name, no id, no fallback row. The only way
+        // a game appears is as a row the service sent, which is what makes "unpublished" mean "not shown".
+        val empty = readable(envelope())
+        assertTrue(empty.games.none { it.name.contains("Chess", ignoreCase = true) })
+        assertTrue(empty.games.none { it.name.contains("Grid", ignoreCase = true) })
+
+        val one = readable(envelope(ownerHosted(name = "Signal Run")))
+        assertEquals(listOf("Signal Run"), one.games.map { it.name })
+    }
+
+    // --- what a tap may do ------------------------------------------------------------------------
+
+    @Test
+    fun `a healthy owner-hosted server is the only owner-hosted address that opens`() {
+        val game = firstGame(envelope(ownerHosted(status = "healthy")))
+        val verdict = game.launchVerdict(NativeGameScreensForTest.none)
+        assertTrue(verdict is LaunchVerdict.External)
+        assertEquals("https://games.example/signal", (verdict as LaunchVerdict.External).url)
+    }
+
+    @Test
+    fun `a server nobody has checked is not permission to open it`() {
+        // The defect this replaces: an absent or unrecognised status was read as "nothing says it is down",
+        // and a tap handed the player's browser to an address the platform had never reached.
+        val unchecked = firstGame(envelope(ownerHosted(status = null)))
+        assertEquals(CatalogEndpointStatus.UNKNOWN, unchecked.endpointStatus)
+        val verdict = unchecked.launchVerdict(NativeGameScreensForTest.none)
+        assertTrue("an unchecked server must not be opened", verdict is LaunchVerdict.NotOffered)
+        assertTrue((verdict as LaunchVerdict.NotOffered).reason.contains("confirmed answering"))
+    }
+
+    @Test
+    fun `an unrecognised status is not read as healthy and is not opened`() {
+        val game = firstGame(envelope(ownerHosted(status = "something_new")))
+        assertEquals(CatalogEndpointStatus.UNKNOWN, game.endpointStatus)
+        assertEquals("Not checked yet", endpointStatusLabel(game.endpointStatus))
+        assertTrue(game.launchVerdict(NativeGameScreensForTest.none) is LaunchVerdict.NotOffered)
+    }
+
+    @Test
+    fun `a server known to be down says why and carries no action`() {
+        val game = firstGame(envelope(ownerHosted(status = "unavailable")))
+        val verdict = game.launchVerdict(NativeGameScreensForTest.none)
+        assertEquals(LaunchVerdict.NotOffered("Not answering"), verdict)
+    }
+
+    @Test
+    fun `an owner-hosted game whose address was refused is not offered`() {
+        val game = firstGame(envelope(ownerHosted(endpoint = "http://games.example/signal")))
+        assertNull("a plain http address is never kept", game.endpoint)
+        val verdict = game.launchVerdict(NativeGameScreensForTest.none)
+        assertEquals(LaunchVerdict.NotOffered("The owner registered no usable address"), verdict)
+    }
+
+    @Test
+    fun `an ultranet-hosted game is shown but says it does not run here`() {
+        val row = ownerHosted().put("hosting_model", "ultranet_hosted")
+        val game = firstGame(envelope(row))
+        assertEquals(CatalogHosting.ULTRANET_HOSTED, game.hosting)
+        // Its registered address is not a place this platform sends players: it hosts the game itself.
+        assertNull("an endpoint on our own game is not a link", game.endpoint)
+        assertEquals(
+            LaunchVerdict.NotOffered("Not available on Android yet"),
+            game.launchVerdict(NativeGameScreensForTest.none),
+        )
+    }
+
+    @Test
+    fun `a published game this build carries a screen for opens inside the app`() {
+        val game = firstGame(envelope(ownerHosted(status = null)))
+        val verdict = game.launchVerdict(mapOf(idA to "ultra-chess"))
+        assertEquals(LaunchVerdict.InApp("ultra-chess"), verdict)
+    }
+
+    // --- addresses ---------------------------------------------------------------------------------
+
+    @Test
+    fun `an endpoint carrying credentials is refused`() {
+        assertNull(acceptedEndpoint("https://user:secret@games.example/signal"))
+        assertEquals("https://games.example/signal", acceptedEndpoint("https://games.example/signal"))
+    }
+
+    @Test
+    fun `an endpoint that is not https, has no host, or is absurdly long is refused`() {
+        assertNull(acceptedEndpoint("http://games.example/signal"))
+        assertNull(acceptedEndpoint("javascript:alert(1)"))
+        assertNull(acceptedEndpoint("https://"))
+        assertNull(acceptedEndpoint("   "))
+        assertNull(acceptedEndpoint("https://games.example/" + "a".repeat(300)))
+    }
+
+    // --- rows that cannot be trusted are dropped ---------------------------------------------------
+
+    @Test
+    fun `a row without a usable id or name is dropped`() {
+        val badId = ownerHosted(id = "not-a-game-id")
+        val nameless = ownerHosted(id = idB).put("name", "   ")
+        val games = readable(envelope(ownerHosted(), badId, nameless)).games
+        assertEquals(1, games.size)
+        assertEquals(idA, games.single().gameId)
+    }
+
+    @Test
+    fun `rows arrived and none could be read is not an empty marketplace`() {
+        val read = parseCatalogEnvelope(envelope(ownerHosted(id = "nope"), ownerHosted(id = "also-nope")))
+        assertTrue(read is CatalogRead.Unreadable)
+    }
+
+    @Test
+    fun `an answer with no game list at all is unreadable`() {
+        assertTrue(parseCatalogEnvelope(JSONObject().put("success", true).put("economics", JSONObject())) is CatalogRead.Unreadable)
+        // `games` of the wrong type is not an empty catalog either.
+        assertTrue(parseCatalogEnvelope(JSONObject().put("games", "none")) is CatalogRead.Unreadable)
+        assertTrue(parseCatalogEnvelope(JSONObject().put("games", JSONObject())) is CatalogRead.Unreadable)
+    }
+
+    // --- types are checked, not coerced -----------------------------------------------------------
+
+    @Test
+    fun `a name or id that is not a string drops the row, it is not stringified`() {
+        val numericName = ownerHosted(id = idA).put("name", 12345)
+        val numericId = ownerHosted(id = idB).put("game_id", 98765)
+        val read = parseCatalogEnvelope(envelope(numericName, numericId, ownerHosted(id = idC, name = "Real")))
+        val games = (read as CatalogRead.Readable).snapshot.games
+        assertEquals("only the row with both strings survives", 1, games.size)
+        assertEquals("Real", games.single().name)
+    }
+
+    @Test
+    fun `a number that arrives as a string is not a number`() {
+        val game = firstGame(
+            envelope(
+                ownerHosted().put("chain_id", "3").put("published_at", "1766000000").put("endpoint_checked_at", "1"),
+            ),
+        )
+        assertNull("chain 3 is not the string 3", game.chainId)
+        assertNull("a published date is a number or it is unknown", game.publishedAt)
+        assertNull(game.endpointCheckedAt)
+    }
+
+    @Test
+    fun `a number that is negative, fractional or beyond exact range is refused`() {
+        assertNull(firstGame(envelope(ownerHosted().put("chain_id", -1))).chainId)
+        assertNull(firstGame(envelope(ownerHosted().put("chain_id", 1.5))).chainId)
+        assertNull(firstGame(envelope(ownerHosted().put("published_at", 9_007_199_254_740_992.0))).publishedAt)
+        assertEquals(3L, firstGame(envelope(ownerHosted().put("chain_id", 3))).chainId)
+    }
+
+    @Test
+    fun `a boolean that arrives as a string or a number is not true`() {
+        val stringly = firstGame(envelope(ownerHosted().put("results_verified", "true")))
+        assertFalse("a string is not a verdict the service made", stringly.resultsVerified)
+        val numeric = firstGame(envelope(ownerHosted(id = idB).put("results_verified", 1)))
+        assertFalse(numeric.resultsVerified)
+        val real = firstGame(envelope(ownerHosted(id = idC).put("results_verified", true)))
+        assertTrue(real.resultsVerified)
+    }
+
+    @Test
+    fun `a text field of the wrong type becomes its default, never its string form`() {
+        val game = firstGame(
+            envelope(ownerHosted().put("description", 42).put("category", 7).put("hosting_model", 1).put("token_model", true)),
+        )
+        assertEquals("", game.description)
+        assertEquals("other", game.category)
+        assertEquals(CatalogHosting.UNKNOWN, game.hosting)
+        assertEquals("unknown", game.tokenModel)
+    }
+
+    @Test
+    fun `economics flags are only read from booleans`() {
+        val stringly = readable(
+            envelope(ownerHosted()).put(
+                "economics",
+                JSONObject().put("entry_payments_enabled", "true").put("rewards_enabled", 1),
+            ),
+        )
+        assertFalse("a deployment does not enable payments by sending a string", stringly.entryPaymentsEnabled)
+        assertFalse(stringly.rewardsEnabled)
+
+        val noEconomics = readable(JSONObject().put("games", JSONArray()).put("economics", "false"))
+        assertFalse(noEconomics.entryPaymentsEnabled)
+        assertFalse(noEconomics.rewardsEnabled)
+    }
+
+    @Test
+    fun `a row that is not an object is dropped, not read as a game`() {
+        val payload = envelope(ownerHosted())
+        (payload.getJSONArray("games")).put("just-a-string")
+        assertEquals(1, readable(payload).games.size)
+    }
+
+    // --- order and wording -------------------------------------------------------------------------
+
+    @Test
+    fun `newest first, and a draft without a date does not jump to the top`() {
+        val older = ownerHosted(id = idA, name = "Older", publishedAt = 1_700_000_000)
+        val newer = ownerHosted(id = idB, name = "Newer", publishedAt = 1_800_000_000)
+        val undated = ownerHosted(id = idC, name = "Undated", publishedAt = null)
+        val games = readable(envelope(older, undated, newer)).games
+        assertEquals(listOf("Newer", "Older", "Undated"), games.map { it.name })
+    }
+
+    @Test
+    fun `the combined ULTRA model states each half instead of one flat off`() {
+        // A single "off" would be false whenever one half is on, which is the case this wording exists for.
+        assertEquals("ULTRA entry + rewards", tokenLabel("entry_and_reward", entryPaymentsEnabled = true, rewardsEnabled = true))
+        assertEquals(
+            "ULTRA entry enabled — rewards not enabled",
+            tokenLabel("entry_and_reward", entryPaymentsEnabled = true, rewardsEnabled = false),
+        )
+        assertEquals(
+            "ULTRA entry declared — not enabled, rewards enabled",
+            tokenLabel("entry_and_reward", entryPaymentsEnabled = false, rewardsEnabled = true),
+        )
+        assertEquals(
+            "ULTRA entry + rewards declared — not enabled",
+            tokenLabel("entry_and_reward", entryPaymentsEnabled = false, rewardsEnabled = false),
+        )
+    }
+
+    @Test
+    fun `a declared ULTRA model is never shown as an enabled one`() {
+        assertEquals("ULTRA rewards declared — not enabled", tokenLabel("reward", false, false))
+        assertEquals("ULTRA rewards for verified wins", tokenLabel("reward", false, true))
+        assertEquals("ULTRA entry declared — payments not enabled", tokenLabel("entry", false, false))
+        assertEquals("ULTRA entry payment", tokenLabel("entry", true, false))
+        assertEquals("Free to play", tokenLabel("none", false, false))
+        assertEquals("ULTRA usage not reported", tokenLabel("unknown", true, true))
+    }
+}
+
+/** The shipped native map is empty; tests pass their own so the rule can be exercised both ways. */
+private object NativeGameScreensForTest {
+    val none: Map<String, String> = emptyMap()
+}
````
<!-- END PR31 -->

## 4. Check that this copy is the original

Recompute each branch's diff and compare with the digest in §0:

```bash
# in the PR #30 worktree
git diff origin/main...HEAD | sha256sum          # the §0 digest for PR #30
# in the PR #31 worktree
git diff origin/main...HEAD | sha256sum          # the §0 digest for PR #31
```

Or extract a section from this file without checking anything out:

```bash
awk '/^<!-- BEGIN PR30 -->$/{f=1;next} /^<!-- END PR30 -->$/{f=0} f' REVIEW-DIFFS-2026-12-10.md \
  | sed '1d;$d' | sha256sum                      # equals the PR #30 digest in §0
awk '/^<!-- BEGIN PR31 -->$/{f=1;next} /^<!-- END PR31 -->$/{f=0} f' REVIEW-DIFFS-2026-12-10.md \
  | sed '1d;$d' | sha256sum                      # equals the PR #31 digest in §0
```

`sed '1d;$d'` drops the two fence lines that wrap the diff; everything between them is the diff.

## 5. Where to look first

**PR #30 — the two corrections and what stays open.** `PHASE6-CLOSURE-2026-12-10.md` opens with two results kept
apart: Gate 2 LIVE acceptance `PASS`, rollback execution `NOT TESTED` as an accepted limitation. Phase 6 is split into
`Rollback readiness: source and assets` **PASS** and `Rollback execution` **NOT TESTED — accepted limit**, and the
superseded `PHASE6-ACCEPTANCE-2026-12-10.md` stays byte-identical with its `PARTIAL — WARNING`, which the closure
names as accurate for that same line. The readiness row's words are "verified present, readable and restorable" about
the **assets** — §4 of the closure says in the same document that no restore has been executed, so the row is not a
claim that one was. `release-signing-procedure.md` §4 now says what `apksigner verify` proves and does not, and
replaces the false second check with a mechanical comparison against the fingerprint recorded before the build.

**PR #31 — the parser, the verdict, then the session.** `data/GamesCatalog.kt` is where the decisions are: types are
narrowed rather than coerced, a row without a string id or name is dropped, rows that all fail to read are an
unreadable answer, and `launchVerdict()` opens only a server whose status is `healthy`. `ui/games/GamesScreen.kt` has
no game list at all — the rows are the catalog — and `ui/UltraVerseApp.kt` is unchanged except for the two native
screen ids it switches on. `GamesApi.endSessionOnLock()` drops the token in every branch, called from the
unlocked-to-locked transition only.

## 6. Line index

Line numbers below are in this file.

| File | Starts at line |
|---|---|
| `android-app/docs/release-signing-procedure.md` | 77 |
| `deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md` | 221 |
| `deploy/games-gate2/PHASE6-ACCEPTANCE-2026-12-10.md` | 305 |
| `deploy/games-gate2/PHASE6-CLOSURE-2026-12-10.md` | 444 |
| `deploy/games-gate2/ROLLBACK.md` | 563 |
| `deploy/games-gate2/TRANSFER.md` | 616 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/ChessScreenTest.kt` | 654 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/FakeGamesServer.kt` | 721 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesCatalogScreenTest.kt` | 806 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesDirectoryTest.kt` | 1056 |
| `android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesRewardsTest.kt` | 1138 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesApi.kt` | 1163 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/data/GamesCatalog.kt` | 1206 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/ui/UltraVerseApp.kt` | 1491 |
| `android-app/app/src/main/java/cc/ultranet/ultraverse/ui/games/GamesScreen.kt` | 1536 |
| `android-app/app/src/test/java/cc/ultranet/ultraverse/data/GamesCatalogTest.kt` | 1847 |

| **PR #30 diff begins** | 75 |
| **PR #31 diff begins** | 652 |
