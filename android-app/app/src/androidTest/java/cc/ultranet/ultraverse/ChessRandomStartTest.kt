package cc.ultranet.ultraverse

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessScreen
import cc.ultranet.ultraverse.ui.chess.ChessStartOutcome
import cc.ultranet.ultraverse.ui.chess.ChessWin
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
import cc.ultranet.ultraverse.wallet.GameEventSigner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Random starts where the service says it starts.
 *
 * The screen used to shuffle its own back rank, which meant the position a "Random" game was played from was the
 * player's choice — and the service, which now issues and remembers the position, refuses a result that names a
 * different one. These tests are the client half of that: the board is drawn from the issued FEN, the FEN travels
 * back with the win, and a start that does not arrive leaves the standard board alone.
 *
 * The issued FEN here is a mate in one, not a shuffled back rank: the point is that the *board* is whatever came
 * back, and a position with a move that ends the game lets the reported payload be read without playing forty plies.
 */
@RunWith(AndroidJUnit4::class)
class ChessRandomStartTest {
    @get:Rule
    val compose = createComposeRule()

    private val wins = mutableListOf<ChessWin>()
    private val asked = mutableListOf<Int>()

    /** White to move and Ra8 is mate, with the king on a square the standard position does not have it on. */
    private val issuedFen = "6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1"

    private fun show(outcome: ChessStartOutcome) {
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                ChessScreen(
                    onBack = {},
                    onPlayerWin = { wins.add(it) },
                    onRequestRandomStart = {
                        asked += 1
                        outcome
                    },
                )
            }
        }
        compose.waitUntil(15_000) { tagExists("chess-board") }
    }

    @Test
    fun theBoardIsThePositionTheServiceIssuedAndTheWinCarriesItBack() {
        show(ChessStartOutcome.Issued(issuedFen, "2026-12-21", reused = false))
        compose.onNodeWithTag("chess-mode-Random").performClick()
        compose.waitUntil(10_000) { textExists("Random start for 2026-12-21, issued by the service.") }

        // The board is the issued position: an empty a8 and the king on e1, which the standard start does not have.
        compose.onNodeWithContentDescription("a8, empty", substring = true).assertExists()
        compose.onNodeWithContentDescription("a1, white rook", substring = true).assertExists()
        compose.onNodeWithContentDescription("e1, white king", substring = true).assertExists()

        // Ra8 is mate, so the win is reported at once — from this position, not from a shuffle the screen made.
        compose.onNodeWithContentDescription("a1, white rook", substring = true).performClick()
        compose.onNodeWithContentDescription("a8, empty", substring = true).performClick()
        compose.waitUntil(10_000) { wins.isNotEmpty() }

        val win = wins.single()
        assertEquals(ChessMode.Random, win.mode)
        assertEquals("the service asked once", 1, asked.size)
        val hex = win.payloadHex
        assertNotNull("a Random win the referee can read carries its game", hex)
        assertEquals("FEN_START: the issued position travels", "01", hex!!.substring(22, 24))
        assertTrue(
            "and it is the position the service issued",
            hex.contains(GameEventSigner.toHex(issuedFen.toByteArray())),
        )
    }

    @Test
    fun aStartAlreadyIssuedTodayIsTheSameBoardAndSaysSo() {
        show(ChessStartOutcome.Issued(issuedFen, "2026-12-21", reused = true))
        compose.onNodeWithTag("chess-mode-Random").performClick()
        compose.waitUntil(10_000) {
            textExists("Random start for 2026-12-21: the position already issued to this wallet today.")
        }
        // The same position as the first ask: a game that was played from it is still the game being continued.
        compose.onNodeWithContentDescription("a8, empty", substring = true).assertExists()
        compose.onNodeWithContentDescription("e1, white king", substring = true).assertExists()
        assertEquals(1, asked.size)
    }

    @Test
    fun aRefusedStartLeavesTheStandardBoardAndSaysWhy() {
        show(ChessStartOutcome.Refused("no Random start was issued to this wallet today; ask for one before playing"))
        compose.onNodeWithTag("chess-mode-Random").performClick()
        compose.waitUntil(10_000) {
            textExists("no Random start was issued to this wallet today; ask for one before playing")
        }

        // Back on Classic, from the standard position: no board is ever drawn from a position nobody issued.
        compose.onNodeWithContentDescription("a8, black rook", substring = true).assertExists()
        compose.onNodeWithContentDescription("e1, white king", substring = true).assertExists()
        compose.onNodeWithText("Classic · you are White").assertExists()
        assertTrue("a refusal is not a game", wins.isEmpty())
    }

    @Test
    fun anUnreachableServiceIsSaidAsAnOutageAndNotAsABoard() {
        show(ChessStartOutcome.Unavailable("The games service did not answer in time."))
        compose.onNodeWithTag("chess-mode-Random").performClick()
        compose.waitUntil(10_000) { textExists("The games service did not answer in time.") }
        compose.onNodeWithContentDescription("a8, black rook", substring = true).assertExists()
        assertTrue(wins.isEmpty())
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
