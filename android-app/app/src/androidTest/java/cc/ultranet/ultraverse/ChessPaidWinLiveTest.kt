package cc.ultranet.ultraverse

import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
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
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The paid path, on a device, against a deployment that pays — asked for by name and skipped otherwise.
 *
 * [ChessLiveServiceTest] proves the same client against the QA instance and asserts `recorded` / 0 units, because
 * that instance was record-only when it was written. This class is the other half: a receipt that says
 * `verified true`, `rewarded`, 100 units. Nothing about the amount is invented here — 100 base units is what
 * `PVP_STAKE_UNITS` and the chess policy both say a judged win is worth, and the website was paid exactly that on
 * 2027-01-02.
 *
 * **Opt-in on purpose.** It files a real win for a real address and takes 100 base units out of a live pool, so a
 * suite run nobody aimed at a paying deployment must never do it. Without `chessPaidBaseUrl` the test is skipped
 * with a message rather than passing quietly or failing for the wrong reason:
 *
 * ```sh
 * adb shell am instrument -w -r \
 *   -e class cc.ultranet.ultraverse.ChessPaidWinLiveTest \
 *   -e chessPaidBaseUrl https://api.ultranetwork.cc/api/games \
 *   -e chessSeed <64 lowercase hex> \
 *   cc.ultranet.ultraverse.test/androidx.test.runner.AndroidJUnitRunner
 * ```
 *
 * The wallet must already be **on chain** — a balance and a nonce — or the service records the win and pays
 * nothing (`not_on_chain`), which is correct and is what this test would then report. A seed is a test key: it
 * spends nothing, and it is funded for one reason only, to give the address an on-chain footprint.
 */
@RunWith(AndroidJUnit4::class)
class ChessPaidWinLiveTest {
    private companion object {
        const val TAG = "ChessPaidWinLive"

        /** A fixed seed, so a run is the same throwaway wallet as the QA test's rather than a new address. */
        val DEFAULT_SEED: ByteArray = ByteArray(32) { index -> ((index * 7) + 11).toByte() }

        /** 1. a3 a6 2. h3 h6 3. e4 e5 4. Bc4 Nc6 5. Qh5 Nf6 6. Qxf7# — eleven plies, above the service's floor. */
        val MATE_IN_ELEVEN: List<Move> =
            listOf(
                Move(48, 40),
                Move(8, 16),
                Move(55, 47),
                Move(15, 23),
                Move(52, 36),
                Move(12, 28),
                Move(61, 34),
                Move(1, 18),
                Move(59, 31),
                Move(6, 21),
                Move(31, 13),
            )
    }

    private fun argument(name: String): String? =
        InstrumentationRegistry.getArguments().getString(name)?.trim()?.takeIf { it.isNotEmpty() }

    private fun seed(): ByteArray {
        val hex = argument("chessSeed") ?: return DEFAULT_SEED
        require(hex.length == 64 && hex.all { it.isDigit() || it in 'a'..'f' }) {
            "chessSeed must be 32 bytes of lowercase hex; got ${hex.length} characters"
        }
        return ByteArray(32) { index -> hex.substring(index * 2, index * 2 + 2).toInt(16).toByte() }
    }

    private fun today(): Int = (System.currentTimeMillis() / 86_400_000L).toInt()

    private fun freshGameId(): String =
        ByteArray(16)
            .also(SecureRandom()::nextBytes)
            .joinToString("") { byte -> "%02x".format(byte) }

    @Test
    fun a_win_reported_from_the_device_is_judged_and_paid() {
        val baseUrl = argument("chessPaidBaseUrl")
        assumeTrue(
            "chessPaidBaseUrl is not set: this test spends real base units and is opt-in",
            baseUrl != null,
        )

        val seed = seed()
        val publicKey = NativeDilithium.publicKey(seed)
        val address = WalletCrypto.toHex(NativeDilithium.sha3_256(publicKey))
        val api = UltraNetGamesApi(baseUrl = baseUrl!!)

        val live =
            runBlocking {
                when (
                    val answer =
                        signIn(api, address, WalletCrypto.toHex(publicKey)) { digest ->
                            NativeDilithium.sign(seed, digest)
                        }
                ) {
                    is GamesResult.Ok -> address
                    is GamesResult.Refused ->
                        throw AssertionError("the service refused the sign-in of $address: ${answer.code} ${answer.message}")
                    is GamesResult.Unavailable ->
                        throw AssertionError("no games service answered at $baseUrl: ${answer.message}")
                }
            }

        val payload =
            payloadHex(ChessMode.Classic, startFen = null, moves = MATE_IN_ELEVEN, day = today())
                ?: throw AssertionError("the app could not describe the game, so there is nothing to judge")
        val gameId = freshGameId()
        Log.i(TAG, "reporting $gameId for $live; payload ${payload.length / 2} bytes")

        val report =
            when (
                val answer =
                    runBlocking {
                        api.submitChessResult(live, gameId, "classic", MATE_IN_ELEVEN.size, payload)
                    }
            ) {
                is GamesResult.Ok -> answer.value
                is GamesResult.Refused ->
                    throw AssertionError("the win was refused by $baseUrl: ${answer.code} ${answer.message}")
                is GamesResult.Unavailable ->
                    throw AssertionError("the report never reached the service: ${answer.message}")
            }

        Log.i(
            TAG,
            "receipt $gameId: verified=${report.verified} outcome=${report.outcome} " +
                "reward=${report.rewardUnits} reason=${report.reason}",
        )

        // The three facts a paid win has, in the order the service decides them.
        assertTrue("the board replay did not judge the win (game $gameId)", report.verified)
        assertEquals("the receipt is not a reward (game $gameId)", "rewarded", report.outcome)
        assertEquals("a judged win is worth 100 base units, in every chess mode", 100L, report.rewardUnits)
        assertNull("a paid win has no refusal reason, but this one does (game $gameId)", report.reason)
        assertFalse("game $gameId was treated as a duplicate, so nothing was paid twice", report.duplicate)
        assertEquals("the win was reported for another game", "chess", report.game)
    }
}
