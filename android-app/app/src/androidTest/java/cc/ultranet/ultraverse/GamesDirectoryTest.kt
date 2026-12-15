package cc.ultranet.ultraverse

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The Applications tile opens the Games directory, and the directory lists the catalog — not the games this
 * app happens to carry.
 *
 * This runs against the deployed service (the app's own base URL, as every screen test does), so it does not
 * assert how many games are published: that number is the owner's to change. What it does assert is the rule
 * that does not depend on the number — no built-in game is ever offered as available just because the app
 * contains it.
 */
@RunWith(AndroidJUnit4::class)
class GamesDirectoryTest {
    @get:Rule
    val compose = createEmptyComposeRule()

    private var scenario: ActivityScenario<MainActivity>? = null

    @After
    fun close() = scenario?.close() ?: Unit

    private fun tagExists(tag: String): Boolean = runCatching {
        compose.onNodeWithTag(tag).assertExists()
        true
    }.getOrDefault(false)

    private fun textExists(text: String, substring: Boolean = false): Boolean = runCatching {
        compose.onNodeWithText(text, substring = substring).assertExists()
        true
    }.getOrDefault(false)

    private fun openDirectory() {
        scenario = ActivityScenario.launch(MainActivity::class.java)
        compose.waitUntil(30_000) { tagExists("ultraverse-home") }
        compose.onNodeWithTag("ultraverse-home").performScrollToIndex(6)
        compose.onNodeWithContentDescription("Games. Supported path.", substring = true).performClick()
        compose.waitUntil(30_000) { textExists("PUBLISHED", substring = true) }
    }

    @Test
    fun theTileOpensTheDirectoryAndItStopsLoading() {
        openDirectory()
        // Whichever the service answers, the screen leaves the loading state and says one of the three
        // things a catalog can come to rather than sitting on a spinner.
        compose.waitUntil(30_000) { !tagExists("games-catalog-loading") }
        compose.onNodeWithTag("games-catalog-loading").assertDoesNotExist()
    }

    @Test
    fun anUnpublishedGameIsNotOfferedJustBecauseThisAppCarriesIt() {
        openDirectory()
        compose.waitUntil(30_000) { !tagExists("games-catalog-loading") }

        // Neither of the screens this build contains may appear as an available game while the catalog does
        // not publish it. The app is not the source of truth about what exists.
        compose.onNodeWithTag("games-entry-ultra-chess").assertDoesNotExist()
        compose.onNodeWithTag("games-entry-ultragrid").assertDoesNotExist()
    }

    @Test
    fun thePublishedGamesOpenTheScreenThisBuildCarries() {
        openDirectory()
        compose.waitUntil(30_000) { !tagExists("games-catalog-loading") }

        // UltraGrid is the row the deployed catalog answers with. It must be tappable — the screen the build
        // carries for it is the published-id map, and an empty map left this row saying it was not available.
        val row = compose.onNodeWithTag("games-catalog-row-${FakeGamesServer.ULTRA_GRID_CATALOG_GAME_ID}")
        row.assertIsEnabled()
        compose.onNodeWithText("Not available on Android yet", substring = true).assertDoesNotExist()
        row.performClick()

        // The grid screen replaces the directory: its own day region, or the line it shows while the chain's
        // last anchor is read. Either proves the tap opened the game rather than nothing.
        compose.waitUntil(30_000) { tagExists("grid-day") || textExists("Reading the chain's last anchor…") }
        compose.onNodeWithTag("games-catalog-card").assertDoesNotExist()
    }

    @Test
    fun backFromTheDirectoryReturnsToTheApplicationsGroup() {
        openDirectory()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitUntil(15_000) { tagExists("ultraverse-home") }
    }
}
