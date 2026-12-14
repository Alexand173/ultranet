package cc.ultranet.ultraverse

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.data.DayCompletion
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.data.WinReport
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.ChessRules
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessWin
import cc.ultranet.ultraverse.ui.games.GamesSigner
import cc.ultranet.ultraverse.ui.games.GamesScreen
import cc.ultranet.ultraverse.ui.games.formatUnits
import cc.ultranet.ultraverse.ui.games.rewardNote
import cc.ultranet.ultraverse.ui.games.submitChessReward
import cc.ultranet.ultraverse.ui.games.submitGridReward
import cc.ultranet.ultraverse.ui.grid.practiceDay
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** What the player is told about a win and about their balance, and that the app never promises more than the server said. */
@RunWith(AndroidJUnit4::class)
class GamesRewardsTest {
    @get:Rule
    val compose = createComposeRule()

    private lateinit var server: FakeGamesServer
    private lateinit var api: UltraNetGamesApi
    private val address = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"
    private val VALID_TOKEN = "token-from-the-service"

    @Before
    fun start() {
        server = FakeGamesServer()
        api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 3_000, readTimeoutMillis = 5_000)
    }

    @After
    fun stop() = server.close()

    private fun report(
        outcome: String? = "rewarded",
        verified: Boolean = true,
        win: Boolean = true,
        message: String? = null,
        reward: Long = 10,
        completion: DayCompletion? = null,
    ) = GamesResult.Ok(
        WinReport("grid", win, verified, outcome, reward, null, message, false, reward, null, completion),
    )

    @Test
    fun unitsAreFormattedWithSixDecimalsAndNoRounding() {
        assertEquals("0.000010", formatUnits(10))
        assertEquals("0.000100", formatUnits(100))
        assertEquals("1.000000", formatUnits(1_000_000))
        assertEquals("1209.981001", formatUnits(1_209_981_001))
    }

    @Test
    fun aRewardedGridWinSaysItWasCheckedByTheServer() {
        val note = rewardNote(report())
        assertTrue(note.positive)
        assertEquals("Test reward: +10 units (0.000010 \$ULTRA) credited. Checked by the server.", note.text)
    }

    @Test
    fun aRewardedChessWinSaysPlainlyThatThePhoneReportedIt() {
        val note = rewardNote(report(verified = false, reward = 100))
        assertTrue(note.positive)
        assertTrue(note.text.startsWith("Test reward: +100 units (0.000100 \$ULTRA) credited."))
        assertTrue(note.text.contains("reported by your phone"))
        assertFalse(note.text.contains("Checked by the server"))
    }

    @Test
    fun aRecordedWinShowsTheServersOwnReasonAndIsNotGoodNews() {
        val note = rewardNote(report(outcome = "recorded", message = "You have collected today's rewarded wins for this game. Your win is recorded.", reward = 0))
        assertFalse(note.positive)
        assertEquals("You have collected today's rewarded wins for this game. Your win is recorded.", note.text)
    }

    @Test
    fun theTenthAnswerReportsTheDayAndNotTheLevel() {
        // The level itself pays nothing, but the day it finished did: the note must be about the day.
        val note = rewardNote(
            report(
                outcome = "recorded",
                message = "A level does not pay on its own.",
                reward = 0,
                completion = DayCompletion(30, "rewarded", null, null),
            ),
        )
        assertTrue(note.positive)
        assertTrue(note.text.contains("+30 units"))
        assertTrue(note.text.contains("0.000030 \$ULTRA"))
        assertTrue(note.text.contains("game's pool"))
        assertFalse(note.text.contains("A level does not pay"))
    }

    @Test
    fun aFinishedDayThatWasNotPaidSaysSoWithTheServersReason() {
        val note = rewardNote(
            report(
                outcome = "recorded",
                reward = 0,
                completion = DayCompletion(0, "recorded", "pool_low", "The rewards pool is low."),
            ),
        )
        assertFalse(note.positive)
        assertTrue(note.text.contains("All ten boards are recorded"))
        assertTrue(note.text.contains("The rewards pool is low."))
    }

    @Test
    fun anAnswerTheServerDoesNotCountIsExplainedNotHidden() {
        val note = rewardNote(report(win = false, outcome = null, reward = 0))
        assertFalse(note.positive)
        assertTrue(note.text.contains("did not count it"))
    }

    @Test
    fun aWrongPhoneClockIsExplainedWithTheServersDate() {
        val note = rewardNote(GamesResult.Refused("date_mismatch", "x", serverDate = "2026-11-16"))
        assertTrue(note.text.contains("2026-11-16"))
        assertTrue(note.text.contains("clock"))
        assertFalse(note.retryable)
    }

    @Test
    fun anOutageOffersToSendAgainAndOnlyAnOutage() {
        val outage = rewardNote(GamesResult.Unavailable("down"))
        assertTrue(outage.retryable)
        assertTrue(outage.text.contains("not recorded"))
        assertTrue(rewardNote(GamesResult.Refused("service_disabled", "paused")).retryable)
        assertFalse(rewardNote(GamesResult.Refused("answer_refused", "bad tile")).retryable)
        assertFalse(rewardNote(report(outcome = "recorded", message = "m")).retryable)
    }

    @Test
    fun aChessWinCarriesThePayloadTheScreenBuilt() = runBlocking {
        server.handler = { 200 to FakeGamesServer.win(game = "chess", reward = 100) }
        // A result is sent signed: the session stands in for the sign-in the screen performs.
        api.session.adopt("token-for-the-test", System.currentTimeMillis() / 1000 + 600)
        val win = matingWin()

        val note = submitChessReward(api, address, win)
        assertTrue("the reward the server reported is the one shown", note.positive)

        val body = JSONObject(server.posts("/chess/results").single().body)
        assertEquals(win.plies, body.getInt("plies"))
        assertEquals("classic", body.getString("mode"))
        assertEquals("player_win", body.getString("result"))
        assertEquals("the payload travels exactly as the screen built it", win.payloadHex, body.getString("payload"))
        assertTrue("version 1, AppChain 3, a claimed win", body.getString("payload").startsWith("010203000000"))
        assertFalse("the retired chess/v1 field must not be on the wire", body.has("replay"))
    }

    /** The eleven-ply mate, as the screen would report it: the evidence travels with the win. */
    private fun matingWin(): ChessWin {
        var position = ChessPosition.standard()
        val moves = mutableListOf<Move>()
        for (name in listOf("g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7")) {
            val move = ChessRules.legalMoves(position, ChessMode.Classic).first { uci(it) == name }
            moves += move
            position = ChessRules.apply(position, move)
        }
        // The standard start, so the payload carries no FEN — the same choice the screen makes.
        return ChessWin("g".repeat(20), ChessMode.Classic, moves.size, payloadHex(ChessMode.Classic, null, moves))
    }

    /** `GAMES_REQUIRE_PLAYER_AUTH=true`: a result needs the session header, and the login routes do not. */
    private fun requireSession(token: String) {
        server.handler = { request ->
            val last = request.path.substringAfterLast('/')
            if (last == "challenge" || last == "verify" || request.header("X-Wallet-Session") == token) {
                200 to FakeGamesServer.win(game = "chess", reward = 100)
            } else {
                401 to FakeGamesServer.refusal("auth_required", "sign in with your wallet first")
            }
        }
    }

    @Test
    fun withoutASessionTheResultIsRefusedAndNoTokenIsInvented() = runBlocking {
        requireSession(VALID_TOKEN)
        val note = submitChessReward(api, address, matingWin())

        // Without a session and without a wallet to sign one, nothing goes out: no anonymous fallback.
        assertFalse("a refusal is not a reward", note.positive)
        assertTrue("the player is told to sign in", note.text.contains("Sign in", ignoreCase = true))
        assertTrue("no request was sent", server.posts("/chess/results").isEmpty())
    }

    @Test
    fun aWalletThatCannotSignSendsNothing() = runBlocking {
        // A locked wallet is a signer that answers null; the challenge is never verified and no result goes out.
        server.handler = { request ->
            val last = request.path.substringAfterLast('/')
            if (last == "challenge") 200 to """{"success":true,"challenge_id":"c","address":"$address","purpose":"play","issued_at":1,"expires_at":2,"digest":"${"00".repeat(32)}"}"""
            else 200 to FakeGamesServer.win(game = "chess", reward = 100)
        }
        val locked = GamesSigner(publicKeyHex = "ab".repeat(1900 + 12)) { null }

        val note = submitChessReward(api, address, matingWin(), locked)

        assertFalse("a win nobody signed is not sent", note.positive)
        assertTrue("no result was sent", server.posts("/chess/results").isEmpty())
        assertTrue("the player is told to unlock", note.text.contains("unlock", ignoreCase = true) || note.text.contains("Sign in", ignoreCase = true))
    }

    @Test
    fun withAValidSessionThePayloadPasses() = runBlocking {
        requireSession(VALID_TOKEN)
        api.session.adopt(VALID_TOKEN, System.currentTimeMillis() / 1000 + 600)
        val win = matingWin()

        val note = submitChessReward(api, address, win)

        assertTrue(note.positive)
        val sent = server.posts("/chess/results").single()
        assertEquals(VALID_TOKEN, sent.header("X-Wallet-Session"))
        // Parsed, not string-matched: Android's org.json writes `/` as `\/`, which the service reads back as the same
        // JSON. Asserting on the parsed body checks the contract rather than one encoder's escaping.
        val body = JSONObject(sent.body)
        assertEquals("the bytes the screen built are the bytes on the wire", win.payloadHex, body.getString("payload"))
        assertEquals(win.plies, body.getInt("plies"))
    }

    @Test
    fun anInvalidOrExpiredSessionIsRefusedAndDropped() = runBlocking {
        requireSession(VALID_TOKEN)

        // A token the service does not know: refused, and dropped, so it is never retried.
        api.session.adopt("not-the-service-token", System.currentTimeMillis() / 1000 + 600)
        assertFalse(submitChessReward(api, address, matingWin()).positive)
        assertNull("a refused token is dropped rather than retried", api.session.current())

        // A token the service issued, already expired: nothing is sent at all.
        val before = server.posts("/chess/results").size
        api.session.adopt(VALID_TOKEN, 1)
        assertFalse(submitChessReward(api, address, matingWin()).positive)
        assertEquals("an expired token produces no request", before, server.posts("/chess/results").size)
    }

    @Test
    fun noRequestIsMadeForAPracticeDayOrWithoutAWallet() = runBlocking {
        val practice = practiceDay("2026-11-16", "offline", ByteArray(32) { 0x11 })
        assertEquals("Practice puzzles are not rewarded.", submitGridReward(api, address, practice, 0, emptyList()).text)
        val official = cc.ultranet.ultraverse.ui.grid.GridDay(
            "2026-11-16",
            1,
            ByteArray(32),
            null,
            true,
            null,
            player = ByteArray(32) { 0x22 },
        )
        assertEquals("Create a wallet to be credited for wins.", submitGridReward(api, null, official, 0, emptyList()).text)
        assertEquals("Create a wallet to be credited for wins.", submitChessReward(api, null, ChessWin("g".repeat(20), ChessMode.Classic, 40, null)).text)
        assertTrue("nothing may be sent in these cases", server.requests.isEmpty())
    }

    @Test
    fun aTooShortChessGameIsNotSentAndSaysWhy() = runBlocking {
        val note = submitChessReward(api, address, ChessWin("g".repeat(20), ChessMode.Classic, 9, null))
        assertTrue(note.text.contains("at least 10 plies"))
        assertTrue(server.requests.isEmpty())
        server.handler = { 200 to FakeGamesServer.win(game = "chess", reward = 100) }
        api.session.adopt("token-for-the-test", System.currentTimeMillis() / 1000 + 600)
        assertTrue(submitChessReward(api, address, ChessWin("g".repeat(20), ChessMode.AntiChess, 10, null)).positive)
        assertEquals(1, server.posts("/chess/results").size)
    }

    /**
     * The game travels with the win, which is what lets the service replay it on the referee. An Anti-Chess
     * win travels without one: `result/v1` cannot describe the variant, so a referee reading it would apply
     * the standard rules and refuse a win that really happened.
     */
    @Test
    fun aWinCarriesTheGameAndAnAntiWinSaysSoByItsAbsence() = runBlocking {
        server.handler = { 200 to FakeGamesServer.win(game = "chess", reward = 100) }
        // Signed or not at all: without a session these submissions would be refused before anything was sent.
        api.session.adopt("token-for-the-test", System.currentTimeMillis() / 1000 + 600)
        assertTrue(submitChessReward(api, address, ChessWin("g".repeat(20), ChessMode.Classic, 40, "010203000000")).positive)
        val sent = server.posts("/chess/results").single()
        assertEquals("010203000000", JSONObject(sent.body).getString("payload"))

        server.requests.clear()
        assertTrue(submitChessReward(api, address, ChessWin("h".repeat(20), ChessMode.AntiChess, 40)).positive)
        val anti = server.posts("/chess/results").single()
        assertFalse("no referee reads the variant", JSONObject(anti.body).has("payload"))
    }

    // --- the Rewards card in the Games directory ---------------------------------------------

    private fun showGames(walletAddress: String?) {
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                GamesScreen(onBack = {}, onOpen = {}, walletAddress = walletAddress, gamesApi = api)
            }
        }
    }

    /** Every wait covers a real network round trip on a software-rendered emulator; five seconds is not a budget. */
    private val WAIT_MS = 20_000L

    private fun nodeExists(tag: String): Boolean = runCatching {
        compose.onNodeWithTag(tag).assertExists()
        true
    }.getOrDefault(false)

    private fun textExists(text: String, substring: Boolean = false): Boolean = runCatching {
        compose.onNodeWithText(text, substring = substring).assertExists()
        true
    }.getOrDefault(false)

    @Test
    fun theCardShowsTheServersBalanceAndTodaysCounts() {
        server.handler = { 200 to FakeGamesServer.wallet(available = 110) }
        showGames(address)
        compose.waitUntil(10_000) { textExists("0.000110 \$ULTRA") }
        compose.onNodeWithText("Today: UltraGrid 2 rewarded (+1 recorded) · Ultra Chess 1 rewarded").assertIsDisplayed()
        compose.onNodeWithTag("rewards-withdraw").assertIsEnabled()
        // The disclaimer is always on screen: these are small test rewards, and chess is reported by the phone.
        compose.onNodeWithText("chess results are reported by your phone", substring = true).assertExists()
        assertEquals("/api/games/wallet/$address", server.requestsExceptCatalog().first().path)
    }

    @Test
    fun withdrawingAsksFirstThenQueuesOnceAndShowsTheOpenPayout() {
        var queued = false
        server.handler = { request ->
            when {
                request.method == "POST" && request.path.endsWith("/withdraw") -> {
                    queued = true
                    200 to FakeGamesServer.payout()
                }
                queued -> 200 to FakeGamesServer.wallet(available = 0, openPayout = FakeGamesServer.payout().removePrefix("""{"success":true,""").let { "{$it" })
                else -> 200 to FakeGamesServer.wallet(available = 110)
            }
        }
        showGames(address)
        compose.waitUntil(10_000) { textExists("0.000110 \$ULTRA") }
        compose.onNodeWithTag("rewards-withdraw").performClick()

        // Wait for the node that is about to be clicked, not for a sentence: a dialog's text can be laid out a
        // frame before its button exists, and clicking in that window is the race this test kept losing.
        compose.waitUntil(WAIT_MS) { nodeExists("rewards-withdraw-confirm") }
        compose.onNodeWithText("The network fee is paid by the rewards wallet, not by you.", substring = true).assertExists()
        assertTrue("asking is not withdrawing", server.posts("/withdraw").isEmpty())

        compose.onNodeWithTag("rewards-withdraw-confirm").performClick()
        // The app's observable effect is the request the service received. Waiting for it before reading the note
        // removes the second race: the sentence can appear while the POST is still on its way.
        compose.waitUntil(WAIT_MS) { server.posts("/withdraw").size == 1 }
        compose.waitUntil(WAIT_MS) { textExists("queued", substring = true) }
        assertEquals(1, server.posts("/withdraw").size)
        val body = org.json.JSONObject(server.posts("/withdraw").single().body)
        assertEquals(address, body.getString("address"))
    }

    @Test
    fun belowTheMinimumTheButtonIsOffAndTheMinimumIsStated() {
        server.handler = { 200 to FakeGamesServer.wallet(available = 30, canWithdraw = false) }
        showGames(address)
        compose.waitUntil(10_000) { textExists("0.000030 \$ULTRA") }
        compose.onNodeWithTag("rewards-withdraw").assertIsNotEnabled()
        // The threshold is stated whether or not the button is on, so the reader knows what is missing.
        compose.onNodeWithText("Minimum withdrawal: 0.000100 \$ULTRA.").assertExists()
        compose.onNodeWithTag("rewards-connection").assertExists()
    }

    @Test
    fun pausedPayoutsAreSaidToBePausedAndTheBalanceSafe() {
        server.handler = { 200 to FakeGamesServer.wallet(available = 110, canWithdraw = false, paused = true) }
        showGames(address)
        compose.waitUntil(10_000) { textExists("Withdrawals are paused right now.", substring = true) }
        compose.onNodeWithText("Your balance is safe and stays yours.", substring = true).assertExists()
    }

    @Test
    fun withoutAWalletTheCardInvitesOneAndAsksTheServerNothing() {
        showGames(null)
        compose.waitUntil(5_000) { textExists("Create a wallet to collect rewards.") }
        // The published catalog is a public read and is asked whether or not a wallet exists — that is what makes
        // the Games directory useful before anyone signs in. What must not happen without a wallet is a wallet,
        // session or result request: this asserts the card, not the whole screen.
        assertTrue(server.requestsExceptCatalog().isEmpty())
    }

    @Test
    fun anUnreachableServerSaysSoAndOffersToTryAgain() {
        server.handler = { 200 to "<html>no</html>" }
        showGames(address)
        compose.waitUntil(10_000) { textExists("Rewards are unavailable right now.") }
        server.handler = { 200 to FakeGamesServer.wallet(available = 110) }
        compose.onNodeWithText("Try again").performClick()
        compose.waitUntil(10_000) { textExists("0.000110 \$ULTRA") }
    }

    @Test
    fun aRefusalIsBadgedRefusedAndNeverOffline() {
        // The service answered and said no. That is not an outage, so the badge must not report one — the card
        // body quotes the service's own reason instead.
        //
        // Only the wallet read is refused: the catalog answers normally. A handler that refuses everything puts
        // the same sentence in the catalog card as well, and "find this text" then means two nodes, not one.
        server.handler = { request ->
            if (request.path.endsWith("/explore")) {
                200 to FakeGamesServer.emptyCatalog()
            } else {
                200 to FakeGamesServer.refusal("unknown_address", "No rewards are recorded for this address")
            }
        }
        showGames(address)

        compose.waitUntil(WAIT_MS) { textExists("No rewards are recorded for this address") }
        compose.onNodeWithTag("rewards-connection").assertTextEquals("Refused")
        // The catalog is unaffected by a rewards refusal, and must not borrow its wording.
        compose.onNodeWithTag("games-catalog-status").assertTextEquals("Connected")
    }

    @Test
    fun aWalletWithNoSessionIsBadgedNoWalletRatherThanOffline() {
        // Nothing was asked, so nothing failed: a phone without a wallet has no connection state to report.
        showGames(null)
        compose.waitUntil(5_000) { textExists("Create a wallet to collect rewards.") }
        compose.onNodeWithTag("rewards-connection").assertTextEquals("No wallet")
    }
}
