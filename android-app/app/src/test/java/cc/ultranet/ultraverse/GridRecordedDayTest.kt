package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.grid.mergeRecorded
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * What the phone reads from the day route, and how it folds that into what it already knows.
 *
 * The parser is the only place that touches the service's JSON for this, and the merge is pure, so both are
 * checked here without a device, a network or a wallet — which matters because the read itself needs a session
 * that only a real wallet can mint.
 */
class GridRecordedDayTest {

    private val api = UltraNetGamesApi()

    private fun payload(vararg rows: String) =
        JSONObject("""{"solved":[${rows.joinToString(",")}]}""")

    @Test
    fun recordedLevelsAreReadInOrderWithWhatEachCost() {
        val levels = api.parseRecordedLevels(
            payload("""{"level":4,"moves":5}""", """{"level":0,"moves":3}"""),
        )

        assertEquals("both levels, lowest first", listOf(0, 4), levels.map { it.level })
        assertEquals("the cost the service measured", listOf(3, 5), levels.map { it.moves })
    }

    @Test
    fun aServiceThatDoesNotReportRecordedWinsLeavesTheDayReadable() {
        assertEquals("no key is no knowledge", emptyList<Int>(), api.parseRecordedLevels(JSONObject("{}")).map { it.level })
        assertEquals(
            "an empty list is the same as none",
            emptyList<Int>(),
            api.parseRecordedLevels(JSONObject("""{"solved":[]}""")).map { it.level },
        )
    }

    @Test
    fun anEntryThisBuildCannotReadIsDroppedRatherThanHidingTheOthers() {
        val levels = api.parseRecordedLevels(
            payload(
                """{"level":0,"moves":3}""",
                """{"level":-1,"moves":2}""",
                """{"level":0,"moves":9}""",
                """{"level":2,"moves":null}""",
                """"junk"""",
                """{"level":"three","moves":4}""",
            ),
        )

        // Level 2 survives: it is a level, its cost is simply unknown. The junk rows and the second answer for
        // level 0 do not.
        assertEquals("two readable levels, lowest first", listOf(0, 2), levels.map { it.level })
        assertEquals("the first cost given for level 0", listOf(3, null), levels.map { it.moves })
    }

    @Test
    fun aLevelWithNoRecordedCostIsStillRecordedButHasNoTurnCount() {
        val level = api.parseRecordedLevels(payload("""{"level":7}""")).single()

        assertEquals(7, level.level)
        assertNull("the screen must not invent a count it was not given", level.moves)
    }

    @Test
    fun tenRecordedLevelsTickAllTenOnAPhoneThatKnowsNothing() {
        val rows = (0 until 10).map { """{"level":$it,"moves":${it + 2}}""" }
        val recorded = api.parseRecordedLevels(payload(*rows.toTypedArray()))
        val merged = mergeRecorded(emptyMap(), recorded.mapNotNull { level ->
            level.moves?.let { level.level to it }
        }.toMap())

        assertEquals("ten boards, ten ticks", 10, merged.size)
        assertTrue("every level, not just some", (0 until 10).all { it in merged })
    }

    @Test
    fun mergingKeepsTheCheaperCountAndAddsWhatThisPhoneNeverPlayed() {
        val merged = mergeRecorded(
            existing = mapOf(0 to 5),
            recorded = mapOf(0 to 7, 3 to 4),
        )

        assertEquals("the win proved here stays cheaper", 5, merged[0])
        assertEquals("a level recorded elsewhere is ticked here", 4, merged[3])
    }

    @Test
    fun mergingNothingLeavesThePhoneAlone() {
        val existing = mapOf(0 to 5, 1 to 6)

        assertEquals(existing, mergeRecorded(existing, emptyMap()))
        assertEquals("a negative count is not a win", existing, mergeRecorded(existing, mapOf(2 to -1)))
    }

    @Test
    fun aCheaperRecordedCountReplacesTheStoredOne() {
        val merged = mergeRecorded(existing = mapOf(0 to 9), recorded = mapOf(0 to 4))

        assertEquals("the cheaper count is the one kept", 4, merged[0])
    }
}
