package cc.ultranet.ultraverse.ui.chess

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

/**
 * The replay the app sends, checked as bytes.
 *
 * The service replays the game with its own referee and compares the move strings against its own generator, so the
 * serializer is not "probably right" — its output is compared with the exact JSON, and the final position of a game
 * is compared with the FEN the server's referee produced for the same moves.
 *
 * No JNI: the chess rules and the serializer are pure Kotlin, so these run on the JVM.
 */
class ChessReplayTest {

    private val player = "ab".repeat(32)
    private val standardFen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"

    /** Plays legal moves by their UCI name, which also proves `uci` writes what the engine generates. */
    private fun play(
        position: ChessPosition,
        mode: ChessMode,
        vararg moves: String,
    ): Pair<ChessPosition, List<Move>> {
        var current = position
        val played = mutableListOf<Move>()
        for (text in moves) {
            val move = ChessRules.legalMoves(current, mode).firstOrNull { ChessReplay.uci(it) == text }
                ?: error("\"$text\" is not legal in ${current.toFen()}")
            played += move
            current = ChessRules.apply(current, move)
        }
        return current to played
    }

    private fun json(startFen: String, mode: ChessMode, moves: List<Move>): String =
        ChessReplay.toJson(startFen, mode.serverCode(), player, moves) ?: error("a replay was expected")

    @Test
    fun ordinaryMovesSerializeToTheCanonicalJson() {
        val (_, moves) = play(ChessPosition.standard(), ChessMode.Classic, "e2e4", "e7e5")
        assertEquals(
            "{\"v\":1,\"rules\":\"chess/v1\",\"chain_id\":3,\"mode\":\"classic\",\"player\":\"$player\"," +
                "\"start\":{\"fen\":\"$standardFen\"},\"moves\":[\"e2e4\",\"e7e5\"]," +
                "\"claimed\":{\"result\":\"player_win\",\"plies\":2}}",
            json(standardFen, ChessMode.Classic, moves),
        )
    }

    @Test
    fun aMateSerializesSevenPliesAndTheFinalFenIsTheOneTheServerRefereeProduces() {
        val (final, moves) = play(
            ChessPosition.standard(),
            ChessMode.Classic,
            "e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7",
        )
        assertEquals(
            "{\"v\":1,\"rules\":\"chess/v1\",\"chain_id\":3,\"mode\":\"classic\",\"player\":\"$player\"," +
                "\"start\":{\"fen\":\"$standardFen\"}," +
                "\"moves\":[\"e2e4\",\"e7e5\",\"f1c4\",\"b8c6\",\"d1h5\",\"g8f6\",\"h5f7\"]," +
                "\"claimed\":{\"result\":\"player_win\",\"plies\":7}}",
            json(standardFen, ChessMode.Classic, moves),
        )
        // The server's Rust referee reached exactly this position for the same moves.
        assertEquals(
            "r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 4",
            final.toFen(),
        )
        assertEquals(ChessOutcome.Win(Side.White), ChessRules.outcome(final, ChessMode.Classic))
    }

    @Test
    fun castlingIsTheKingsMoveAndBothRightsAreSpent() {
        val (final, moves) = play(
            ChessPosition.standard(),
            ChessMode.Classic,
            "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "e1g1",
        )
        assertTrue("the castling move is written as the king's", json(standardFen, ChessMode.Classic, moves).contains("\"e1g1\""))
        assertEquals(
            "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQ1RK1 b kq - 5 4",
            final.toFen(),
        )
    }

    @Test
    fun enPassantIsThePawnsDiagonalMove() {
        val (final, moves) = play(
            ChessPosition.standard(),
            ChessMode.Classic,
            "e2e4", "a7a6", "e4e5", "d7d5", "e5d6",
        )
        assertTrue(json(standardFen, ChessMode.Classic, moves).contains("\"e5d6\""))
        assertEquals(
            "rnbqkbnr/1pp1pppp/p2P4/8/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 3",
            final.toFen(),
        )
    }

    @Test
    fun promotionCarriesItsLetter() {
        val fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1"
        val position = ChessPosition.fromFen(fen)
        for ((letter, piece) in listOf("q" to PieceType.Queen, "n" to PieceType.Knight)) {
            val (final, moves) = play(position, ChessMode.Classic, "a7a8$letter")
            assertEquals(piece, moves.single().promotion)
            assertTrue(json(fen, ChessMode.Classic, moves).contains("\"a7a8$letter\""))
            assertEquals("Q3k3/8/8/8/8/8/8/4K3 b - - 0 1".replace('Q', letter[0].uppercaseChar()), final.toFen())
        }
    }

    @Test
    fun aRandomStartCarriesItsOwnPositionAndNoCastling() {
        val start = ChessPosition.random(Random(42))
        // The same seed is the same board: a replay must not depend on when it was written.
        assertEquals(start.toFen(), ChessPosition.random(Random(42)).toFen())
        assertTrue("random starts with no castling rights", start.toFen().endsWith(" w - - 0 1"))
        // A random back rank has no guaranteed `e2e4`, so the move is whatever the engine calls legal first.
        val first = ChessRules.legalMoves(start, ChessMode.Random).first()
        val (_, moves) = play(start, ChessMode.Random, ChessReplay.uci(first))
        assertTrue(
            json(start.toFen(), ChessMode.Random, moves)
                .contains("\"start\":{\"fen\":\"${start.toFen()}\"}"),
        )
    }

    @Test
    fun antiChessKeepsItsModeName() {
        val (_, moves) = play(ChessPosition.standard(), ChessMode.AntiChess, "e2e4", "e7e5")
        assertTrue(json(standardFen, ChessMode.AntiChess, moves).contains("\"mode\":\"anti\""))
    }

    @Test
    fun serializationIsDeterministicAndRefusesWhatItCannotDescribe() {
        val (_, moves) = play(ChessPosition.standard(), ChessMode.Classic, "e2e4", "e7e5")
        val once = json(standardFen, ChessMode.Classic, moves)
        assertEquals(once, json(standardFen, ChessMode.Classic, moves))
        assertEquals(once, ChessReplay.toJson(standardFen, "classic", "0x" + player.uppercase(), moves))

        assertEquals(player, ChessReplay.normalizeAddress("0x" + player.uppercase()))
        assertNull(ChessReplay.toJson(standardFen, "classic", "ab".repeat(31), moves))
        assertNull(ChessReplay.toJson(standardFen, "classic", "gg".repeat(32), moves))
        assertNull(ChessReplay.toJson(standardFen, "Classic", player, moves))
        assertNull(ChessReplay.toJson(standardFen, "classic", player, emptyList()))
        assertNull(ChessReplay.toJson("   ", "classic", player, moves))
    }

    @Test
    fun theFenRoundTripsThroughEveryFieldItCarries() {
        for (fen in listOf(
            standardFen,
            "4k3/P7/8/8/8/8/8/4K3 w - - 0 1",
            "r3k2r/8/8/8/8/8/8/R3K2R b KQkq e3 0 12",
            ChessPosition.random(Random(7)).toFen(),
        )) {
            assertEquals(fen, ChessPosition.fromFen(fen).toFen())
        }
    }

    @Test
    fun squaresAreNamedTheWayTheServiceReadsThem() {
        assertEquals("a8", ChessReplay.squareName(0))
        assertEquals("h8", ChessReplay.squareName(7))
        assertEquals("e2", ChessReplay.squareName(52))
        assertEquals("h1", ChessReplay.squareName(63))
    }
}
