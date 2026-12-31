package cc.ultranet.ultraverse.data

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The catalog reader, against the payload the service actually sends.
 *
 * Two things are being proved here. First, what the reader *refuses*: an empty catalog and an unreadable
 * one are different answers, an unknown enum is not guessed into a healthy one, and a URL that is not
 * `https`, or that carries credentials, never becomes a button. Second, that it refuses to **coerce**: the
 * website's reader is written in a language where `typeof` decides, so a field of the wrong JSON type is
 * ignored rather than converted, and this reader has to match it or the two apps will show different
 * catalogs from the same bytes.
 */
class GamesCatalogTest {

    private val idA = "0123456789abcdef0123456789abcdef"
    private val idB = "fedcba9876543210fedcba9876543210"
    private val idC = "aaaabbbbccccddddeeeeffff00001111"
    private val idD = "11112222333344445555666677778888"
    private val idE = "99998888777766665555444433332222"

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
        .put("games", JSONArray().also { array -> games.forEach(array::put) })
        .put("economics", JSONObject().put("entry_payments_enabled", false).put("rewards_enabled", false))

    private fun readable(payload: JSONObject): CatalogSnapshot =
        (parseCatalogEnvelope(payload) as CatalogRead.Readable).snapshot

    private fun firstGame(payload: JSONObject): CatalogGame = readable(payload).games.single()

    // --- the catalog is the server's, and this reader adds nothing ------------------------------

    @Test
    fun `an empty catalog is an empty marketplace, not a failure`() {
        val read = parseCatalogEnvelope(envelope())
        assertTrue(read is CatalogRead.Readable)
        val snapshot = (read as CatalogRead.Readable).snapshot
        assertTrue("no game may be invented to fill an empty catalog", snapshot.games.isEmpty())
        assertFalse(snapshot.entryPaymentsEnabled)
        assertFalse(snapshot.rewardsEnabled)
    }

    @Test
    fun `exactly the published games the service returned are listed, and nothing else`() {
        // The service returns published games only. Two rows in, two games out.
        val two = readable(envelope(ownerHosted(id = idA, name = "Signal Run"), ownerHosted(id = idB, name = "Tide")))
        assertEquals(listOf("Signal Run", "Tide").sorted(), two.games.map { it.name }.sorted())
        assertEquals(2, two.games.size)

        // Five in, five out: the list is whatever the catalog holds, not a size this app expects.
        val five = readable(
            envelope(
                ownerHosted(id = idA, name = "A", publishedAt = 1),
                ownerHosted(id = idB, name = "B", publishedAt = 2),
                ownerHosted(id = idC, name = "C", publishedAt = 3),
                ownerHosted(id = idD, name = "D", publishedAt = 4),
                ownerHosted(id = idE, name = "E", publishedAt = 5),
            ),
        )
        assertEquals(5, five.games.size)
    }

    @Test
    fun `a game the catalog does not list is not listed here, whatever the app knows about it`() {
        // Nothing about chess or grid exists in this reader: no name, no id, no fallback row. The only way
        // a game appears is as a row the service sent, which is what makes "unpublished" mean "not shown".
        val empty = readable(envelope())
        assertTrue(empty.games.none { it.name.contains("Chess", ignoreCase = true) })
        assertTrue(empty.games.none { it.name.contains("Grid", ignoreCase = true) })

        val one = readable(envelope(ownerHosted(name = "Signal Run")))
        assertEquals(listOf("Signal Run"), one.games.map { it.name })
    }

    // --- what a tap may do ------------------------------------------------------------------------

    @Test
    fun `a healthy owner-hosted server is the only owner-hosted address that opens`() {
        val game = firstGame(envelope(ownerHosted(status = "healthy")))
        val verdict = game.launchVerdict(NativeGameScreensForTest.none)
        assertTrue(verdict is LaunchVerdict.External)
        assertEquals("https://games.example/signal", (verdict as LaunchVerdict.External).url)
    }

