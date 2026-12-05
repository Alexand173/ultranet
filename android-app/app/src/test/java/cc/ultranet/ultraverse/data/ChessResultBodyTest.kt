package cc.ultranet.ultraverse.data

import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.ChessReplay
import cc.ultranet.ultraverse.ui.chess.ChessRules
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.serverCode
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * What goes on the wire for a chess result, checked as bytes.
 *
 * The service replays the `chess/v1` evidence it is given and marks the result verified only if the replay and the
 * claim agree, so the difference between a verified win and an unverified one is exactly this body. JVM, no device:
 * the body builder and the serializer are pure, and `org.json` is a real implementation here.
 */
class ChessResultBodyTest {

    private val address = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"
    private val gameId = "11111111-2222-3333-4444-555555555555"
    private val startFen = ChessPosition.standard().toFen()

    /** Plays legal moves by their UCI name, so the moves are the ones a real game produces. */
    private fun play(
        position: ChessPosition,
        mode: ChessMode,
        vararg names: String,
    ): Pair<ChessPosition, List<Move>> {
        var current = position
        val played = mutableListOf<Move>()
        for (name in names) {
            val move = ChessRules.legalMoves(current, mode).firstOrNull { ChessReplay.uci(it) == name }
                ?: error("\"$name\" is not legal in ${current.toFen()}")
            played += move
            current = ChessRules.apply(current, move)
        }
        return current to played
    }

    private fun moves(replay: JSONObject): List<String> {
        val array = replay.getJSONArray("moves")
        return (0 until array.length()).map { array.getString(it) }
    }

    @Test
    fun theBodyCarriesTheWholeReplayAndTheStartPositionNotTheEnd() {
        val (final, played) = play(
            ChessPosition.standard(),
            ChessMode.Classic,
            "e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7",
        )
        val replay = ChessReplay.toJson(startFen, ChessMode.Classic.serverCode(), address, played)!!
        val body = chessResultBody(address, gameId, "classic", played.size, replay)

        // The request the service has always accepted, unchanged.
        assertEquals(address, body.getString("address"))
        assertEquals(gameId, body.getString("game_id"))
        assertEquals("classic", body.getString("mode"))
        assertEquals("player_win", body.getString("result"))
        assertEquals("android", body.getString("app"))
        assertEquals(played.size, body.getInt("plies"))

        // The evidence the service replays.
        val evidence = body.getJSONObject("replay")
        assertEquals(1, evidence.getInt("v"))
        assertEquals("chess/v1", evidence.getString("rules"))
        assertEquals(3, evidence.getInt("chain_id"))
        assertEquals("classic", evidence.getString("mode"))
        assertEquals(address, evidence.getString("player"))
        assertEquals(
            listOf("e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"),
            moves(evidence),
        )
        assertEquals("player_win", evidence.getJSONObject("claimed").getString("result"))
        assertEquals(played.size, evidence.getJSONObject("claimed").getInt("plies"))

        // The position the game began from, not the one it ended in: the server replays from here.
        assertEquals(startFen, evidence.getJSONObject("start").getString("fen"))
        assertNotEquals("the start, not the end", final.toFen(), evidence.getJSONObject("start").getString("fen"))

        // The three counters a replay has to agree on.
        assertEquals(body.getInt("plies"), evidence.getJSONObject("claimed").getInt("plies"))
        assertEquals(played.size, evidence.getJSONArray("moves").length())
    }

    @Test
    fun castlingEnPassantAndPromotionReachTheBodyAsUci() {
        val (_, castling) = play(
            ChessPosition.standard(),
            ChessMode.Classic,
            "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "e1g1",
        )
        val castlingReplay = JSONObject(
            ChessReplay.toJson(startFen, ChessMode.Classic.serverCode(), address, castling)!!,
        )
        assertTrue("castling is the king's move", moves(castlingReplay).contains("e1g1"))

        val (_, enPassant) = play(
            ChessPosition.standard(),
            ChessMode.Classic,
            "e2e4", "a7a6", "e4e5", "d7d5", "e5d6",
        )
        val enPassantReplay = JSONObject(
            ChessReplay.toJson(startFen, ChessMode.Classic.serverCode(), address, enPassant)!!,
        )
        assertTrue("en passant is the pawn's diagonal", moves(enPassantReplay).contains("e5d6"))

        val promotionFen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1"
        val (_, promotion) = play(ChessPosition.fromFen(promotionFen), ChessMode.Classic, "a7a8q")
        val promotionReplay = JSONObject(
            ChessReplay.toJson(promotionFen, ChessMode.Classic.serverCode(), address, promotion)!!,
        )
        assertTrue("promotion carries its letter", moves(promotionReplay).contains("a7a8q"))
        assertEquals(promotionFen, promotionReplay.getJSONObject("start").getString("fen"))
    }

    @Test
    fun withoutAReplayTheBodyIsTheOneTheServiceHasAlwaysAccepted() {
        val body = chessResultBody(address, gameId, "anti", 31, null)
        assertEquals(31, body.getInt("plies"))
        assertFalse("no evidence means no field", body.has("replay"))
    }

    @Test
    fun aMalformedReplayCostsTheReplayAndNotTheRequest() {
        val body = chessResultBody(address, gameId, "classic", 5, "{not json")
        assertEquals(address, body.getString("address"))
        assertEquals(5, body.getInt("plies"))
        assertFalse("a broken replay cannot break the request", body.has("replay"))
    }
}
