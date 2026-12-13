package cc.ultranet.ultraverse

import androidx.compose.ui.test.assertContentDescriptionContains
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.RecordedLevel
import cc.ultranet.ultraverse.ui.grid.GridDay
import cc.ultranet.ultraverse.ui.grid.GridProgressStore
import cc.ultranet.ultraverse.ui.grid.GridScreen
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The finished day as the phone shows it, fed from a fixed answer instead of the service.
 *
 * This is the one part of the recorded-day work that needs a screen: the parser and the merge are unit tests,
 * but "the wallet has finished today" has to be visible, has to be written where the next start finds it, and
 * must not be claimed when the service was not asked.
 */
@RunWith(AndroidJUnit4::class)
class GridRecordedDayScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val store by lazy { GridProgressStore(context) }

    private val officialDay = GridDay(
        date = "2026-11-16",
        chainId = 1,
        previousRoot = ByteArray(32) { 0x01 },
        anchorSequence = 1,
        official = true,
        note = null,
        // The board belongs to a wallet; without one the screen only has practice puzzles.
        player = ByteArray(32) { 0x02 },
    )

    @Before
    fun clearProgress() = store.clear()

    @After
    fun clearProgressAfter() = store.clear()

    private fun show(recorded: List<RecordedLevel>?) {
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                GridScreen(
                    onBack = {},
                    dayLoader = { officialDay },
                    progress = store,
                    recordedLoader = { recorded },
                )
            }
        }
        compose.waitUntil(15_000) { tagExists("grid-board") }
    }

    private fun tagExists(tag: String): Boolean = runCatching {
        compose.onNodeWithTag(tag).assertExists()
        true
    }.getOrDefault(false)

    private fun levelIsSelected(level: Int): Boolean = runCatching {
        compose.onNodeWithTag("grid-level-$level").assertContentDescriptionContains("selected", substring = true)
        true
    }.getOrDefault(false)

    @Test
    fun allTenRecordedByTheServiceIsDayCompleteAndStaysKnownWithoutTheService() {
        show((0 until 10).map { RecordedLevel(it, 4) })

        compose.waitUntil(10_000) { tagExists("grid-day-complete") }
        compose.onNodeWithText("The games service holds all ten wins", substring = true).assertExists()
        // The read landed in this phone's store, so the next start needs no network to know the day is done.
        assertEquals("ten levels stored", 10, store.solved(officialDay.progressKey).size)
    }

    @Test
    fun aDayTheServiceCouldNotBeAskedClaimsNothing() {
        show(null)

        compose.onNodeWithTag("grid-day-complete").assertDoesNotExist()
        compose.onNodeWithText("holds all ten wins", substring = true).assertDoesNotExist()
        compose.onNodeWithText("All ten levels are solved on this phone", substring = true).assertDoesNotExist()
    }

    @Test
    fun aPartlyRecordedDayOpensOnTheFirstLevelStillToPlay() {
        show(listOf(RecordedLevel(0, 4), RecordedLevel(1, 5)))

        // Levels one and two are ticked, so the screen must not open on a board that is already done.
        compose.waitUntil(10_000) { levelIsSelected(2) }
        compose.onNodeWithTag("grid-day-complete").assertDoesNotExist()
        assertEquals("two levels known", 2, store.solved(officialDay.progressKey).size)
    }

    @Test
    fun aLevelTheServiceRecordedWithoutACostIsNotTickedWithAnInventedCount() {
        show(listOf(RecordedLevel(0, null)))

        compose.waitUntil(10_000) { tagExists("grid-board") }
        // Nothing was ticked, because "solved in ? turns" would be a number this phone does not have.
        assertEquals("no invented count", 0, store.solved(officialDay.progressKey).size)
        compose.onNodeWithTag("grid-day-complete").assertDoesNotExist()
    }
}