    @Test
    fun `a server nobody has checked is not permission to open it`() {
        // The defect this replaces: an absent or unrecognised status was read as "nothing says it is down",
        // and a tap handed the player's browser to an address the platform had never reached.
        val unchecked = firstGame(envelope(ownerHosted(status = null)))
        assertEquals(CatalogEndpointStatus.UNKNOWN, unchecked.endpointStatus)
        val verdict = unchecked.launchVerdict(NativeGameScreensForTest.none)
        assertTrue("an unchecked server must not be opened", verdict is LaunchVerdict.NotOffered)
        assertTrue((verdict as LaunchVerdict.NotOffered).reason.contains("confirmed answering"))
    }

    @Test
    fun `an unrecognised status is not read as healthy and is not opened`() {
        val game = firstGame(envelope(ownerHosted(status = "something_new")))
        assertEquals(CatalogEndpointStatus.UNKNOWN, game.endpointStatus)
        assertEquals("Not checked yet", endpointStatusLabel(game.endpointStatus))
        assertTrue(game.launchVerdict(NativeGameScreensForTest.none) is LaunchVerdict.NotOffered)
    }

    @Test
    fun `a server known to be down says why and carries no action`() {
        val game = firstGame(envelope(ownerHosted(status = "unavailable")))
        val verdict = game.launchVerdict(NativeGameScreensForTest.none)
        assertEquals(LaunchVerdict.NotOffered("Not answering"), verdict)
    }

    @Test
    fun `an owner-hosted game whose address was refused is not offered`() {
        val game = firstGame(envelope(ownerHosted(endpoint = "http://games.example/signal")))
        assertNull("a plain http address is never kept", game.endpoint)
        val verdict = game.launchVerdict(NativeGameScreensForTest.none)
        assertEquals(LaunchVerdict.NotOffered("The owner registered no usable address"), verdict)
    }

    @Test
    fun `an ultranet-hosted game is shown but says it does not run here`() {
        val row = ownerHosted().put("hosting_model", "ultranet_hosted")
        val game = firstGame(envelope(row))
        assertEquals(CatalogHosting.ULTRANET_HOSTED, game.hosting)
        // Its registered address is not a place this platform sends players: it hosts the game itself.
        assertNull("an endpoint on our own game is not a link", game.endpoint)
        assertEquals(
            LaunchVerdict.NotOffered("Not available on Android yet"),
            game.launchVerdict(NativeGameScreensForTest.none),
        )
    }

    @Test
    fun `a published game this build carries a screen for opens inside the app`() {
        val game = firstGame(envelope(ownerHosted(status = null)))
        val verdict = game.launchVerdict(mapOf(idA to "ultra-chess"))
        assertEquals(LaunchVerdict.InApp("ultra-chess"), verdict)
    }

    // --- addresses ---------------------------------------------------------------------------------

    @Test
    fun `an endpoint carrying credentials is refused`() {
        assertNull(acceptedEndpoint("https://user:secret@games.example/signal"))
        assertEquals("https://games.example/signal", acceptedEndpoint("https://games.example/signal"))
    }

    @Test
    fun `an endpoint that is not https, has no host, or is absurdly long is refused`() {
        assertNull(acceptedEndpoint("http://games.example/signal"))
        assertNull(acceptedEndpoint("javascript:alert(1)"))
        assertNull(acceptedEndpoint("https://"))
        assertNull(acceptedEndpoint("   "))
        assertNull(acceptedEndpoint("https://games.example/" + "a".repeat(300)))
    }

    // --- rows that cannot be trusted are dropped ---------------------------------------------------

