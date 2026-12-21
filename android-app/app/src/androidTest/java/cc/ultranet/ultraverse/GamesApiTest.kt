package cc.ultranet.ultraverse

import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.data.AnswerTurn
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.Move
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/** The client's contract with the games service: what it sends, and how each kind of answer is told apart. */
@RunWith(AndroidJUnit4::class)
class GamesApiTest {
    private lateinit var server: FakeGamesServer
    private lateinit var api: UltraNetGamesApi
    private val address = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"

    @Before
    fun start() {
        server = FakeGamesServer()
        api = UltraNetGamesApi(server.baseUrl, connectTimeoutMillis = 3_000, readTimeoutMillis = 5_000)
    }

    @After
    fun stop() = server.close()

    @Test
    fun aGridAnswerIsSentAsTheDocumentedBodyAndAWinIsParsed() = runBlocking {
        server.handler = { 200 to FakeGamesServer.win() }
        val result = api.submitGridAnswer(address, "2026-11-16", 3, listOf(AnswerTurn(9, 2), AnswerTurn(5, 1)))
        val win = (result as GamesResult.Ok).value
        assertTrue(win.win && win.verified)
        assertEquals("rewarded", win.outcome)
        assertEquals(10L, win.rewardUnits)
        assertEquals(5, win.grid?.moves)

        val sent = server.posts("/grid/answers").single()
        assertEquals("/api/games/grid/answers", sent.path)
        val body = JSONObject(sent.body)
        assertEquals(address, body.getString("address"))
        assertEquals("2026-11-16", body.getString("date"))
        assertEquals(3, body.getInt("level"))
        assertEquals(2, body.getJSONArray("answer").length())
        assertEquals(9, body.getJSONArray("answer").getJSONObject(0).getInt("cell"))
        assertEquals(2, body.getJSONArray("answer").getJSONObject(0).getInt("turns"))
    }

    @Test
    fun aChessResultCarriesTheModeThePliesAndTheGameId() = runBlocking {
        server.handler = { 200 to FakeGamesServer.win(game = "chess", reward = 100) }
        val result = api.submitChessResult(address, "11111111-2222-3333-4444-555555555555", "anti", 31)
        val win = (result as GamesResult.Ok).value
        assertFalse("a chess result is not proven by the server", win.verified)
        val body = JSONObject(server.posts("/chess/results").single().body)
        assertEquals("anti", body.getString("mode"))
        assertEquals("player_win", body.getString("result"))
        assertEquals(31, body.getInt("plies"))
        assertEquals("11111111-2222-3333-4444-555555555555", body.getString("game_id"))
        // No game to hand over, so the request claims none. The service records the win unproven.
        assertFalse(body.has("payload"))
    }

    @Test
    fun aChessWinCarriesTheGameWhenTheAppHasOne() = runBlocking {
        server.handler = { 200 to FakeGamesServer.win(game = "chess", reward = 100) }
        api.submitChessResult(address, "g".repeat(20), "classic", 7, "010203000000")
        val body = JSONObject(server.posts("/chess/results").single().body)
        assertEquals("010203000000", body.getString("payload"))
    }

    @Test
    fun aChessResultCarriesThePayloadAndNeverAReplay() = runBlocking {
        server.handler = { 200 to FakeGamesServer.win(game = "chess", reward = 100) }
        // e2e4 e7e5, encoded by the same builder the screen calls, so the bytes on the wire are the ones under test.
        val moves = listOf(Move(52, 36), Move(12, 28))
        val payload = payloadHex(ChessMode.Classic, startFen = null, moves = moves)
        assertNotNull("a classic game must be describable", payload)

        api.submitChessResult(address, "11111111-2222-3333-4444-555555555555", "classic", 2, payload)

        val body = JSONObject(server.posts("/chess/results").single().body)
        assertEquals(2, body.getInt("plies"))
        assertEquals("the payload travels exactly as it was built", payload, body.getString("payload"))
        // The header the format fixes: version 1, AppChain 3, a claimed win.
        assertTrue(body.getString("payload").startsWith("010203000000"))
        // Lowercase hex of bytes, not a `chess/v1` string: the service reads bytes and refuses anything else.
        assertTrue(
            "the payload is hex of bytes",
            body.getString("payload").all { it in "0123456789abcdef" } && body.getString("payload").length > 12,
        )
        assertFalse("the retired chess/v1 field must not be on the wire", body.has("replay"))
    }

