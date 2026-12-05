package cc.ultranet.ultraverse.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * The session holder: what is sent, and what stops being sent.
 *
 * The important case is the expired one. A token that has run out must not travel — the service would answer `401`,
 * and a `401` on a result looks like the player's win being refused when it was only a stale credential.
 */
class GamesSessionTest {

    @Test
    fun aTokenIsSentUntilTheSecondItExpires() {
        var nowMillis = 1_000L
        val session = GamesSession { nowMillis }

        assertNull("nothing before a sign-in", session.current())

        // The service names the expiry in seconds; this one is two seconds away.
        session.adopt("token-abc", 3)
        assertEquals("token-abc", session.current())

        nowMillis = 1_999
        assertEquals("still valid one millisecond before", "token-abc", session.current())

        nowMillis = 3_000
        assertNull("expired at the stated second, and never sent again", session.current())
        assertNull("and stays gone", session.current())
    }

    @Test
    fun clearingKeepsNothingAndABlankTokenIsNotAdopted() {
        val session = GamesSession { 1_000 }
        session.adopt("token-abc", 2_000)
        assertEquals("token-abc", session.current())

        session.clear()
        assertNull(session.current())

        session.adopt("   ", 2_000)
        assertNull("a blank token is not a session", session.current())
    }
}