    @Test
    fun `a row without a usable id or name is dropped`() {
        val badId = ownerHosted(id = "not-a-game-id")
        val nameless = ownerHosted(id = idB).put("name", "   ")
        val games = readable(envelope(ownerHosted(), badId, nameless)).games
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
        assertTrue(parseCatalogEnvelope(JSONObject().put("success", true).put("economics", JSONObject())) is CatalogRead.Unreadable)
        // `games` of the wrong type is not an empty catalog either.
        assertTrue(parseCatalogEnvelope(JSONObject().put("games", "none")) is CatalogRead.Unreadable)
        assertTrue(parseCatalogEnvelope(JSONObject().put("games", JSONObject())) is CatalogRead.Unreadable)
    }

    // --- types are checked, not coerced -----------------------------------------------------------

    @Test
    fun `a name or id that is not a string drops the row, it is not stringified`() {
        val numericName = ownerHosted(id = idA).put("name", 12345)
        val numericId = ownerHosted(id = idB).put("game_id", 98765)
        val read = parseCatalogEnvelope(envelope(numericName, numericId, ownerHosted(id = idC, name = "Real")))
        val games = (read as CatalogRead.Readable).snapshot.games
        assertEquals("only the row with both strings survives", 1, games.size)
        assertEquals("Real", games.single().name)
    }

    @Test
    fun `a number that arrives as a string is not a number`() {
        val game = firstGame(
            envelope(
                ownerHosted().put("chain_id", "3").put("published_at", "1766000000").put("endpoint_checked_at", "1"),
            ),
        )
        assertNull("chain 3 is not the string 3", game.chainId)
        assertNull("a published date is a number or it is unknown", game.publishedAt)
        assertNull(game.endpointCheckedAt)
    }

    @Test
    fun `a number that is negative, fractional or beyond exact range is refused`() {
        assertNull(firstGame(envelope(ownerHosted().put("chain_id", -1))).chainId)
        assertNull(firstGame(envelope(ownerHosted().put("chain_id", 1.5))).chainId)
        assertNull(firstGame(envelope(ownerHosted().put("published_at", 9_007_199_254_740_992.0))).publishedAt)
        assertEquals(3L, firstGame(envelope(ownerHosted().put("chain_id", 3))).chainId)
    }

    @Test
    fun `a boolean that arrives as a string or a number is not true`() {
        val stringly = firstGame(envelope(ownerHosted().put("results_verified", "true")))
        assertFalse("a string is not a verdict the service made", stringly.resultsVerified)
        val numeric = firstGame(envelope(ownerHosted(id = idB).put("results_verified", 1)))
        assertFalse(numeric.resultsVerified)
        val real = firstGame(envelope(ownerHosted(id = idC).put("results_verified", true)))
        assertTrue(real.resultsVerified)
    }

    @Test
    fun `a text field of the wrong type becomes its default, never its string form`() {
        val game = firstGame(
            envelope(ownerHosted().put("description", 42).put("category", 7).put("hosting_model", 1).put("token_model", true)),
        )
        assertEquals("", game.description)
        assertEquals("other", game.category)
        assertEquals(CatalogHosting.UNKNOWN, game.hosting)
        assertEquals("unknown", game.tokenModel)
    }

    @Test
    fun `economics flags are only read from booleans`() {
        val stringly = readable(
            envelope(ownerHosted()).put(
                "economics",
                JSONObject().put("entry_payments_enabled", "true").put("rewards_enabled", 1),
            ),
        )
        assertFalse("a deployment does not enable payments by sending a string", stringly.entryPaymentsEnabled)
        assertFalse(stringly.rewardsEnabled)

        val noEconomics = readable(JSONObject().put("games", JSONArray()).put("economics", "false"))
        assertFalse(noEconomics.entryPaymentsEnabled)
        assertFalse(noEconomics.rewardsEnabled)
    }

    @Test
    fun `a row that is not an object is dropped, not read as a game`() {
        val payload = envelope(ownerHosted())
        (payload.getJSONArray("games")).put("just-a-string")
        assertEquals(1, readable(payload).games.size)
    }

