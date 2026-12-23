package cc.ultranet.ultraverse

import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.data.signIn
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.WalletCrypto
import java.security.SecureRandom
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The live games service, not a fake one.
 *
 * Every other test in this source set answers from [FakeGamesServer], which proves the app's side of the wire and
 * nothing about the service's. This class signs in with a real Dilithium key, asks the service for a Random start and
 * reports a real game, so the receipt it asserts on is the receipt a player would get.
 *
 * The service it talks to is the QA instance on the host's loopback, reached the way an emulator reaches its host:
 * `10.0.2.2`. Nothing here is skipped when the service is missing — an unreachable service is an outage and the test
 * says so, because a test that passes when nothing answered is worse than no test.
 */
@RunWith(AndroidJUnit4::class)
class ChessLiveServiceTest {
    private companion object {
        /** The host's loopback as the emulator sees it; the QA service listens on the host's 127.0.0.1:8095. */
        const val BASE_URL = "http://10.0.2.2:8095/api/games"

        /**
         * A fixed seed, so every run is the same throwaway wallet rather than a new address each time.
         *
         * It is a test key with nothing behind it: no funds, no history, and it is not written anywhere outside this
         * file. The address it derives is printed by the first assertion that needs it.
         */
        val SEED: ByteArray = ByteArray(32) { index -> ((index * 7) + 11).toByte() }

        /** The 11-ply game the test reports: 1. a3 a6 2. h3 h6 3. e4 e5 4. Bc4 Nc6 5. Qh5 Nf6 6. Qxf7#. */
        val MATE_IN_ELEVEN: List<Move> =
            listOf(
                Move(48, 40), // a2-a3
                Move(8, 16), // a7-a6
                Move(55, 47), // h2-h3
                Move(15, 23), // h7-h6
                Move(52, 36), // e2-e4
                Move(12, 28), // e7-e5
                Move(61, 34), // f1-c4
                Move(1, 18), // b8-c6
                Move(59, 31), // d1-h5
                Move(6, 21), // g8-f6
                Move(31, 13), // h5xf7
            )

        /** Eleven plies that end nowhere near a win, for the case where the board disagrees with the claim. */
        val KNIGHT_SHUFFLE: List<Move> =
            listOf(
                Move(62, 45), // g1-f3
                Move(6, 21), // g8-f6
                Move(45, 62), // f3-g1
                Move(21, 6), // f6-g8
                Move(62, 45),
                Move(6, 21),
                Move(45, 62),
                Move(21, 6),
                Move(62, 45),
                Move(6, 21),
                Move(45, 62),
            )
    }

    /** The service, signed in as the throwaway wallet. */
    private class Live(val api: UltraNetGamesApi, val address: String)

    private fun connect(): Live =
        runBlocking {
            val publicKey = NativeDilithium.publicKey(SEED)
            val address = WalletCrypto.toHex(NativeDilithium.sha3_256(publicKey))
            val api = UltraNetGamesApi(baseUrl = BASE_URL)
            // The challenge is signed with the same key the address came from; nothing is faked here.
            when (
                val answer =
                    signIn(api, address, WalletCrypto.toHex(publicKey)) { digest ->
                        NativeDilithium.sign(SEED, digest)
                    }
            ) {
                is GamesResult.Ok -> Live(api, address)
                is GamesResult.Refused ->
                    throw AssertionError(
                        "the service refused the sign-in of $address: ${answer.code} ${answer.message}",
                    )
                is GamesResult.Unavailable ->
                    throw AssertionError("no games service answered at $BASE_URL: ${answer.message}")
            }
        }

    private fun today(): Int = (System.currentTimeMillis() / 86_400_000L).toInt()

    private fun freshGameId(): String =
        ByteArray(16)
            .also(SecureRandom()::nextBytes)
            .joinToString("") { byte -> "%02x".format(byte) }

