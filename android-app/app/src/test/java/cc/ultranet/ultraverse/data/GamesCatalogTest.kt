package cc.ultranet.ultraverse.data

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The catalog reader, against the payload the service actually sends.
 *
 * The point of these tests is not that a good row parses; it is what the reader *refuses*: an empty catalog
 * and an unreadable one are different answers, an unknown enum is not guessed into a healthy one, and a URL
 * that is not `https`, or that carries credentials, never becomes a button.
 */
class GamesCatalogTest {

    private val idA = "0123456789abcdef0123456789abcdef"
    private val idB = "fedcba9876543210fedcba9876543210"

    private fun ownerHosted(
        id: String = idA,
        name: String = "Signal Run",
        endpoint: String? = "https://games.example/signal",
        status: String? = "healthy",
        publishedAt: Long? = 1_766_000_000,
        chainId: Long? = 1,
    ): JSONObject = JSONObject()
        .put("game_id", id)
        .put("name", name)
        .put("description", "Route the signal before the tide")
        .put("category", "puzzle")
        .put("hosting_model", "owner_hosted")
        .put("token_model", "reward")
        .put("results_verified", true)
        .apply {
            chainId?.let { put("chain_id", it) }
            endpoint?.let { put("endpoint", it) }
            status?.let { put("endpoint_status", it) }
            publishedAt?.let { put("published_at", it) }
        }

    private fun envelope(vararg games: JSONObject): JSONObject = JSONObject()
        .put("success", true)
        .put("games", org.json.JSONArray().also { array -> games.forEach(array::put) })
        .put("economics", JSONObject().put("entry_payments_enabled", false).put("rewards_enabled", false))

    @Test
    fun `an empty catalog is an empty marketplace, not a failure`() {
        val read = parseCatalogEnvelope(envelope())
        assertTrue(read is CatalogRead.Readable)
        val snapshot = (read as CatalogRead.Readable).snapshot
        assertTrue(snapshot.games.isEmpty())
        assertFalse(snapshot.entryPaymentsEnabled)
        assertFalse(snapshot.rewardsEnabled)
    }

    @Test
    fun `a published owner-hosted game is read as it was sent`() {
        val read = parseCatalogEnvelope(envelope(ownerHosted()))
        val game = (read as CatalogRead.Readable).snapshot.games.single()
        assertEquals(idA, game.gameId)
        assertEquals("Signal Run", game.name)
        assertEquals(CatalogHosting.OWNER_HOSTED, game.hosting)
        assertEquals(CatalogEndpointStatus.HEALTHY, game.endpointStatus)
        assertEquals(1L, game.chainId)
        assertEquals("https://games.example/signal", game.endpoint)
        assertTrue(game.resultsVerified)
        assertTrue(game.isLaunchable())
    }

    @Test
    fun `a server that is not answering is shown with its reason and no button`() {
        val read = parseCatalogEnvelope(envelope(ownerHosted(status = "unavailable")))
        val game = (read as CatalogRead.Readable).snapshot.games.single()
        assertEquals(CatalogEndpointStatus.UNAVAILABLE, game.endpointStatus)
        assertFalse(game.isLaunchable())
    }

    @Test
    fun `an unobserved server is offered, because nothing has said it is down`() {
        val read = parseCatalogEnvelope(envelope(ownerHosted(status = null)))
        val game = (read as CatalogRead.Readable).snapshot.games.single()
        assertEquals(CatalogEndpointStatus.UNKNOWN, game.endpointStatus)
        assertTrue(game.isLaunchable())
    }

    @Test
    fun `an unrecognised status is not read as healthy`() {
        val read = parseCatalogEnvelope(envelope(ownerHosted(status = "something_new")))
        val game = (read as CatalogRead.Readable).snapshot.games.single()
        assertEquals(CatalogEndpointStatus.UNKNOWN, game.endpointStatus)
        assertEquals("Not checked yet", endpointStatusLabel(game.endpointStatus))
    }

    @Test
    fun `an ultranet-hosted game offers no launch, because no build runs for it here`() {
        val row = ownerHosted().put("hosting_model", "ultranet_hosted")
        val read = parseCatalogEnvelope(envelope(row))
        val game = (read as CatalogRead.Readable).snapshot.games.single()
        assertEquals(CatalogHosting.ULTRANET_HOSTED, game.hosting)
        assertFalse(game.isLaunchable())
    }

    @Test
    fun `a plain http endpoint never becomes a link`() {
        val read = parseCatalogEnvelope(envelope(ownerHosted(endpoint = "http://games.example/signal")))
        val game = (read as CatalogRead.Readable).snapshot.games.single()
        assertNull(game.endpoint)
        assertFalse(game.isLaunchable())
    }

    @Test
    fun `an endpoint carrying credentials is refused`() {
        assertNull(acceptedEndpoint("https://user:secret@games.example/signal"))
        assertEquals("https://games.example/signal", acceptedEndpoint("https://games.example/signal"))
    }

    @Test
    fun `a row without a usable id or name is dropped`() {
        val badId = ownerHosted(id = "not-a-game-id")
        val nameless = ownerHosted(id = idB).put("name", "   ")
        val read = parseCatalogEnvelope(envelope(ownerHosted(), badId, nameless))
        val games = (read as CatalogRead.Readable).snapshot.games
        assertEquals(1, games.size)
        assertEquals(idA, games.single().gameId)
    }

    @Test
    fun `rows arrived and none could be read is not an empty marketplace`() {
        val read = parseCatalogEnvelope(envelope(ownerHosted(id = "nope"), ownerHosted(id = "also-nope")))
        assertTrue(read is CatalogRead.Unreadable)
    }

    @Test
    fun `an answer with no game list at all is unreadable`() {
        val read = parseCatalogEnvelope(JSONObject().put("success", true).put("economics", JSONObject()))
        assertTrue(read is CatalogRead.Unreadable)
    }

    @Test
    fun `newest first, and a draft without a date does not jump to the top`() {
        val older = ownerHosted(id = idA, name = "Older", publishedAt = 1_700_000_000)
        val newer = ownerHosted(id = idB, name = "Newer", publishedAt = 1_800_000_000)
        val undated = ownerHosted(id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", name = "Undated", publishedAt = null)
        val games = (parseCatalogEnvelope(envelope(older, undated, newer)) as CatalogRead.Readable).snapshot.games
        assertEquals(listOf("Newer", "Older", "Undated"), games.map { it.name })
    }

    @Test
    fun `a declared ULTRA model is never shown as an enabled one`() {
        val snapshot = CatalogSnapshot(games = emptyList(), entryPaymentsEnabled = false, rewardsEnabled = false)
        assertEquals("ULTRA rewards, off", tokenLabel("reward", snapshot.rewardsEnabled, snapshot.entryPaymentsEnabled))
        assertEquals("No ULTRA", tokenLabel("none", false, false))
        assertEquals("ULTRA model not stated", tokenLabel("unknown", false, false))
    }
}