    // --- order and wording -------------------------------------------------------------------------

    @Test
    fun `newest first, and a draft without a date does not jump to the top`() {
        val older = ownerHosted(id = idA, name = "Older", publishedAt = 1_700_000_000)
        val newer = ownerHosted(id = idB, name = "Newer", publishedAt = 1_800_000_000)
        val undated = ownerHosted(id = idC, name = "Undated", publishedAt = null)
        val games = readable(envelope(older, undated, newer)).games
        assertEquals(listOf("Newer", "Older", "Undated"), games.map { it.name })
    }

    @Test
    fun `the combined ULTRA model states each half instead of one flat off`() {
        // A single "off" would be false whenever one half is on, which is the case this wording exists for.
        assertEquals("ULTRA entry + rewards", tokenLabel("entry_and_reward", entryPaymentsEnabled = true, rewardsEnabled = true))
        assertEquals(
            "ULTRA entry enabled — rewards not enabled",
            tokenLabel("entry_and_reward", entryPaymentsEnabled = true, rewardsEnabled = false),
        )
        assertEquals(
            "ULTRA entry declared — not enabled, rewards enabled",
            tokenLabel("entry_and_reward", entryPaymentsEnabled = false, rewardsEnabled = true),
        )
        assertEquals(
            "ULTRA entry + rewards declared — not enabled",
            tokenLabel("entry_and_reward", entryPaymentsEnabled = false, rewardsEnabled = false),
        )
    }

    @Test
    fun `a declared ULTRA model is never shown as an enabled one`() {
        assertEquals("ULTRA rewards declared — not enabled", tokenLabel("reward", false, false))
        assertEquals("ULTRA rewards for verified wins", tokenLabel("reward", false, true))
        assertEquals("ULTRA entry declared — payments not enabled", tokenLabel("entry", false, false))
        assertEquals("ULTRA entry payment", tokenLabel("entry", true, false))
        assertEquals("Free to play", tokenLabel("none", false, false))
        assertEquals("ULTRA usage not reported", tokenLabel("unknown", true, true))
    }

    // --- the runtime behind a listing ---------------------------------------------------------------

    private fun rewardsBlock(
        enabled: Boolean = true,
        source: String = "policy",
        units: Long = 30,
    ): JSONObject = JSONObject()
        .put("enabled", enabled)
        .put("units", units)
        .put("eligible", "win")
        .put("per_player_per_day", 1)
        .put("per_game_per_day", 500)
        .put("policy_version", 1)
        .put("source", source)

    private fun runtimeBlock(
        game: String = "grid",
        unit: String = "a completed 10-board set",
        verification: String = "native",
        verified: Boolean = true,
        rewards: JSONObject = rewardsBlock(),
        pool: JSONObject? = JSONObject()
            .put("game_id", idB)
            .put("funded", 500_000)
            .put("reserved", 0)
            .put("paid", 0)
            .put("available", 500_000),
        terms: String? = TERMS,
    ): JSONObject = JSONObject()
        .put("game_id", idB)
        .put("game", game)
        .put("unit", unit)
        .put("chain_id", 1)
        .put("verification", verification)
        .put("verified", verified)
        .put("rewards", rewards)
        .apply {
            pool?.let { put("pool", it) }
            terms?.let { put("terms", it) }
        }

    private fun listingWith(runtime: JSONObject?): CatalogGame = firstGame(
        envelope(
            ownerHosted()
                .put("results_verified", false)
                .apply { runtime?.let { put("runtime", it) } },
        ),
    )

