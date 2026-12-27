package cc.ultranet.ultraverse.ui.games

import cc.ultranet.ultraverse.data.CatalogRead
import cc.ultranet.ultraverse.data.LaunchVerdict
import cc.ultranet.ultraverse.data.launchVerdict
import cc.ultranet.ultraverse.data.parseCatalogEnvelope
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * The one map that lets a published catalog row open a screen this build carries.
 *
 * A catalog id is a listing, not an identity: the platform decides which listings exist, and the phone
 * decides only whether it has a screen for the game behind one. That is why this is a map from the
 * catalog's own `game_id` and never a list of names, and why a row the catalog does not publish stays
 * unopenable however much of the game the build contains.
 *
 * The row below is the one the deployed catalog answers with (2026-12-12): UltraGrid, UltraNet-hosted,
 * free, no endpoint, results not verified. If the owner republishes it under another id, this test is
 * where the phone learns about it — the failure says which id stopped resolving.
 */
class NativeGameScreensTest {

    /** The id the deployed catalog publishes the game under, written out rather than referenced. */
    private val ultraGridCatalogId = "b32ac38661adf4ef7ed5c39213a03af1"

    /**
     * The listing Ultra Chess is published under, from `website/src/lib/builtin-games.ts`.
     *
     * Written out for the same reason: if the owner republishes chess under another id, this is where the
     * phone learns about it, and the failure names the id that stopped resolving.
     */
    private val ultraChessCatalogId = "3ad5f0381149fa50cf608fa87c4e5b48"

    private val ultraChessRow: JSONObject = JSONObject()
        .put("game_id", ultraChessCatalogId)
        .put("chain_id", 3)
        .put("name", "UltraChess")
        .put("description", "Board")
        .put("category", "other")
        .put("hosting_model", "ultranet_hosted")
        .put("token_model", "none")
        .put("endpoint", JSONObject.NULL)
        .put("results_verified", true)
        .put("published_at", 1_797_073_166L)
        .put("endpoint_status", JSONObject.NULL)
        .put("endpoint_source", "unknown")

    private val ultraGridRow: JSONObject = JSONObject()
        .put("game_id", ultraGridCatalogId)
        .put("chain_id", 1)
        .put("name", "UltraGrid")
        .put("description", "A competitive game creating grid in the shortest way")
        .put("category", "other")
        .put("hosting_model", "ultranet_hosted")
        .put("token_model", "none")
        .put("endpoint", JSONObject.NULL)
        .put("results_verified", false)
        .put("published_at", 1_797_073_166L)
        .put("endpoint_status", JSONObject.NULL)
        .put("endpoint_source", "unknown")

    /** The catalog as the service sends it, read the way the app reads it — no shortcuts. */
    private fun gamesOf(vararg rows: JSONObject) =
        (
            parseCatalogEnvelope(
                JSONObject()
                    .put("success", true)
                    .put("games", JSONArray().also { array -> rows.forEach(array::put) })
                    .put("economics", JSONObject().put("entry_payments_enabled", false).put("rewards_enabled", false)),
            ) as CatalogRead.Readable
            ).snapshot.games

    @Test
    fun `the published ultraGrid listing opens the grid screen this build carries`() {
        val game = gamesOf(ultraGridRow).single()

        assertEquals("UltraGrid", game.name)
        assertEquals(
            LaunchVerdict.InApp(NativeGameScreens.GRID),
            game.launchVerdict(NativeGameScreens.published),
        )
    }

    @Test
    fun `a listing the catalog does not publish stays unopened, whatever the build contains`() {
        // The same game under an id nobody published. The build carries the screen; the catalog does not
        // list the row, so a name that matches is not permission to offer it.
        val stranger = JSONObject(ultraGridRow.toString()).put("game_id", "0123456789abcdef0123456789abcdef")

        assertEquals(
            LaunchVerdict.NotOffered("Not available on Android yet"),
            gamesOf(stranger).single().launchVerdict(NativeGameScreens.published),
        )
    }

    @Test
    fun `the published ultraChess listing opens the chess screen this build carries`() {
        val game = gamesOf(ultraChessRow).single()

        assertEquals("UltraChess", game.name)
        assertEquals(
            LaunchVerdict.InApp(NativeGameScreens.CHESS),
            game.launchVerdict(NativeGameScreens.published),
        )
    }

    @Test
    fun `the map is exactly the two published ids, and a screen id is never a catalog id`() {
        assertEquals(
            mapOf(
                ultraGridCatalogId to NativeGameScreens.GRID,
                ultraChessCatalogId to NativeGameScreens.CHESS,
            ),
            NativeGameScreens.published,
        )
        // A screen id is never a catalog id, so neither game can be reached by its own local name.
        assertNull(NativeGameScreens.published[NativeGameScreens.CHESS])
        assertNull(NativeGameScreens.published[NativeGameScreens.GRID])
    }
}
