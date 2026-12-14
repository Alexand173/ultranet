package cc.ultranet.ultraverse.data

import cc.ultranet.ultraverse.ui.chess.CHESS_CHAIN_ID
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessOutcome
import cc.ultranet.ultraverse.ui.chess.ChessPayload
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.ChessRules
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.ui.chess.uci
import cc.ultranet.ultraverse.wallet.GameEventSigner
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * The Random verifier vector, checked from the phone's side of the wire.
 *
 * `src/games/chess_vectors.rs` holds this game as an ABI frame: a shuffled back rank, then seven plies. The
 * verifier's copy of the bytes is authoritative, and this test exists so the encoder that produces them is not
 * checked against itself — if the phone emits one byte differently, the vector an approval names and the payload
 * a win travels with would disagree, and the disagreement would only show up as a refused win in production.
 *
 * The same seven plies are also replayed through `ChessRules`, so the claim "this game is a win" is judged by the
 * app's own rules as well as by the referee. That is a second opinion on legality, not a proof of correctness.
 *
 * The start is a position `ChessPosition.random()` can emit — one king a side, bishops on opposite colours,
 * castling rights gone — but a legal FEN proves only that, not that the generator produced it. The FEN travels
 * from the client, so any legal position is acceptable to the referee, and that stays a separate problem.
 */
class ChessRandomVectorTest {

    /** The vector's starting position: `Kb1`, `Ne1`, bishops `c1` and `f1`, no castling rights. */
    private val shuffledStart = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RKBQNBNR w - - 0 1"

    /** `1.e4 e5 2.Qh5 Nc6 3.Bc4 Nf6 4.Qxf7#` — the vector's seven plies, by their UCI names. */
    private val plies = listOf("e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7")

    /**
     * The `result/v1` payload the vector carries, byte for byte: version 1, game 2, chain 3, day 20 000,
     * player white, `FEN_START`, claimed win, seven plies.
     */
    private val vectorPayloadHex =
        "010203000000204e0000000101070035726e62716b626e722f70707070707070702f382f382f382f38" +
            "2f50505050505050502f524b42514e424e522077202d202d203020310c1c00342400032700392a0005" +
            "1a003e2d00273500"

    /** The day the vector names. It is fixed, so the bytes are the same on every run. */
    private val vectorDay = 20_000

    /** Plays the plies on the app's own rules, failing loudly if one of them is not legal there. */
    private fun play(): List<Move> {
        var position = ChessPosition.fromFen(shuffledStart)
        // The verifier validated the start, but a round trip through this app's FEN writer is what proves the
        // phone would send the position the vector describes, and not a close relative of it. Once, before any
        // ply: after `e2e4` the position is a different one and no longer the vector's start.
        assertEquals("a FEN the app cannot write back is not the vector's", shuffledStart, position.toFen())
        val played = mutableListOf<Move>()
        for (name in plies) {
            val move = ChessRules.legalMoves(position, ChessMode.Random).firstOrNull { uci(it) == name }
                ?: error("\"$name\" is not legal for the app in ${position.toFen()}")
            played += move
            position = ChessRules.apply(position, move)
        }
        assertEquals("the vector's last ply must be the mate", ChessOutcome.Win(Side.White), ChessRules.outcome(position, ChessMode.Random))
        return played
    }

    @Test
    fun theSevenPliesAreLegalAndMatingUnderTheAppsOwnRules() {
        assertEquals(7, play().size)
    }

    @Test
    fun thePhoneEmitsTheVectorsPayloadByteForByte() {
        val payload = requireNotNull(
            ChessPayload.forWin(
                mode = ChessMode.Random,
                chainId = CHESS_CHAIN_ID,
                day = vectorDay,
                startFen = shuffledStart,
                moves = play(),
            ),
        ) { "Random is a royal-king mode, so it must carry a payload" }
        assertEquals(
            "the phone and the verifier disagree about this game's bytes",
            vectorPayloadHex,
            GameEventSigner.toHex(payload),
        )
    }

    @Test
    fun aClassicGameFromTheSamePositionIsNotEncodedAsRandom() {
        // The mode is not in the payload: the same position and plies encode identically whether the phone calls
        // it Random or Classic. Stated as a test so nobody later believes the mode is evidence of anything.
        val asRandom = requireNotNull(
            ChessPayload.forWin(ChessMode.Random, CHESS_CHAIN_ID, vectorDay, shuffledStart, play()),
        ) { "Random is a royal-king mode, so it must carry a payload" }
        val asClassic = requireNotNull(
            ChessPayload.forWin(ChessMode.Classic, CHESS_CHAIN_ID, vectorDay, shuffledStart, play()),
        ) { "Classic is a royal-king mode, so it must carry a payload" }
        // Both sides are non-null above: the assertion is about the bytes, not about two nulls agreeing.
        assertEquals(GameEventSigner.toHex(asClassic), GameEventSigner.toHex(asRandom))
    }
}
