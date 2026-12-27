package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.ui.chess.ChessAi
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessOutcome
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.ChessRules
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.ui.chess.WinReason
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Who the computer moves for, and when.
 *
 * The gate used to be read once, when the search started: the screen asked "is it Black's turn and is the game
 * running" before computing, and then played whatever came back. Two consequences, both fixed here:
 *
 * - a resignation or a draw that landed while it was thinking still produced a reply, because the second half of
 *   the condition was never asked again;
 * - a cancelled search left the "thinking" flag raised, and the board is disabled while it is raised — so the app
 *   looked frozen for the rest of the game.
 *
 * The decision is a pure function now, which is why it is a JVM test rather than an instrumented one: a gate that
 * can only be checked on a phone is a gate that is checked rarely.
 */
class ChessAiGateTest {

    private val start = ChessPosition.standard()

    /** The board a player's first move leaves: White has moved, so Black — the computer — owes a reply. */
    private fun afterWhiteMoved(): ChessPosition {
        val move = ChessRules.legalMoves(start, ChessMode.Classic).first()
        return ChessRules.apply(start, move)
    }

    @Test
    fun theComputerOwesAReplyOnlyOnItsOwnTurn() {
        val board = afterWhiteMoved()
        assertTrue(
            "White has moved, so Black is to move and the computer answers",
            ChessAi.shouldReply(board.sideToMove, ChessOutcome.Ongoing),
        )
        assertFalse(
            "the board is White's, so the computer must not answer for it",
            ChessAi.shouldReply(start.sideToMove, ChessOutcome.Ongoing),
        )
    }

    @Test
    fun aFinishedGameOwesNoReply() {
        val board = afterWhiteMoved()
        assertFalse(
            "a won game schedules nothing, whichever side won",
            ChessAi.shouldReply(board.sideToMove, ChessOutcome.Win(Side.White)),
        )
        assertFalse(
            "a drawn game schedules nothing",
            ChessAi.shouldReply(board.sideToMove, ChessOutcome.Draw),
        )
    }

    /** The case the old gate could not see: the game ends while the search is still running. */
    @Test
    fun aResignationArrivingMidSearchDropsTheReply() {
        val board = afterWhiteMoved()
        assertTrue(
            "the reply is owed while the game is running",
            ChessAi.shouldReply(board.sideToMove, ChessOutcome.Ongoing),
        )
        val resigned = ChessOutcome.Win(Side.Black, WinReason.Resignation)
        assertFalse(
            "the resignation lands on the same board, so the answer must not be played",
            ChessAi.shouldReply(board.sideToMove, resigned),
        )
    }

    /** One reply per player move: the computer's own answer hands the board back to White. */
    @Test
    fun theComputersOwnMoveSchedulesNothingFurther() {
        val board = afterWhiteMoved()
        val reply = requireNotNull(ChessAi.chooseMove(board, ChessMode.Classic, budgetMillis = 200)) {
            "the position has legal moves, so a reply exists"
        }
        val answered = ChessRules.apply(board, reply)
        assertFalse(
            "after its own move it is White's turn, so nothing further is scheduled",
            ChessAi.shouldReply(answered.sideToMove, ChessOutcome.Ongoing),
        )
    }

    /** Random and Anti-Chess are the same gate: the ruleset changes the search, never who may move. */
    @Test
    fun theGateIsTheSameInEveryRuleset() {
        val board = afterWhiteMoved()
        for (mode in ChessMode.entries) {
            val reply = ChessAi.chooseMove(board, mode, budgetMillis = 200)
            if (reply == null) continue
            val answered = ChessRules.apply(board, reply)
            assertFalse(
                "in $mode the computer's own move still hands the board back",
                ChessAi.shouldReply(answered.sideToMove, ChessOutcome.Ongoing),
            )
        }
    }
}