    @Test
    fun the_service_issues_one_random_start_for_this_wallet_and_reuses_it() {
        val live = connect()
        val first =
            when (val answer = runBlocking { live.api.requestChessStart(live.address) }) {
                is GamesResult.Ok -> answer.value
                is GamesResult.Refused ->
                    throw AssertionError("the start was refused: ${answer.code} ${answer.message}")
                is GamesResult.Unavailable ->
                    throw AssertionError("the start could not be fetched: ${answer.message}")
            }
        // A FEN is eight ranks: anything else is not a position the referee could bind a game to.
        assertEquals(
            "the issued start is not a FEN: ${first.fen}",
            8,
            first.fen.substringBefore(' ').count { it == '/' } + 1,
        )
        assertTrue("the start names no day", first.day.isNotBlank())

        val second =
            when (val answer = runBlocking { live.api.requestChessStart(live.address) }) {
                is GamesResult.Ok -> answer.value
                is GamesResult.Refused ->
                    throw AssertionError("the second start was refused: ${answer.code} ${answer.message}")
                is GamesResult.Unavailable ->
                    throw AssertionError("the second start could not be fetched: ${answer.message}")
            }
        assertEquals("one position per wallet per UTC day", first.fen, second.fen)
        assertTrue("the second answer did not say it was the same deal", second.reused)
    }

    @Test
    fun a_win_the_referee_replays_is_verified_and_not_paid_because_the_pool_is_off() {
        val live = connect()
        val payload =
            payloadHex(ChessMode.Classic, startFen = null, moves = MATE_IN_ELEVEN, day = today())
                ?: throw AssertionError("the app could not describe the game, so there is nothing to verify")
        val gameId = freshGameId()
        val report =
            when (
                val answer =
                    runBlocking {
                        live.api.submitChessResult(
                            live.address,
                            gameId,
                            "classic",
                            MATE_IN_ELEVEN.size,
                            payload,
                        )
                    }
            ) {
                is GamesResult.Ok -> answer.value
                is GamesResult.Refused ->
                    throw AssertionError("the win was refused: ${answer.code} ${answer.message}")
                is GamesResult.Unavailable ->
                    throw AssertionError("the report never reached the service: ${answer.message}")
            }
        assertEquals("the win was reported for another game", "chess", report.game)
        assertTrue("the board replay did not verify the win (game $gameId)", report.verified)
        assertFalse("game $gameId was treated as a duplicate", report.duplicate)
        assertEquals("a record-only service still paid", 0L, report.rewardUnits)
        assertEquals("the receipt does not say why nothing was paid", "not_paying", report.reason)
        assertEquals("the receipt is not a recording", "recorded", report.outcome)
    }

    @Test
    fun a_win_the_board_does_not_support_is_not_reported_as_verified() {
        val live = connect()
        // The payload describes a real game, but it is not a win: the referee replays it and disagrees.
        val payload =
            payloadHex(ChessMode.Classic, startFen = null, moves = KNIGHT_SHUFFLE, day = today())
                ?: throw AssertionError("the app could not describe the game at all")
        val answer =
            runBlocking {
                live.api.submitChessResult(live.address, freshGameId(), "classic", KNIGHT_SHUFFLE.size, payload)
            }
        when (answer) {
            is GamesResult.Ok -> {
                val report = answer.value
                assertFalse("a game that is not a win came back verified", report.verified)
                assertEquals("an unverified win was paid", 0L, report.rewardUnits)
            }
            is GamesResult.Refused -> {
                // A refusal is also correct: the point is that it is never a verified win.
                assertTrue(answer.code.isNotBlank())
            }
            is GamesResult.Unavailable ->
                throw AssertionError("the report never reached the service: ${answer.message}")
        }
    }

    @Test
    fun a_service_that_never_answers_fails_rather_than_passing() {
        // Port 1 on the host: nothing listens there, and the short timeouts keep the test from hanging.
        val api =
            UltraNetGamesApi(
                baseUrl = "http://10.0.2.2:1/api/games",
                connectTimeoutMillis = 1_500,
                readTimeoutMillis = 1_500,
            )
        val answer = runBlocking { api.requestChessStart("00".repeat(32)) }
        assertTrue(
            "a connection that never answers must be an outage, not a result: $answer",
            answer is GamesResult.Unavailable,
        )
    }
}
