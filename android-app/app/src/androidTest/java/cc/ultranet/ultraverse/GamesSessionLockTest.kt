package cc.ultranet.ultraverse

import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The lock ends the Games session, and it ends it **locally** whatever the service says.
 *
 * `endSessionOnLock()` exists because a bearer token that outlives the key it was issued for is the one thing
 * a lock is supposed to prevent. Telling the service is best-effort: the token is never used again either way,
 * so a service that cannot be reached must not be able to keep it alive. That branch is what these tests prove
 * — the token is dropped when nothing answers, when the answer is unusable, and no request is spent at all when
 * a locked wallet had no session to begin with.
 *
 * The other branches are already covered elsewhere: `GamesRewardsTest` proves a refused or expired token is
 * dropped on the next call, and `ScreenOffLockTest` / `LockedWalletSubmissionTest` prove the screen lock and the
 * locked-wallet submission paths. This class is the one gap those left.
 */
@RunWith(AndroidJUnit4::class)
class GamesSessionLockTest {

    private val token = "token-from-the-service"

    private fun expiry(): Long = System.currentTimeMillis() / 1000 + 600

    /** Nothing listens on loopback port 1, so the logout cannot succeed. The token must go anyway. */
    @Test
    fun lockingWithAnUnreachableServerStillDropsTheToken() = runBlocking {
        val api = UltraNetGamesApi(
            baseUrl = "http://127.0.0.1:1/api/games",
            connectTimeoutMillis = 2_000,
            readTimeoutMillis = 2_000,
        )
        api.session.adopt(token, expiry())
        assertNotNull("the session starts with a token", api.session.current())

        api.endSessionOnLock()

        assertNull("a token must not outlive the key it was issued for", api.session.current())
    }

    /** A server that answers something unusable is still an answer, and still not a reason to keep the token. */
    @Test
    fun aServerThatCannotAnswerTheLogoutStillLosesTheToken() = runBlocking {
        val server = FakeGamesServer()
        try {
            server.handler = { 500 to "<html>no</html>" }
            val api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 2_000, readTimeoutMillis = 2_000)
            api.session.adopt(token, expiry())

            api.endSessionOnLock()

            assertNull("the token is dropped even when the service refuses", api.session.current())
            val attempt = server.posts("/auth/logout").single()
            assertEquals("the service is told, best effort", token, attempt.header("X-Wallet-Session"))
        } finally {
            server.close()
        }
    }

    /** A cold start with a locked wallet has nothing to end, and must not spend a request finding that out. */
    @Test
    fun aLockedWalletWithNoSessionSpendsNoRequest() = runBlocking {
        val server = FakeGamesServer()
        try {
            val api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 2_000, readTimeoutMillis = 2_000)

            api.endSessionOnLock()

            assertNull(api.session.current())
            assertTrue("no session means nothing to tell the service", server.requests.isEmpty())
        } finally {
            server.close()
        }
    }
}
