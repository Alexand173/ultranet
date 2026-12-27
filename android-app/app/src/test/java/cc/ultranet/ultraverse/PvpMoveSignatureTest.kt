package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.ChessRules
import cc.ultranet.ultraverse.ui.chess.ChessUci
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.PieceType
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.wallet.GameEventSigner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Test

/**
 * The two messages a PvP game is played with, pinned against the service's own bytes, and the UCI spelling the
 * transcript is written in.
 *
 * `libdilithium` cannot load in a JVM test, so the hashing is done by [Sha3Reference] — which is itself checked
 * against vectors computed in Rust and TypeScript. What is being pinned here is the *preimage*: if this app and the
 * service ever disagree about a byte, every move this app sends is refused as a bad signature and the disagreement is
 * invisible until someone plays a game. So the digests are the service's, copied from
 * `src/games/matches.rs` and `src/games/transcript.rs`:
 *
 * ```
 * start  c3fd3fe9092fe0027aaecee660c3f0497b13d5ecfdfdae0d7bcef7cddb701501
 * move   dba049575fa739a58f9892af287ec56f38fd96e47cd3c96b7e647337aa8384b2
 * ```
 */
class PvpMoveSignatureTest {

    private val game = "530bc94d06453de7d659cf0c5ca53487"
    private val match = "abcdef0123456789"
    private val nonce = "abcdef0123456789"
    private val now = 1_800_000_000L

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    @Test
    fun theStartPreimageIsTheServersBytes() {
        val preimage = GameEventSigner.startPreimage(game, 3, match, nonce, now)
        // 22 (domain) + 4+32 (game) + 4 (chain) + 4+16 (match) + 4+16 (nonce) + 8.
        assertEquals(22 + 36 + 4 + 20 + 20 + 8, preimage.size)
        assertEquals(
            "c3fd3fe9092fe0027aaecee660c3f0497b13d5ecfdfdae0d7bcef7cddb701501",
            hex(Sha3Reference.sha3_256(preimage)),
        )
    }

    @Test
    fun theMovePreimageIsTheServersBytes() {
        val preimage = GameEventSigner.movePreimage(game, 3, match, 1, "e7e8q", nonce, now)
        // 21 (domain) + 4+32 (game) + 4 (chain) + 4+16 (match) + 4 (ply) + 4+5 (move) + 4+16 (nonce) + 8.
        assertEquals(21 + 36 + 4 + 20 + 4 + 9 + 20 + 8, preimage.size)
        assertEquals(
            "dba049575fa739a58f9892af287ec56f38fd96e47cd3c96b7e647337aa8384b2",
            hex(Sha3Reference.sha3_256(preimage)),
        )
    }

    /** A signature that begins a game must be worth nothing as a move, and the other way round. */
    @Test
    fun theTwoMessagesDoNotStandInForEachOther() {
        val start = Sha3Reference.sha3_256(GameEventSigner.startPreimage(game, 3, match, nonce, now))
        val move = Sha3Reference.sha3_256(GameEventSigner.movePreimage(game, 3, match, 1, "e7e8q", nonce, now))
        assertNotEquals(hex(start), hex(move))
    }

    /** The ply is inside the message, so the same move in another moment of the game is another signature. */
    @Test
    fun thePlyIsCoveredByTheSignature() {
        val first = GameEventSigner.movePreimage(game, 3, match, 1, "e2e4", nonce, now)
        val third = GameEventSigner.movePreimage(game, 3, match, 3, "e2e4", nonce, now)
        assertNotEquals(hex(Sha3Reference.sha3_256(first)), hex(Sha3Reference.sha3_256(third)))
    }

    // --- the board's numbering against the service's --------------------------------------------------

    /** `e2` is 52 on this board (rank 8 at index 0) and 12 to the service (a1 is 0). A conversion by eye is off by
     *  a board, which is why this is a test and not a comment. */
    @Test
    fun aSquareIsNamedTheWayTheServiceCountsIt() {
        assertEquals("e2", ChessUci.name(52))
        assertEquals(12, ChessUci.serviceIndex(52))
        assertEquals("a8", ChessUci.name(0))
        assertEquals(56, ChessUci.serviceIndex(0))
        assertEquals("a1", ChessUci.name(56))
        assertEquals(0, ChessUci.serviceIndex(56))
        assertEquals("h1", ChessUci.name(63))
        assertEquals(7, ChessUci.serviceIndex(63))
    }

    @Test
    fun aMoveIsWrittenAsUci() {
        val start = ChessPosition.standard()
        val e4 = ChessRules.legalMoves(start, ChessMode.Classic).first { ChessUci.of(it) == "e2e4" }
        assertEquals("e2e4", ChessUci.of(e4))
        // A promotion carries its piece, lowercase; the board's `e7` is index 12 and `e8` is index 4.
        assertEquals("e7e8q", ChessUci.of(Move(from = 12, to = 4, promotion = PieceType.Queen)))
        assertEquals("e7e8n", ChessUci.of(Move(from = 12, to = 4, promotion = PieceType.Knight)))
        assertEquals("a2a4", ChessUci.of(ChessRules.legalMoves(start, ChessMode.Classic).first { ChessUci.of(it) == "a2a4" }))
    }

    /** The board can draw the game the service describes, and refuses to invent one it cannot follow. */
    @Test
    fun aTranscriptIsReplayedIntoAPosition() {
        val position = ChessUci.position(listOf("e2e4", "e7e5"))
        assertNotNull(position)
        assertEquals("after two plies it is White's move", Side.White, position!!.sideToMove)
        // A ply that is not legal in the position it arrives at is not a board this app will draw.
        assertEquals(null, ChessUci.position(listOf("e2e4", "e2e4")))
    }
}
