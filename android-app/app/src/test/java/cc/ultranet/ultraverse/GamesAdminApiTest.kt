package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.identityLinkBody
import cc.ultranet.ultraverse.data.parseCreated
import cc.ultranet.ultraverse.data.parseOwnedCatalog
import cc.ultranet.ultraverse.data.parsePool
import cc.ultranet.ultraverse.data.poolFundingBody
import cc.ultranet.ultraverse.ui.games.GamesAdmin
import org.json.JSONException
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The wire contract of the two owner actions, checked where a server is not needed.
 *
 * Both service structs are `deny_unknown_fields`, so a key set is exact: one extra key is a 400 and one missing key
 * is a 400, and both look the same to an operator. The website pins its bodies the same way
 * (`games-admin-signing.test.ts` asserts exact key sets), so the two clients cannot drift apart silently.
 */
class GamesAdminApiTest {

    @Test
    fun theFundingBodyIsExactlyTheKeysTheServiceAccepts() {
        val body = poolFundingBody(
            txHash = "ab".repeat(32),
            nonce = "0123456789abcdef0123456789abcdef",
            timestamp = 1_764_000_000L,
            publicKeyHex = "cd".repeat(2_592),
            signatureHex = "ef".repeat(4_627),
        )

        assertEquals(
            setOf("tx_hash", "nonce", "timestamp", "public_key", "signature"),
            body.keys().asSequence().toSet(),
        )
        assertEquals("ab".repeat(32), body.getString("tx_hash"))
        assertEquals(1_764_000_000L, body.getLong("timestamp"))
        // The hash travels as the v1 "name" field, and nothing else about the claim is sent: the service re-digests
        // what it reads, so an extra field would be refused rather than ignored.
        assertTrue(body.getString("public_key").length == 5_184)
    }

    @Test
    fun theIdentityBodyIsExactlyTheKeysTheServiceAccepts() {
        val body = identityLinkBody(
            listingId = "3ad5f0381149fa50cf608fa87c4e5b48",
            runtimeId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            nonce = "00112233445566778899aabbccddeeff",
            timestamp = 1_797_800_000L,
            publicKeyHex = "cd".repeat(2_592),
            signatureHex = "ef".repeat(4_627),
        )

        assertEquals(
            setOf("listing_id", "runtime_id", "chain_id", "nonce", "timestamp", "public_key", "signature"),
            body.keys().asSequence().toSet(),
        )
        assertEquals(3, body.getInt("chain_id"))
        assertEquals("3ad5f0381149fa50cf608fa87c4e5b48", body.getString("listing_id"))
    }

    @Test
    fun aPoolIsReadFromTheEnvelopeAndAMissingColumnIsNotZero() {
        // The service flattens the pool into the envelope: every column is a sibling of `success`, not nested.
        val pool = parsePool(
            JSONObject(
                """
                {"success":true,"game_id":"530bc94d06453de7d659cf0c5ca53487","funded":3000000,
                 "reserved":0,"paid":0,"withdrawn":0,"fees_reserved":1200,"fees_paid":800,
                 "available":2998000}
                """.trimIndent(),
            ),
        )

        assertEquals("530bc94d06453de7d659cf0c5ca53487", pool.gameId)
        assertEquals(3_000_000L, pool.funded)
        assertEquals(2_998_000L, pool.available)
        assertEquals(1_200L, pool.feesReserved)

        // An answer without `available` is unreadable, not empty: showing it as zero would tell an owner their game
        // holds nothing, which is a different fact from "the service did not say".
        assertThrows(JSONException::class.java) {
            parsePool(JSONObject("""{"game_id":"530bc94d06453de7d659cf0c5ca53487","funded":1}"""))
        }
    }

    @Test
    fun theOwnerViewKeepsUnknownRegistrantsUnknownAndDropsRowsWithoutAnId() {
        val games = parseOwnedCatalog(
            JSONObject(
                """
                {"success":true,"games":[
                  {"game_id":"3ad5f0381149fa50cf608fa87c4e5b48","chain_id":3,"name":"Ultra Chess",
                   "created_by":"aa","status":"active"},
                  {"game_id":"0123456789abcdef0123456789abcdef","chain_id":3,"name":"No registrant",
                   "status":"active"},
                  {"chain_id":3,"name":"No id","status":"active"}
                ]}
                """.trimIndent(),
            ),
        )

        assertEquals(2, games.size)
        assertEquals("aa", games[0].createdBy)
        // Absent, not empty: the link action must be able to tell "nobody registered it" from "this build does not
        // know who did", and only the second may pass a comparison.
        assertNull(games[1].createdBy)
        assertEquals("No registrant", games[1].name)
        assertEquals(3, games[1].chainId)
    }

    @Test
    fun theLinkAnswerIsWhatTheServiceSaysAndNothingElse() {
        assertTrue(parseCreated(JSONObject("""{"success":true,"created":true}""")))
        assertEquals(false, parseCreated(JSONObject("""{"success":true,"created":false}""")))
        assertEquals(false, parseCreated(JSONObject("""{"success":true}""")))
    }

    @Test
    fun aHashIsAcceptedOnlyInTheShapeTheLedgerPrints() {
        assertEquals(null, GamesAdmin.hashProblem("ab".repeat(32)))
        // Trimmed because a pasted hash carries whitespace; not lowercased, because an uppercase hash is a different
        // string than the one the ledger holds and hiding that would blame the service for the paste.
        assertEquals(null, GamesAdmin.hashProblem("  ${"ab".repeat(32)}\n"))
        assertTrue(GamesAdmin.hashProblem("AB".repeat(32)) != null)
        assertTrue(GamesAdmin.hashProblem("ab".repeat(31)) != null)
        assertTrue(GamesAdmin.hashProblem("zz".repeat(32)) != null)
        assertTrue(GamesAdmin.hashProblem("") != null)
    }

    @Test
    fun theRuntimeIdIsTheChessListingRuntimeAndOtherwiseTheGamesOwnId() {
        // The chess listing is the one game whose pool is judged under an id the row does not carry, which is why
        // the link has to come first. Every other game is its own pool id.
        assertEquals(GamesAdmin.CHESS_RUNTIME_ID, GamesAdmin.runtimeIdFor(GamesAdmin.CHESS_LISTING_ID))
        assertEquals("b32ac38661adf4ef7ed5c39213a03af1", GamesAdmin.runtimeIdFor("b32ac38661adf4ef7ed5c39213a03af1"))

        assertTrue(GamesAdmin.needsLink(GamesAdmin.CHESS_LISTING_ID))
        assertEquals(false, GamesAdmin.needsLink("b32ac38661adf4ef7ed5c39213a03af1"))
    }
}
