# Changes after the review — 2026-12-10

The two corrections the review asked for, and nothing else. `REVIEW-DIFFS-2026-12-10.md` is **not** regenerated and
still describes the heads it was built from (`1da472f` and `bd7eba8`); this file carries only the delta on top of
them, so a copy already checked against those digests stays valid.

| | PR #30 | PR #31 |
|---|---|---|
| Head before | `1da472f` | `bd7eba8` |
| Head now | **`6404139`** | **`75338a3`** |
| Delta lines | 25 | 89 |
| Delta SHA-256 | `8fc54709aabff590db68cda0dbff290fd50ca4d4a71f89878f6a8e9d2a6573f3` | `63ff32ed9c080a428179fe1dc333c9582b050133f06fb116387b2fe0c094a614` |

Commands: `git diff 1da472f..6404139` in the PR #30 worktree, `git diff bd7eba8..75338a3` in the PR #31 worktree.
The paths and commands are the only ones used; nothing was retyped.

## 1. PR #30 — the stale Android readiness figures

`ANDROID-RELEASE-READINESS-2026-12-10.md` said `91 tests` and `the instrumented suite was not executed`. Both were
true when written and neither is now. The original sentences stay; a dated note beneath them names the later run
(103 JVM tests, 33 of 33 classes, 191 tests), says which lines it supersedes, and points at the raw output. §4's
first bullet carries the same marker.

````diff
diff --git a/deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md b/deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md
index 07b312f..de7ab9b 100644
--- a/deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md
+++ b/deploy/games-gate2/ANDROID-RELEASE-READINESS-2026-12-10.md
@@ -54,11 +54,19 @@ and credential refusal, dropping bad rows, newest-first ordering, and "a declare
 enabled one"). Whole suite: **91 tests, 0 failures**; `assembleDebug` succeeds; `compileDebugAndroidTestKotlin`
 succeeds. The instrumented suite was **not executed** — the emulator was not started for this change.
 
+> **Superseded later the same day (14:01 UTC).** The instrumented suite was executed after this record was written:
+> **33 of 33 classes, 191 tests, all passing** — and the JVM suite stood at **103 tests, not 91**, because twelve
+> were added to `GamesCatalogTest` when the reader's type handling was tightened. The paragraph above and the first
+> bullet of §4 describe the state *before* that run; they are kept as the historical record rather than rewritten,
+> and are not to be read as the current state. The raw output — 13 JUnit XML reports, `summary.txt`, one `am
+> instrument` log per class, and a SHA-256 manifest — is in the review pack for 2026-12-10. Nothing else in this
+> record moved: no release APK was built, no keystore exists, and the signing steps still wait on the owner.
+
 ## 4. Still open on the phone, stated plainly
 
 * **Instrumented tests not run** for the new catalog section. The fake server in `FakeGamesServer` now answers
   `/explore` with an empty catalog by default, so the screen is deterministic in tests, but that has not been
-  exercised on a device.
+  exercised on a device. *(Closed later the same day — see the note in §3: 33 of 33 classes, 191 tests.)*
 * **A full sign-in round trip** (challenge → the wallet signs the 32 bytes → verify → session) has not been executed
   against production from this workstation. The route is live and refuses an empty body (`400`), the preflight
   answers `204` for the apex origin, and the orchestration exists (`GamesAuth.signIn`), but the signed exchange is
````

## 2. PR #31 — the targeted regression test for the lock

One new file. It proves the branch the review named: the token is dropped when the service cannot be reached, when
the answer is unusable, and no request is spent when a locked wallet had no session.

