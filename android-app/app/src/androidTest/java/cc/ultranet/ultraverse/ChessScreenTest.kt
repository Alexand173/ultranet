package cc.ultranet.ultraverse

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.ui.chess.ChessScreen
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The game as a player meets it: the board, the three modes, a move that lands, the computer answering, and
 * New game clearing the plate.
 *
 * The screen is composed directly. It used to be reached through the Games directory, but that directory is
 * now the published catalog and Ultra Chess is not published — so a test that walked through it would be
 * asserting the catalogue, not the game. The game itself is unchanged and is what these tests are about.
 */
@RunWith(AndroidJUnit4::class)
class ChessScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private fun openChess() {
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                ChessScreen(onBack = {})
            }
        }
        compose.waitUntil(15_000) { tagExists("chess-board") }
    }

    @Test
    fun theBoardOpensWithAllThreeModes() {
        openChess()
        compose.onNodeWithText("Ultra Chess").assertExists()
        compose.onNodeWithTag("chess-mode-Classic").assertExists()
        compose.onNodeWithTag("chess-mode-Random").assertExists()
        compose.onNodeWithTag("chess-mode-AntiChess").assertExists()
        compose.onNodeWithText("Your move").assertExists()
        // The pieces are real nodes with a spoken address, not a bitmap.
        compose.onNodeWithContentDescription("e2, white pawn", substring = true).assertExists()
        compose.onNodeWithContentDescription("e8, black king", substring = true).assertExists()
    }

    @Test
    fun aPawnMoveLandsAndTheComputerReplies() {
        openChess()
        compose.onNodeWithContentDescription("e2, white pawn", substring = true).performClick()
        compose.onNodeWithContentDescription("e4, empty", substring = true).performClick()

        compose.waitUntil(10_000) { textExists("Last move e2–e4") }
        // The opponent answers, which advances the move counter to Black's reply.
        compose.waitUntil(30_000) { textExists("Move 2") }
        compose.waitUntil(30_000) { textExists("Your move") }
    }

    @Test
    fun switchingModeMidGameAsksBeforeAbandoningThePosition() {
        openChess()
        compose.onNodeWithContentDescription("e2, white pawn", substring = true).performClick()
        compose.onNodeWithContentDescription("e4, empty", substring = true).performClick()
        compose.waitUntil(10_000) { textExists("Last move e2–e4") }

        compose.onNodeWithTag("chess-mode-AntiChess").performClick()
        compose.waitUntil(5_000) { textExists("Start Anti-Chess?") }
        compose.onNodeWithText("Start").performClick()

        compose.waitUntil(5_000) { !textExists("Last move e2–e4") }
        compose.onNodeWithText("Anti-Chess · you are White").assertExists()
    }

    @Test
    fun newGameClearsThePlate() {
        openChess()
        compose.onNodeWithContentDescription("e2, white pawn", substring = true).performClick()
        compose.onNodeWithContentDescription("e4, empty", substring = true).performClick()
        compose.waitUntil(10_000) { textExists("Last move e2–e4") }

        compose.onNodeWithText("New game").performClick()
        compose.waitUntil(5_000) { !textExists("Last move e2–e4") }
        compose.onNodeWithText("Move 1").assertExists()
        compose.onNodeWithContentDescription("e2, white pawn", substring = true).assertExists()
    }

    /** Choosing Anti-Chess tells the player what changed, and the warning is absent until a capture is forced. */
    @Test
    fun antiChessStatesTheRulesThatDecideIt() {
        openChess()
        // Nothing can be taken on the opening position, so the compulsory-capture line is not shown at all.
        compose.onNodeWithTag("chess-forced-capture").assertDoesNotExist()

        compose.onNodeWithTag("chess-mode-AntiChess").performClick()
        compose.waitUntil(5_000) { textExists("Anti-Chess · you are White") }

        compose.onNodeWithText("Capture is compulsory", substring = true).assertExists()
        compose.onNodeWithText("losing every piece", substring = true).assertExists()
        compose.onNodeWithTag("chess-mode-note").assertExists()
    }

    private fun tagExists(tag: String): Boolean = runCatching {
        compose.onNodeWithTag(tag).assertExists()
        true
    }.getOrDefault(false)

    private fun textExists(text: String): Boolean = runCatching {
        compose.onNodeWithText(text).assertExists()
        true
    }.getOrDefault(false)
}