    @Test
    fun theSessionTravelsWithTheRequestOnlyWhileItIsValid() = runBlocking {
        server.handler = { 200 to FakeGamesServer.win(game = "chess", reward = 100) }

        api.submitChessResult(address, "g".repeat(20), "classic", 2)
        assertNull(server.posts("/chess/results").last().header("X-Wallet-Session"))

        api.session.adopt("token-abc", System.currentTimeMillis() / 1000 + 600)
        api.submitChessResult(address, "g".repeat(20), "classic", 2)
        assertEquals("token-abc", server.posts("/chess/results").last().header("X-Wallet-Session"))
    }

    @Test
    fun aRuleIsRefusedNotUnavailableAndKeepsItsNumbers() = runBlocking {
        server.handler = { 400 to FakeGamesServer.refusal("date_mismatch", "that is not today", ""","server_date":"2026-11-16"""") }
        val refused = api.submitGridAnswer(address, "2026-11-15", 0, emptyList()) as GamesResult.Refused
        assertEquals("date_mismatch", refused.code)
        assertEquals("2026-11-16", refused.serverDate)

        server.handler = { 429 to FakeGamesServer.refusal("below_minimum", "below", ""","available_units":30,"min_withdraw_units":100""") }
        val below = api.withdraw(address) as GamesResult.Refused
        assertEquals(30L, below.availableUnits)
        assertEquals(100L, below.minimumUnits)
    }

    @Test
    fun aServerThatSaysItIsDisabledIsStillTheServersAnswer() = runBlocking {
        server.handler = { 503 to FakeGamesServer.refusal("service_disabled", "not accepting") }
        val result = api.submitChessResult(address, "g".repeat(20), "classic", 40)
        assertEquals("service_disabled", (result as GamesResult.Refused).code)
    }

    @Test
    fun aDeadServerIsUnavailable() = runBlocking {
        val port = server.baseUrl
        server.close()
        val result = UltraNetGamesApi(port, connectTimeoutMillis = 1_000, readTimeoutMillis = 1_000).wallet(address)
        assertTrue(result is GamesResult.Unavailable)
    }

    @Test
    fun somethingThatIsNotOursIsUnavailableNotATrustedAnswer() = runBlocking {
        server.handler = { 200 to "<html>captive portal</html>" }
        assertTrue(api.wallet(address) is GamesResult.Unavailable)
        // Valid JSON that lacks the fields we rely on is also not trusted.
        server.handler = { 200 to """{"success":true}""" }
        assertTrue(api.wallet(address) is GamesResult.Unavailable)
    }

    @Test
    fun aWalletAndAPayoutAreParsedWithTheirDetails() = runBlocking {
        val payout = FakeGamesServer.payout(state = "submitted", amount = 110, hash = "cd".repeat(32))
        server.handler = { request ->
            if (request.path.contains("/wallet/")) 200 to FakeGamesServer.wallet(available = 0, paid = 200, openPayout = payout.removePrefix("""{"success":true,""").let { "{$it" })
            else 200 to payout
        }
        val wallet = (api.wallet(address) as GamesResult.Ok).value
        assertEquals(0L, wallet.availableUnits)
        assertEquals(200L, wallet.paidUnits)
        assertFalse(wallet.canWithdraw)
        assertEquals("submitted", wallet.openPayout?.state)
        assertTrue(wallet.openPayout!!.isOpen)
        assertEquals(listOf("grid", "chess"), wallet.today.map { it.game })
        assertEquals(1L, wallet.today[0].recorded)

        val confirmed = (api.payout("ab".repeat(16)) as GamesResult.Ok).value
        assertEquals("cd".repeat(32), confirmed.transactionHash)
        assertNull(FakeGamesServer.wallet().let { JSONObject(it).optJSONObject("open_payout") })
    }

    @Test
    fun theWithdrawRequestNamesOnlyTheAddress() = runBlocking {
        server.handler = { 200 to FakeGamesServer.payout() }
        api.withdraw(address)
        val body = JSONObject(server.posts("/withdraw").single().body)
        assertEquals(setOf("address"), body.keys().asSequence().toSet())
        assertEquals(address, body.getString("address"))
    }

    // --- the Random start the service issues -----------------------------------------------------

    private val randomFen = "nrbbrkqn/pppppppp/8/8/8/8/PPPPPPPP/NRBBRKQN w - - 0 1"

    private fun startAnswer(day: String, fen: String, reused: Boolean, issuedAt: Long): String =
        """{"success":true,"day":"$day","fen":"$fen","reused":$reused,"issued_at":$issuedAt}"""

    @Test
    fun aRandomStartIsRequestedForThisWalletAndItsAnswerIsThePosition() = runBlocking {
        server.handler = { 200 to startAnswer("2026-12-21", randomFen, reused = false, issuedAt = 1_797_876_000L) }
        api.session.adopt("token-abc", System.currentTimeMillis() / 1000 + 600)

        val start = (api.requestChessStart(address) as GamesResult.Ok).value
        assertEquals("2026-12-21", start.day)
        assertEquals(randomFen, start.fen)
        assertFalse(start.reused)

        val sent = server.posts("/chess/start").single()
        assertEquals("/api/games/chess/start", sent.path)
        assertEquals(setOf("address"), JSONObject(sent.body).keys().asSequence().toSet())
        assertEquals(address, JSONObject(sent.body).getString("address"))
        assertEquals(
            "the start is filed against the wallet the session proves",
            "token-abc",
            sent.header("X-Wallet-Session"),
        )
    }

    @Test
    fun askingTwiceGetsTheSamePositionAndTheServiceSaysItWasAlreadyIssued() = runBlocking {
        var calls = 0
        server.handler = {
            calls += 1
            val reused = calls > 1
            200 to startAnswer("2026-12-21", randomFen, reused, issuedAt = 1_797_876_000L)
        }

        val first = (api.requestChessStart(address) as GamesResult.Ok).value
        val second = (api.requestChessStart(address) as GamesResult.Ok).value

        assertEquals("the position a game was played from cannot change", first.fen, second.fen)
        assertFalse("the first ask is the one that issued it", first.reused)
        assertTrue("the second ask is handed the same position", second.reused)
        assertEquals("the client asks twice rather than inventing a position", 2, server.posts("/chess/start").size)
    }

    @Test
    fun aStartIssuedOnANewDayIsANewPosition() = runBlocking {
        val tomorrowFen = "nrbbqrkn/pppppppp/8/8/8/8/PPPPPPPP/NRBBQRKN w - - 0 1"
        var calls = 0
        server.handler = {
            calls += 1
            if (calls == 1) {
                200 to startAnswer("2026-12-21", randomFen, reused = false, issuedAt = 1_797_876_000L)
            } else {
                200 to startAnswer("2026-12-22", tomorrowFen, reused = false, issuedAt = 1_797_962_400L)
            }
        }

        val first = (api.requestChessStart(address) as GamesResult.Ok).value
        val next = (api.requestChessStart(address) as GamesResult.Ok).value

        assertEquals("2026-12-21", first.day)
        assertEquals("2026-12-22", next.day)
        assertNotEquals("a new UTC day is a new position", first.fen, next.fen)
        // Nothing is cached on the phone: each day's board is the answer the service gave for that day.
    }

    @Test
    fun aStartTheServiceRefusesIsItsSentenceAndNotAHandMadeBoard() = runBlocking {
        api.session.adopt("stale-token", System.currentTimeMillis() / 1000 + 600)
        server.handler = { 401 to FakeGamesServer.refusal("auth_required", "sign in with your wallet first") }

        val refused = api.requestChessStart(address) as GamesResult.Refused
        assertEquals("auth_required", refused.code)
        assertEquals("sign in with your wallet first", refused.message)
        assertNull("a refused token is dropped rather than sent again", api.session.current())
    }

    @Test
    fun aReportFromAnotherPositionKeepsTheServicesRefusal() = runBlocking {
        // The service compares the payload's FEN with the one it issued. The app's job is to carry the refusal to the
        // player, not to translate it into a win or into an outage.
        server.handler = {
            409 to FakeGamesServer.refusal(
                "answer_refused",
                "the payload's start is not the position the service issued for this wallet today",
            )
        }
        val refused = api.submitChessResult(address, "g".repeat(20), "random", 40, "010203000000") as GamesResult.Refused
        assertEquals("answer_refused", refused.code)
        assertTrue(refused.message.contains("not the position the service issued"))
    }
}
