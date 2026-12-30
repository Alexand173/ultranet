package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.ui.chess.ChessOutcome
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.ui.games.PlayGates
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The three gates an audit found broken, as pure functions.
 *
 * Each one existed as a condition inside a composable, which is why none of them had a test: a gate that can only be
 * read by tapping a phone is a gate that is read rarely. Moving the condition out is the whole point — the composable
 * now asks a named question, and the question has an answer a JVM can check.
 */
class PlayGatesTest {

    private fun enabled(
        outcome: ChessOutcome = ChessOutcome.Ongoing,
        thinking: Boolean = false,
        sideToMove: Side = Side.White,
        resigning: Boolean = false,
    ) = PlayGates.chessBoardEnabled(outcome, thinking, sideToMove, resigning)

    @Test
    fun theBoardTakesAMoveOnlyWhileTheGameIsRunningAndItIsThePlayersTurn() {
        assertTrue(enabled())
        assertFalse("the computer's turn is not the player's to play", enabled(sideToMove = Side.Black))
        assertFalse("a finished game takes nothing", enabled(outcome = ChessOutcome.Win(Side.White)))
        assertFalse("a draw takes nothing", enabled(outcome = ChessOutcome.Draw))
        assertFalse("a search in flight must not be raced by a human move", enabled(thinking = true))
    }

    @Test
    fun theBoardIsClosedWhileAResignationIsInFlight() {
        // The defect: a resignation is a signed snapshot, and plies made during the round trip were in the board the
        // player saw but not in the one that was signed.
        assertTrue("without a resignation in flight the board is open", enabled())
        assertFalse("a resignation in flight closes it", enabled(resigning = true))
    }

    @Test
    fun aSecondNewGameCannotStartWhileARandomStartIsInFlight() {
        assertTrue(PlayGates.newGameEnabled(requestingStart = false))
        assertFalse("two starts in flight would overwrite each other's board", PlayGates.newGameEnabled(requestingStart = true))
    }

    @Test
    fun theGridDayReloadsWhenTheWalletArrivesAndNotBefore() {
        assertEquals("no wallet is its own set", "", PlayGates.gridReloadKey(null))
        assertEquals("an address is normalised once", "abc123", PlayGates.gridReloadKey("  ABC123 "))
        assertTrue(
            "unlocking a wallet is a different set of boards, so the key must differ",
            PlayGates.gridReloadKey(null) != PlayGates.gridReloadKey("abc123"),
        )
        assertEquals(
            "the same wallet must not reload the day on every recomposition",
            PlayGates.gridReloadKey("abc123"),
            PlayGates.gridReloadKey("abc123"),
        )
    }

    @Test
    fun anUnverifiedTranscriptDrawsNoBoard() {
        val position = ChessPosition.standard()
        assertSame("a verified transcript is drawn", position, PlayGates.boardFromTranscript(true, position))
        assertNull("an unverified transcript is no state at all", PlayGates.boardFromTranscript(false, position))
        assertNull("nothing to draw is nothing to draw", PlayGates.boardFromTranscript(true, null))
    }
}
