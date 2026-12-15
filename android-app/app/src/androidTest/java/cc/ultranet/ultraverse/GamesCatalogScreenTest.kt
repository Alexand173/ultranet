package cc.ultranet.ultraverse

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.games.GamesScreen
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The Games directory against the catalog the service actually sends.
 *
 * The rule under test is the one thing this app may not decide for itself: which games exist. Every list
 * below comes from the fake service, so a row that is not in the answer cannot appear, and the number of
 * rows is never a number the app assumes. The states are kept apart on purpose — an empty marketplace, an
 * unreachable service and an unreadable answer are three different things to tell a player, and only one of
 * them means "no games".
 */
@RunWith(AndroidJUnit4::class)
class GamesCatalogScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private lateinit var server: FakeGamesServer
    private lateinit var api: UltraNetGamesApi

    /** Every wait covers a real round trip on a software-rendered emulator. */
    private val WAIT_MS = 20_000L

    @Before
    fun start() {
        server = FakeGamesServer()
        api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 3_000, readTimeoutMillis = 5_000)
    }

    @After
    fun stop() = server.close()

    private fun showDirectory() {
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                GamesScreen(onBack = {}, onOpen = {}, walletAddress = null, gamesApi = api)
            }
        }
    }

    private fun tagExists(tag: String): Boolean = runCatching {
        compose.onNodeWithTag(tag).assertExists()
        true
    }.getOrDefault(false)

    private fun textExists(text: String, substring: Boolean = false): Boolean = runCatching {
        compose.onNodeWithText(text, substring = substring).assertExists()
        true
    }.getOrDefault(false)

    private fun catalogReads(): Int = server.requests.count { it.path.endsWith("/explore") }

    // --- A. published games are listed, exactly -----------------------------------------------

    @Test
    fun twoPublishedGamesAreListedAndOnlyThoseTwo() {
        server.handler = { 200 to FakeGamesServer.catalogOf(2) }
        showDirectory()

        compose.waitUntil(WAIT_MS) { textExists("2 PUBLISHED") }
        compose.onNodeWithText("Game 1").assertExists()
        compose.onNodeWithText("Game 2").assertExists()
        compose.onNodeWithText("Game 3").assertDoesNotExist()
    }

    @Test
    fun fivePublishedGamesAreAllListed() {
        server.handler = { 200 to FakeGamesServer.catalogOf(5) }
        showDirectory()

        compose.waitUntil(WAIT_MS) { textExists("5 PUBLISHED") }
        for (index in 1..5) compose.onNodeWithText("Game $index").assertExists()
        compose.onNodeWithText("Game 6").assertDoesNotExist()
    }

    // --- B. an empty catalog is an empty marketplace, not a failure ----------------------------

    @Test
    fun anEmptyCatalogSaysNoPublishedGamesAvailable() {
        // The deployed service answers exactly this today: connected, and zero published games.
        showDirectory()

        compose.waitUntil(WAIT_MS) { textExists("No published games available") || textExists("Games catalog unavailable") }
        // This test is about the empty answer, so prove the service answered rather than failed.
        compose.onNodeWithTag("games-catalog-empty").assertExists()
        compose.onNodeWithTag("games-catalog-unavailable").assertDoesNotExist()
        compose.onNodeWithText("0 PUBLISHED").assertExists()
    }

    @Test
    fun anEmptyCatalogIsBadgedConnectedAndSaysTheServiceAnswered() {
        // The other half of an empty answer: not only "no games", but "the catalog is reachable". The badge
        // and the sentence must agree with the read that produced them.
        showDirectory()

        compose.waitUntil(WAIT_MS) { textExists("No published games available") }
        compose.onNodeWithTag("games-catalog-card").assertExists()
        compose.onNodeWithTag("games-catalog-status").assertTextEquals("Connected")
        compose.onNodeWithText("The Games catalog is connected and responding", substring = true).assertExists()
    }

    @Test
    fun anUnreachableCatalogIsNeverBadgedAsConnected() {
        server.handler = { 503 to """{"success":false,"code":"unavailable","message":"maintenance"}""" }
        showDirectory()

        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-unavailable") }
        compose.onNodeWithTag("games-catalog-status").assertTextEquals("Offline")
        compose.onNodeWithText("Connected").assertDoesNotExist()
        // And no count at all: "0 PUBLISHED" is a statement about the marketplace, which an outage cannot make.
        compose.onNodeWithTag("games-catalog-count").assertDoesNotExist()
    }

    // --- C. an unavailable catalog is never shown as an empty one ------------------------------

    @Test
    fun anUnreachableCatalogSaysUnavailableAndNeverEmpty() {
        server.handler = { 503 to """{"success":false,"code":"unavailable","message":"maintenance"}""" }
        showDirectory()

        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-unavailable") }
        compose.onNodeWithText("Games catalog unavailable").assertExists()
        compose.onNodeWithText("No published games available").assertDoesNotExist()
        compose.onNodeWithTag("games-catalog-retry").assertExists()
    }

    @Test
    fun retryReadsTheCatalogAgainAndShowsWhatCameBack() {
        server.handler = { 500 to "<html>no</html>" }
        showDirectory()
        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-unavailable") }
        assertEquals("the catalog was read once", 1, catalogReads())

        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(name = "Signal Run")) }
        compose.onNodeWithTag("games-catalog-retry").performClick()

        compose.waitUntil(WAIT_MS) { textExists("Signal Run") }
        assertEquals("the retry is a second read, not a redraw", 2, catalogReads())
        compose.onNodeWithTag("games-catalog-unavailable").assertDoesNotExist()
    }

    // --- wrong types are safe, and never become games -------------------------------------------

    @Test
    fun anAnswerWithWrongTypesIsUnavailableRatherThanEmpty() {
        // Rows arrived; none of them can be read. Claiming "no games are published" from that would be a
        // statement about the marketplace made out of bytes this app could not parse.
        server.handler = {
            200 to """{"success":true,"games":[{"game_id":123,"name":5},{"game_id":"${"a".repeat(32)}","name":null}]}"""
        }
        showDirectory()

        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-unavailable") }
        compose.onNodeWithText("No published games available").assertDoesNotExist()
    }

    @Test
    fun oneUnreadableRowIsDroppedAndTheRestStand() {
        server.handler = {
            200 to FakeGamesServer.catalog(
                FakeGamesServer.row(name = "Readable"),
                """{"game_id":123,"name":"Numeric id"}""",
                """{"game_id":"${"b".repeat(32)}"}""",
            )
        }
        showDirectory()

        compose.waitUntil(WAIT_MS) { textExists("Readable") }
        compose.onNodeWithText("Numeric id").assertDoesNotExist()
        compose.onNodeWithText("1 PUBLISHED").assertExists()
    }

    // --- what a row may do ------------------------------------------------------------------------

    @Test
    fun anOwnerHostedGameWhoseServerIsNotCheckedHasNoLaunch() {
        // The defect this replaces: an unobserved server was read as "nothing says it is down" and the row
        // opened the player's browser at an address the platform had never reached.
        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(status = "unknown")) }
        showDirectory()

        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsNotEnabled()
        compose.onNodeWithText("confirmed answering", substring = true).assertExists()
    }

    @Test
    fun aCheckedAndAnsweringServerIsOffered() {
        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(status = "healthy")) }
        showDirectory()

        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsEnabled()
        compose.onNodeWithText("Not answering").assertDoesNotExist()
    }

    @Test
    fun aServerThatIsDownSaysWhyAndIsNotOffered() {
        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.row(status = "unavailable")) }
        showDirectory()

        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsNotEnabled()
        compose.onNodeWithText("Not answering", substring = true).assertExists()
    }

    @Test
    fun anUltraNetHostedGameSaysItDoesNotRunOnAndroidYet() {
        server.handler = {
            200 to FakeGamesServer.catalog(FakeGamesServer.row(hosting = "ultranet_hosted", endpoint = null))
        }
        showDirectory()

        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-row-0123456789abcdef0123456789abcdef") }
        compose.onNodeWithTag("games-catalog-row-0123456789abcdef0123456789abcdef").assertIsNotEnabled()
        compose.onNodeWithText("Not available on Android yet", substring = true).assertExists()
    }

    @Test
    fun thePublishedUltraGridListingIsOfferedAndOpensTheGridItShipsWith() {
        // The defect this covers: the platform published UltraGrid, the build carries its screen, and the
        // row was still refused as "Not available on Android yet" because no catalog id resolved to it. The
        // row below is the service's own answer, so the app is read against production, not against a shape
        // invented for the test.
        server.handler = { 200 to FakeGamesServer.catalog(FakeGamesServer.ultraGridRow()) }
        var opened: String? = null
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                GamesScreen(onBack = {}, onOpen = { opened = it }, walletAddress = null, gamesApi = api)
            }
        }

        val row = "games-catalog-row-${FakeGamesServer.ULTRA_GRID_CATALOG_GAME_ID}"
        compose.waitUntil(WAIT_MS) { tagExists(row) }
        compose.onNodeWithTag(row).assertIsEnabled()
        compose.onNodeWithText("Not available on Android yet").assertDoesNotExist()
        compose.onNodeWithTag(row).performClick()

        assertEquals("the published listing opens the screen this build carries", "ultragrid", opened)
    }

    // --- no hardcoded game list --------------------------------------------------------------------

    @Test
    fun theGamesThisAppCarriesAreNotListedWhileTheCatalogDoesNotPublishThem() {
        showDirectory()
        compose.waitUntil(WAIT_MS) { tagExists("games-catalog-empty") }

        // The directory used to open with these two, whether or not the platform had published them. A game
        // the app happens to contain is not a game the catalog offers.
        compose.onNodeWithTag("games-entry-ultra-chess").assertDoesNotExist()
        compose.onNodeWithTag("games-entry-ultragrid").assertDoesNotExist()
        compose.onNodeWithText("Ultra Chess").assertDoesNotExist()
        compose.onNodeWithText("UltraGrid").assertDoesNotExist()
    }

    @Test
    fun everyRowCarriesTheCatalogItsOwnDataAndNoMore() {
        server.handler = {
            200 to FakeGamesServer.catalog(
                FakeGamesServer.row(name = "Signal Run", category = "puzzle", status = "healthy"),
            )
        }
        showDirectory()

        compose.waitUntil(WAIT_MS) { textExists("Signal Run") }
        // Category, hosting, chain and the declared ULTRA model, in the same words the website uses.
        compose.onNodeWithText("Puzzle", substring = true).assertExists()
        compose.onNodeWithText("Owner-hosted", substring = true).assertExists()
        compose.onNodeWithText("AppChain #1", substring = true).assertExists()
        compose.onNodeWithText("ULTRA rewards declared — not enabled", substring = true).assertExists()
        compose.onNodeWithContentDescription("Open", substring = true).assertDoesNotExist()
    }
}
