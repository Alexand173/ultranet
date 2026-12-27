package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessOutcome
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.ChessRules
import cc.ultranet.ultraverse.ui.chess.PieceType
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.ui.chess.WinReason
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Anti-Chess, pinned against `docs/ULTRACHESS_REFEREE_SPEC_V2.md` §5.
 *
 * A plain JVM test, not an instrumented one: these are pure functions of a position, and a rule that can only be
 * checked on a phone is a rule that is checked rarely. Every expectation here names the clause it comes from, because
 * the interesting Anti-Chess rules are the ones that look like bugs to anyone who has not read the section.
 */
class ChessAntiRulesTest {

    private fun fen(text: String): ChessPosition = ChessPosition.fromFen(text)

    /** B1.6: Anti-Chess alone offers the fifth promotion, and Classic must not have gained it. */
    @Test
    fun aPawnMayBecomeAKingOnlyInAntiChess() {
        val position = fen("8/P7/8/8/8/8/8/K6k w - - 0 1")

        val classic = ChessRules.legalMoves(position, ChessMode.Classic)
            .mapNotNull { it.promotion }
        assertEquals(4, classic.size)
        assertEquals(
            setOf(PieceType.Queen, PieceType.Rook, PieceType.Bishop, PieceType.Knight),
            classic.toSet(),
        )

        val anti = ChessRules.legalMoves(position, ChessMode.AntiChess).mapNotNull { it.promotion }
        assertEquals(5, anti.size)
        assertEquals(
            setOf(
                PieceType.Queen,
                PieceType.Rook,
                PieceType.Bishop,
                PieceType.Knight,
                PieceType.King,
            ),
            anti.toSet(),
        )
        // The chooser and the move generator must offer the same pieces in the same order, or the dialog can offer a
        // promotion the rules refuse.
        assertEquals(
            "the chooser and the move generator disagree",
            ChessRules.promotionTypes(ChessMode.AntiChess).map<PieceType, PieceType?> { it },
            anti,
        )
    }

    /** The promotion has to arrive as the piece that was chosen: a pawn spent for a king is a king. */
    @Test
    fun aKingPromotionArrivesAsAKingAndKeepsThePieceCount() {
        val position = fen("8/P7/8/8/8/8/8/K6k w - - 0 1")
        val promotion = ChessRules.legalMoves(position, ChessMode.AntiChess)
            .single { it.promotion == PieceType.King }

        val after = ChessRules.apply(position, promotion)
        assertEquals('K', after.pieceAt(promotion.to))
        assertEquals(2, after.squares.count { it == 'K' })
        assertEquals(position.count(Side.White), after.count(Side.White))
    }

    /**
     * §5.2: counting pieces decides nothing. King against king is a **win**, not a draw — the side to move steps into
     * contact, the opponent must capture, and capturing the last enemy piece loses.
     */
    @Test
    fun kingAgainstKingIsAWinWaitingToHappen() {
        val apart = fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1")
        assertEquals(ChessOutcome.Ongoing, ChessRules.outcome(apart, ChessMode.AntiChess))

        // Kings adjacent: the only move is the capture, and it is white's because a capture must be taken.
        val inContact = fen("8/8/8/8/8/8/4k3/4K3 w - - 0 1")
        val moves = ChessRules.legalMoves(inContact, ChessMode.AntiChess)
        assertEquals(1, moves.size)
        assertTrue(ChessRules.isCapture(inContact, moves.first()))

        // Taking the last enemy piece wins for the side that lost it (B1.4) — the inversion, in one assertion.
        assertEquals(
            ChessOutcome.Win(Side.Black, WinReason.AllPiecesLost),
            ChessRules.outcome(ChessRules.apply(inContact, moves.first()), ChessMode.AntiChess),
        )
    }

    /** B1.4, from both sides. */
    @Test
    fun losingEveryPieceWins() {
        assertEquals(
            ChessOutcome.Win(Side.White, WinReason.AllPiecesLost),
            ChessRules.outcome(fen("4k3/8/8/8/8/8/8/8 w - - 0 1"), ChessMode.AntiChess),
        )
        assertEquals(
            ChessOutcome.Win(Side.Black, WinReason.AllPiecesLost),
            ChessRules.outcome(fen("8/8/8/8/8/8/8/4K3 w - - 0 1"), ChessMode.AntiChess),
        )
    }

    /** B1.5: a stalemate is a win for the side that cannot move, and it outranks every draw rule. */
    @Test
    fun beingStalematedWins() {
        // White's only piece is a pawn on its promotion square, blocked by the black king: white has no legal move.
        val stuck = fen("k7/P7/8/8/8/8/8/8 w - - 0 1")
        assertTrue(ChessRules.legalMoves(stuck, ChessMode.AntiChess).isEmpty())
        assertEquals(
            ChessOutcome.Win(Side.White, WinReason.NoLegalMove),
            ChessRules.outcome(stuck, ChessMode.AntiChess),
        )
        // The clock cannot paper over a finished game: the same position at 100 plies is still a win, not a draw.
        val late = fen("k7/P7/8/8/8/8/8/8 w - - 100 51")
        assertEquals(
            ChessOutcome.Win(Side.White, WinReason.NoLegalMove),
            ChessRules.outcome(late, ChessMode.AntiChess, repetitions = 3),
        )
    }