    @Test
    fun `the runtime is read as its own object and keeps its own id`() {
        val game = listingWith(runtimeBlock())
        val runtime = game.runtime
        assertTrue("the block is read, not dropped", runtime != null)
        assertEquals("the runtime id, not the listing id", idB, runtime!!.gameId)
        assertNotEquals(game.gameId, runtime.gameId)
        assertEquals("grid", runtime.game)
        assertEquals("a completed 10-board set", runtime.unit)
        assertEquals("native", runtime.verification)
        assertTrue(runtime.verified)
        assertEquals(30L, runtime.rewards.units)
        assertEquals(1L, runtime.rewards.perPlayerPerDay)
        assertEquals(500L, runtime.rewards.perGamePerDay)
        assertEquals("policy", runtime.rewards.source)
        assertEquals(500_000L, runtime.pool?.available)
        assertEquals(TERMS, runtime.terms)
    }

    @Test
    fun `the runtime's reward state replaces the model the listing declares`() {
        // The row declares `token_model: reward` while the deployment flag says rewards are off. The runtime is what
        // pays, so its state is the one shown — reading only the row is how a paying game read as "not enabled".
        val snapshot = readable(envelope(ownerHosted().put("runtime", runtimeBlock())))
        val game = snapshot.games.single()
        assertFalse("the deployment flag is still off in this fixture", snapshot.rewardsEnabled)
        assertEquals("Free to enter · 30 base units per eligible result", tokenLabelFor(game, snapshot))
    }

    @Test
    fun `a declared-but-disabled rail is stated as disabled, and a missing policy as missing`() {
        val disabled = listingWith(
            runtimeBlock(rewards = rewardsBlock(enabled = false)),
        )
        assertEquals(
            "Free to enter · ULTRA rewards declared, disabled on this deployment",
            runtimeTokenLabel(disabled.runtime!!),
        )
        val none = listingWith(
            runtimeBlock(rewards = rewardsBlock(enabled = false, source = "platform", units = 0)),
        )
        assertEquals("Free to enter · ULTRA rewards not enabled on this deployment", runtimeTokenLabel(none.runtime!!))
    }

    @Test
    fun `verification comes from the runtime, not from the declared scheme`() {
        // The listing says results are not verified; the runtime says the engine judges this game.
        val native = listingWith(runtimeBlock())
        assertFalse("the row itself reports no verifier", native.resultsVerified)
        assertEquals("verified natively", verificationLabel(native))

        val adapter = listingWith(runtimeBlock(game = "chess", unit = "an eligible result", verification = "adapter"))
        assertEquals("results verified", verificationLabel(adapter))

        val unapproved = listingWith(runtimeBlock(verification = "adapter", verified = false))
        assertEquals("verifier not approved", verificationLabel(unapproved))

        val drift = listingWith(runtimeBlock(verified = false))
        assertEquals("engine identity differs", verificationLabel(drift))
    }

    @Test
    fun `a game the service does not run falls back to what its row declares`() {
        val plain = listingWith(null)
        assertNull(plain.runtime)
        assertEquals("not independently verified", verificationLabel(plain))
    }

    @Test
    fun `the pool line states available against funded, grouped as the website groups it`() {
        val pool = listingWith(runtimeBlock()).runtime!!.pool!!
        assertEquals("500,000 of 500,000 available", poolLabel(pool))
    }

    @Test
    fun `a runtime without its game or unit, or without readable terms, is dropped`() {
        for (broken in listOf(
            runtimeBlock(game = ""),
            runtimeBlock(unit = "   "),
            runtimeBlock(rewards = JSONObject().put("enabled", true).put("source", "policy")),
            runtimeBlock(verification = "something_new"),
        )) {
            val game = listingWith(broken)
            assertNull("half a block is not terms", game.runtime)
            // The declared model is used instead, which for this fixture is the reward model with rewards off.
            assertEquals("not independently verified", verificationLabel(game))
        }
    }
}

private const val TERMS =
    "30 base units for an eligible win (a completed 10-board set), up to 1 per player and 500 per game per UTC day."

/** The shipped native map is empty; tests pass their own so the rule can be exercised both ways. */
private object NativeGameScreensForTest {
    val none: Map<String, String> = emptyMap()
}