````diff
diff --git a/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesSessionLockTest.kt b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesSessionLockTest.kt
new file mode 100644
index 0000000..01e1697
--- /dev/null
+++ b/android-app/app/src/androidTest/java/cc/ultranet/ultraverse/GamesSessionLockTest.kt
@@ -0,0 +1,83 @@
+package cc.ultranet.ultraverse
+
+import androidx.test.ext.junit.runners.AndroidJUnit4
+import cc.ultranet.ultraverse.data.UltraNetGamesApi
+import kotlinx.coroutines.runBlocking
+import org.junit.Assert.assertEquals
+import org.junit.Assert.assertNotNull
+import org.junit.Assert.assertNull
+import org.junit.Assert.assertTrue
+import org.junit.Test
+import org.junit.runner.RunWith
+
+/**
+ * The lock ends the Games session, and it ends it **locally** whatever the service says.
+ *
+ * `endSessionOnLock()` exists because a bearer token that outlives the key it was issued for is the one thing
+ * a lock is supposed to prevent. Telling the service is best-effort: the token is never used again either way,
+ * so a service that cannot be reached must not be able to keep it alive. That branch is what these tests prove
+ * — the token is dropped when nothing answers, when the answer is unusable, and no request is spent at all when
+ * a locked wallet had no session to begin with.
+ *
+ * The other branches are already covered elsewhere: `GamesRewardsTest` proves a refused or expired token is
+ * dropped on the next call, and `ScreenOffLockTest` / `LockedWalletSubmissionTest` prove the screen lock and the
+ * locked-wallet submission paths. This class is the one gap those left.
+ */
+@RunWith(AndroidJUnit4::class)
+class GamesSessionLockTest {
+
+    private val token = "token-from-the-service"
+
+    private fun expiry(): Long = System.currentTimeMillis() / 1000 + 600
+
+    /** Nothing listens on loopback port 1, so the logout cannot succeed. The token must go anyway. */
+    @Test
+    fun lockingWithAnUnreachableServerStillDropsTheToken() = runBlocking {
+        val api = UltraNetGamesApi(
+            baseUrl = "http://127.0.0.1:1/api/games",
+            connectTimeoutMillis = 2_000,
+            readTimeoutMillis = 2_000,
+        )
+        api.session.adopt(token, expiry())
+        assertNotNull("the session starts with a token", api.session.current())
+
+        api.endSessionOnLock()
+
+        assertNull("a token must not outlive the key it was issued for", api.session.current())
+    }
+
+    /** A server that answers something unusable is still an answer, and still not a reason to keep the token. */
+    @Test
+    fun aServerThatCannotAnswerTheLogoutStillLosesTheToken() = runBlocking {
+        val server = FakeGamesServer()
+        try {
+            server.handler = { 500 to "<html>no</html>" }
+            val api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 2_000, readTimeoutMillis = 2_000)
+            api.session.adopt(token, expiry())
+
+            api.endSessionOnLock()
+
+            assertNull("the token is dropped even when the service refuses", api.session.current())
+            val attempt = server.posts("/auth/logout").single()
+            assertEquals("the service is told, best effort", token, attempt.header("X-Wallet-Session"))
+        } finally {
+            server.close()
+        }
+    }
+
+    /** A cold start with a locked wallet has nothing to end, and must not spend a request finding that out. */
+    @Test
+    fun aLockedWalletWithNoSessionSpendsNoRequest() = runBlocking {
+        val server = FakeGamesServer()
+        try {
+            val api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 2_000, readTimeoutMillis = 2_000)
+
+            api.endSessionOnLock()
+
+            assertNull(api.session.current())
+            assertTrue("no session means nothing to tell the service", server.requests.isEmpty())
+        } finally {
+            server.close()
+        }
+    }
+}
````

## 3. The evidence for that run

`test-evidence-addendum-2026-12-10/` — the raw log, the single-class summary, and a SHA-256 manifest. The earlier
pack (`test-evidence-2026-12-10/`) is untouched and still describes `bd7eba8`.

## 4. Check this file

```bash
# PR #30 worktree
git diff 1da472f..6404139 | sha256sum     # the PR #30 delta digest above
# PR #31 worktree
git diff bd7eba8..75338a3 | sha256sum     # the PR #31 delta digest above
```