    /** §5.3 rules 4 and 5: three occurrences, or a hundred plies, and nothing waits for a fifth. */
    @Test
    fun repetitionAndTheHundredPlyRuleAreDraws() {
        val quiet = fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1")
        assertEquals(ChessOutcome.Ongoing, ChessRules.outcome(quiet, ChessMode.AntiChess, repetitions = 2))
        assertEquals(ChessOutcome.Draw, ChessRules.outcome(quiet, ChessMode.AntiChess, repetitions = 3))

        val hundredPlies = fen("4k3/8/8/8/8/8/8/4K3 w - - 100 60")
        assertEquals(ChessOutcome.Draw, ChessRules.outcome(hundredPlies, ChessMode.AntiChess))
    }

    /** A repetition is the same board in the same game: the key drops the clocks and keeps everything else. */
    @Test
    fun theRepetitionKeyIgnoresTheClocksAndKeepsTheRest() {
        val first = fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1")
        val later = fen("4k3/8/8/8/8/8/8/4K3 w - - 9 30")
        assertEquals(first.repetitionKey(), later.repetitionKey())

        // The side to move is part of the position, and so is an en-passant square.
        assertFalse(first.repetitionKey() == fen("4k3/8/8/8/8/8/8/4K3 b - - 0 1").repetitionKey())
        assertFalse(first.repetitionKey() == fen("4k3/8/8/8/8/8/8/4K3 w - d6 0 1").repetitionKey())
    }

    /**
     * §5.4: dead exactly when there are two pieces, one bishop each, on opposite complexes — and nothing wider.
     *
     * The same-coloured pair is refused on purpose. It is dead in fact, but the referee claims only what it proved,
     * so the client must not declare the draw the referee would not.
     */
    @Test
    fun onlyOppositeBishopsWithNothingElseAreProvablyDead() {
        val opposite = fen("8/8/8/8/8/2B5/8/5b2 w - - 0 1")
        assertTrue(ChessRules.isProvablyDeadAnti(opposite))
        assertEquals(ChessOutcome.Draw, ChessRules.outcome(opposite, ChessMode.AntiChess))

        // c3 and e5 are both dark squares, so this pair is refused even though no mate is possible from it.
        val sameColour = fen("8/8/8/4b3/8/2B5/8/8 w - - 0 1")
        assertFalse(ChessRules.isProvablyDeadAnti(sameColour))
        // Not dead, so not a draw until the clock says so.
        assertEquals(ChessOutcome.Ongoing, ChessRules.outcome(sameColour, ChessMode.AntiChess))

        // Two kings and two bishops is not the shape: material counting is not a dead-position test here.
        val withKings = fen("6k1/8/8/8/8/2B5/8/5b1K w - - 0 1")
        assertFalse(ChessRules.isProvablyDeadAnti(withKings))
    }

    /** B1.3: an available capture is the whole move list, en passant included. */
    @Test
    fun everyAvailableCaptureIsOfferedAndNothingElseIs() {
        val position = fen("rnbqkbnr/1pp1pppp/p7/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3")
        val moves = ChessRules.legalMoves(position, ChessMode.AntiChess)
        // Two captures here: exd6 en passant, and the f1 bishop down the a6–f1 diagonal onto the pawn on a6.
        assertEquals("the captures were $moves", 2, moves.size)
        assertTrue("everything offered is a capture", moves.all { ChessRules.isCapture(position, it) })
        assertTrue("en passant counts as a capture", moves.any { it.enPassant })
        assertTrue(ChessRules.captureIsCompulsory(position, ChessMode.AntiChess))

        // The same board under Classic rules: not compulsory, and far more than one move.
        assertFalse(ChessRules.captureIsCompulsory(position, ChessMode.Classic))
        assertTrue(ChessRules.legalMoves(position, ChessMode.Classic).size > 1)
    }

    /** No castling, and no check: the two rules that make the king an ordinary piece. */
    @Test
    fun antiChessHasNoCastlingAndNoCheck() {
        val free = fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")
        assertFalse(ChessRules.legalMoves(free, ChessMode.AntiChess).any { it.castle })
        assertTrue(ChessRules.legalMoves(free, ChessMode.Classic).any { it.castle })

        // A king under attack is not in check: nothing forbids leaving it there, so the moves stay available.
        val attacked = fen("4k3/8/8/8/8/8/4r3/4K3 w - - 0 1")
        val kingMoves = ChessRules.legalMoves(attacked, ChessMode.AntiChess).filter { it.from == 60 }
        assertEquals("only the compulsory capture of the rook", 1, kingMoves.size)
        assertTrue(kingMoves.all { ChessRules.isCapture(attacked, it) })
    }

    /** Classic keeps `result/v1` §4's ladder, which the anti work must not have quietly replaced. */
    @Test
    fun classicKeepsTheFiveFoldAndSeventyFiveMoveRungs() {
        // A rook each, so the material rule does not answer before the repetition ladder is reached.
        val quiet = fen("r3k3/8/8/8/8/8/8/R3K3 w - - 0 1")
        assertEquals(ChessOutcome.Ongoing, ChessRules.outcome(quiet, ChessMode.Classic, repetitions = 2))
        assertEquals(ChessOutcome.Draw, ChessRules.outcome(quiet, ChessMode.Classic, repetitions = 3))
        // Four occurrences is already three, which is why the fivefold rung can never be reached alone: it is listed
        // first in the ladder so that a position occurring five times is judged by the rule that names five.
        assertEquals(ChessOutcome.Draw, ChessRules.outcome(quiet, ChessMode.Classic, repetitions = 5))
        assertEquals(
            ChessOutcome.Draw,
            ChessRules.outcome(fen("r3k3/8/8/8/8/8/8/R3K3 w - - 150 100"), ChessMode.Classic),
        )
        assertEquals(
            ChessOutcome.Ongoing,
            ChessRules.outcome(fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 99 60"), ChessMode.Classic),
        )
    }
}
