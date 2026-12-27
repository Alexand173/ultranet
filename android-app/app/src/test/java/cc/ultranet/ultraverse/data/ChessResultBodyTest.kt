package cc.ultranet.ultraverse.data

import cc.ultranet.ultraverse.ui.chess.CHESS_CHAIN_ID
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessPayload
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.ChessRules
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.uci
import cc.ultranet.ultraverse.wallet.GameEventSigner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * What goes on the wire for a chess result, checked as bytes.
 *
 * The service hands this body's `payload` to the game's approved referee, which replays the `result/v1` evidence and
 * marks the result verified only if the replay and the claim agree. So the difference between a verified win and an
 * unverified one is exactly this field. JVM, no device: the body builder and the payload encoder are pure, and
 * `org.json` is a real implementation here.
 *
 * This test used to assert the `chess/v1` `replay` object. That is not the contract any more — the service judges
 * `result/v1` bytes and nothing else — so the assertions were retargeted rather than the test deleted.
 */
class ChessResultBodyTest {

    private val address = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"
    private val gameId = "11111111-2222-3333-4444-555555555555"
    private val startFen = ChessPosition.standard().toFen()

    /** A fixed day, so the payload bytes are the same on every run: AppChain #3, day 20,700. */
    private val day = 20_700

    /** Plays legal moves by their UCI name, so the moves are the ones a real game produces. */
    private fun play(
        position: ChessPosition,
        mode: ChessMode,
        vararg names: String,
    ): List<Move> {
        var current = position
        val played = mutableListOf<Move>()
        for (name in names) {
            val move = ChessRules.legalMoves(current, mode).firstOrNull { uci(it) == name }
                ?: error("\"$name\" is not legal in ${current.toFen()}")
            played += move
            current = ChessRules.apply(current, move)
        }
        return played
    }

    private fun payloadHex(
        fen: String?,
        moves: List<Move>,
        mode: ChessMode = ChessMode.Classic,
        onDay: Int = day,
    ): String? = runCatching {
        ChessPayload.forWin(
            mode = mode,
            chainId = CHESS_CHAIN_ID,
            day = onDay,
            startFen = fen,
            moves = moves,
        )
    }.getOrNull()?.let(GameEventSigner::toHex)

    @Test
    fun theBodyCarriesTheUnchangedFieldsAndThePayloadAsHex() {
        val played = play(
            ChessPosition.standard(),
            ChessMode.Classic,
            "e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7",
        )
        val payload = payloadHex(startFen, played)
        assertNotNull("a classic game must be describable", payload)

        val body = chessResultBody(address, gameId, "classic", played.size, payload)

        // The request the service has always accepted, unchanged.
        assertEquals(address, body.getString("address"))
        assertEquals(gameId, body.getString("game_id"))
        assertEquals("classic", body.getString("mode"))
        assertEquals("player_win", body.getString("result"))
        assertEquals("android", body.getString("app"))
        assertEquals(played.size, body.getInt("plies"))

        // The evidence the referee reads: the `result/v1` bytes, as hex, under `payload`.
        assertEquals(payload, body.getString("payload"))
        assertTrue(
            "AppChain #3, day 20700, a claimed win — the header the spec fixes",
            body.getString("payload").startsWith("010203000000"),
        )

        // The replay object this merge retires must not be on the wire at all.
        assertFalse("`replay` is not the contract any more", body.has("replay"))
    }

    @Test
    fun anAntiChessWinTravelsAsResultV2WithItsVariant() {
        // 1. e4 d5 2. exd5 — a capture, taken because it must be. This used to report without a payload, because
        // `result/v1` had no way to say which rules judged it; v2 says it in a byte, so the win is proved now.
        val played = play(ChessPosition.standard(), ChessMode.AntiChess, "e2e4", "d7d5", "e4d5")
        val payload = payloadHex(null, played, mode = ChessMode.AntiChess)
        assertNotNull("Anti-Chess is result/v2 with variant 2", payload)
        // version 02, game 02, chain 03000000, day, side 00, variant 02 — v1 would keep its flags here.
        assertTrue(payload!!.startsWith("020203000000"))
        assertEquals("02", payload.substring(22, 24))

        val body = chessResultBody(address, gameId, "anti", played.size, payload)
        assertEquals("player_win", body.getString("result"))
        assertEquals("anti", body.getString("mode"))
        assertEquals(played.size, body.getInt("plies"))
        assertEquals(payload, body.getString("payload"))
    }

    @Test
    fun aStartPositionLengthensThePayloadAndTheSameGameEncodesTheSameBytes() {
        val standard = payloadHex(null, emptyList())
        val shuffled = payloadHex("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 2", emptyList())

        assertNotNull(standard)
        assertNotNull(shuffled)
        assertTrue(
            "a game carrying a start position is longer than one without",
            shuffled!!.length > standard!!.length,
        )
        assertEquals("the encoder is deterministic", standard, payloadHex(null, emptyList()))
        assertNotEquals("a different day is different bytes", standard, payloadHex(null, emptyList(), onDay = day + 1))
    }

    @Test
    fun theBodyHasNoSecondAddressItCouldLieAbout() {
        // The address travels so the reward knows who won it, but the identity the service trusts is the wallet's
        // signature. This test exists so a later change cannot quietly start sending a trustable address field.
        val body = chessResultBody(address, gameId, "classic", 10, null)
        assertEquals(
            setOf("address", "game_id", "mode", "result", "plies", "app"),
            body.keys().asSequence().toSet(),
        )
        assertFalse(body.has("public_key"))
        assertFalse(body.has("signature"))
    }

    @Test
    fun aBodyWithoutAPayloadIsTheOneTheServiceHasAlwaysAccepted() {
        val body = chessResultBody(address, gameId, "anti", 31, null)
        assertEquals(31, body.getInt("plies"))
        assertEquals("player_win", body.getString("result"))
        assertFalse("no evidence means no field", body.has("payload"))
    }
}
