package cc.ultranet.ultraverse.data

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The code a player reads out and types back, and what the lobby learns from the service's answer.
 *
 * The one thing this cannot test is a person typing: it tests that the separators people add — spaces, dashes,
 * capitals — are removed before the id is judged, and that a code this app issues is exactly what it issues.
 */
class MatchCodeTest {

    @Test
    fun aCodeIsIssuedAsSixteenHexCharactersAndReadBackInFours() {
        val issued = MatchCode.fresh(ByteArray(8) { index -> (index + 1).toByte() })
        assertEquals("0102030405060708", issued)
        assertEquals("0102 0304 0506 0708", MatchCode.format(issued))
        assertEquals(issued, MatchCode.normalize(MatchCode.format(issued)))
    }

    @Test
    fun whatAPersonTypesIsSeparatorsPlusTheCode() {
        val code = "a1b2c3d4e5f60718"
        for (typed in listOf(
            code,
            "A1B2C3D4E5F60718",
            "a1b2 c3d4 e5f6 0718",
            "a1b2-c3d4-e5f6-0718",
            "  a1b2 c3d4  e5f6 0718  ",
            "a1b2\tc3d4\ne5f6 0718",
        )) {
            assertEquals("typed as: $typed", code, MatchCode.normalize(typed))
        }
    }

    @Test
    fun aCodeThatIsNotSixteenHexCharactersIsNotACode() {
        assertNull(MatchCode.normalize(""))
        assertNull(MatchCode.normalize("a1b2 c3d4 e5f6"))          // fifteen, a typo away
        assertNull(MatchCode.normalize("a1b2 c3d4 e5f6 0718 99"))  // eighteen, pasted wrong
        assertNull(MatchCode.normalize("a1b2 c3d4 e5f6 071g"))     // not hex
        assertNull(MatchCode.normalize("stake-18f7bf033dba3e5c"))  // an id this lobby does not issue
    }

    @Test
    fun progressCountsOnlyCharactersThatCanStillBePartOfTheCode() {
        assertEquals(0, MatchCode.typed(""))
        assertEquals(4, MatchCode.typed("a1b2 -"))
        assertEquals(8, MatchCode.typed("a1b2 c3d4 "))
        assertEquals(MatchCode.LENGTH, MatchCode.typed("a1b2 c3d4 e5f6 0718 and more"))
    }

    /**
     * The answer the lobby gates a game on. Both `held` is the only startable state, and it is the service's word,
     * not this phone's memory.
     */
    @Test
    fun bothStakesHeldIsTheOnlyStartableState() {
        fun report(white: String?, black: String?): UltraNetGamesApi.MatchReport = UltraNetGamesApi.MatchReport(
            matchId = "a1b2c3d4e5f60718",
            state = "active",
            digest = "00".repeat(32),
            signer = "1".repeat(64),
            nonce = "0123456789abcdef",
            timestamp = 1_798_000_000,
            whiteStake = white,
            blackStake = black,
        )
        assertFalse(report(null, null).bothStakesHeld)
        assertFalse("one side staked is not a game that may start", report("held", null).bothStakesHeld)
        assertTrue(report("held", "held").bothStakesHeld)
        assertFalse("a charged stake is spent", report("charged", "held").bothStakesHeld)
        assertFalse(report("held", "released").bothStakesHeld)
    }

    @Test
    fun theReadCarriesTheTermsAJoinerSignsAndThisPhonesStakeBeliefIsNotConsulted() {
        val answer = JSONObject(
            """
            {
              "success": true, "game": "530bc94d06453de7d659cf0c5ca53487",
              "match_id": "a1b2c3d4e5f60718", "chain_id": 3,
              "white": "${"1".repeat(64)}", "black": "${"2".repeat(64)}",
              "state": "active", "outcome": null, "digest": "${"ab".repeat(32)}",
              "signer": "${"1".repeat(64)}", "created_at": 1798000000,
              "nonce": "0123456789abcdef", "timestamp": 1798000001,
              "stakes": { "white": "held", "black": null }
            }
            """.trimIndent(),
        )
        val report = UltraNetGamesApi(baseUrl = "http://127.0.0.1:1/api/games").parseMatch(answer)
        assertEquals("0123456789abcdef", report.nonce)
        assertEquals(1_798_000_001L, report.timestamp)
        assertEquals("held", report.whiteStake)
        assertNull("a wallet that has not staked is null, not an empty word", report.blackStake)
        assertFalse(report.bothStakesHeld)
    }

    @Test
    fun aServiceThatPredatesTheTermsAnswersNullRatherThanZero() {
        val answer = JSONObject(
            """
            {
              "success": true, "match_id": "a1b2c3d4e5f60718", "state": "active",
              "digest": "${"ab".repeat(32)}", "signer": "${"1".repeat(64)}"
            }
            """.trimIndent(),
        )
        val report = UltraNetGamesApi(baseUrl = "http://127.0.0.1:1/api/games").parseMatch(answer)
        assertNull(report.nonce)
        assertNull(report.timestamp)
        assertNull(report.whiteStake)
        assertNull(report.blackStake)
        assertFalse(report.bothStakesHeld)
    }
}
