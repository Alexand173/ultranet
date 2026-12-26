package cc.ultranet.ultraverse.data

import org.json.JSONException
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The Random start's body and answer, checked as JSON, with no server.
 *
 * The start is what a Random game is played from and what its report is checked against, so two things matter here:
 * the request names only the wallet, and an answer missing its day or its position is refused rather than defaulted.
 * The day matters because one start a day is keyed on it; the position because a board cannot be placed from nothing.
 */
class ChessStartBodyTest {

    private val address = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"
    private val fen = "nrbbrkqn/pppppppp/8/8/8/8/PPPPPPPP/NRBBRKQN w - - 0 1"

    /** Only the parser is exercised; the constructor opens nothing. */
    private val api = UltraNetGamesApi()

    private fun answer(overrides: Map<String, Any?> = emptyMap()): JSONObject {
        val json = JSONObject()
            .put("success", true)
            .put("day", "2026-12-21")
            .put("fen", fen)
            .put("reused", false)
            .put("issued_at", 1_797_876_000L)
        for ((key, value) in overrides) {
            if (value == null) json.remove(key) else json.put(key, value)
        }
        return json
    }

    @Test
    fun theRequestNamesOnlyTheWalletItIsIssuedTo() {
        val body = chessStartBody(address)
        assertEquals(setOf("address"), body.keys().asSequence().toSet())
        assertEquals(address, body.getString("address"))
    }

    @Test
    fun anIssuedStartCarriesItsDayItsPositionAndWhetherItWasReused() {
        val start = api.parseChessStart(answer())
        assertEquals("2026-12-21", start.day)
        assertEquals(fen, start.fen)
        assertFalse(start.reused)
        assertEquals(1_797_876_000L, start.issuedAt)

        val again = api.parseChessStart(answer(mapOf("reused" to true)))
        assertTrue("the second ask of the day is the same position, not a new deal", again.reused)
        assertEquals(start.fen, again.fen)
    }

    @Test
    fun anAnswerWithoutAPositionADayOrAReuseIsRefusedRatherThanDefaulted() {
        for (missing in listOf("fen", "day", "reused")) {
            val refused = runCatching { api.parseChessStart(answer(mapOf(missing to null))) }
            assertTrue("`$missing` is required, not optional", refused.exceptionOrNull() is JSONException)
        }
    }

    @Test
    fun anEmptyPositionIsStillAValueTheScreenMustJudge() {
        // The parser does not rule on chess: it hands the string over, and the screen reads it with the rules. An
        // empty string is parsed here so the failure is named where it can be shown ("position this app cannot read")
        // rather than surfacing as an unreadable answer.
        assertEquals("", api.parseChessStart(answer(mapOf("fen" to ""))).fen)
    }
}
