package cc.ultranet.ultraverse

import android.util.Base64
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.PvpLobbyFlow
import cc.ultranet.ultraverse.ui.chess.PvpLobbyOutcome
import cc.ultranet.ultraverse.ui.chess.PvpStakeFlow
import cc.ultranet.ultraverse.ui.chess.PvpStakeOutcome
import cc.ultranet.ultraverse.wallet.EncryptedWalletStore
import cc.ultranet.ultraverse.wallet.PvpStakeTerms
import cc.ultranet.ultraverse.wallet.StoredWallet
import cc.ultranet.ultraverse.wallet.WALLET_VERSION
import cc.ultranet.ultraverse.wallet.WalletController
import cc.ultranet.ultraverse.wallet.WalletCrypto
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * One device's half of the two-device stake E2E.
 *
 * The devices are coordinated by the script and by the service, not by a shared process: each one has **its own
 * wallet**, signs **its own** declaration and **its own** stake, and the only thing they agree on is what
 * `GET /matches/chess/<code>` says. That is the property a single-device test cannot show.
 *
 * Roles arrive as instrumentation arguments, and each test skips unless it is its own role:
 *
 * ```text
 *   -e pvpRole announce                     A prints its address, nothing else
 *   -e pvpRole declare  -e pvpHostAddress …  B declares, prints the code, accepts the stake, waits for both
 *   -e pvpRole accept   -e pvpCode …         A joins, stakes, waits for both
 *   -e pvpClockOffsetSeconds -7200          the terms' server clock is skewed, to be refused
 * ```
 *
 * Progress is announced with `Log.i("PVP", …)` markers because `am instrument` only prints when a run finishes,
 * and the script has to react to a code before the run that produced it has ended.
 *
 * The terms are built here rather than read from the node: these devices have empty wallets and the run is about
 * the protocol, not about the node. The skewed-clock case is the `-e pvpClockOffsetSeconds` value — the phone's own
 * clock is untouched, and what is wrong is the server clock the terms carry, which is exactly what the phone is no
 * longer allowed to correct for.
 */
@RunWith(AndroidJUnit4::class)
class PvpStakeDeviceTest {

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val arguments = InstrumentationRegistry.getArguments()
    private val password = "correct horse battery"
    private val store by lazy { EncryptedWalletStore(context) }
    private val api by lazy { UltraNetGamesApi(baseUrl = BASE_URL) }

    private fun argument(name: String): String? = arguments.getString(name)?.takeIf { it.isNotBlank() }

    private fun role(): String? = argument("pvpRole")

    /**
     * Each device is a different wallet, because a phrase is the identity.
     *
     * The phrase is chosen by role rather than passed in: `adb shell` re-splits its arguments on the device, so a
     * twelve-word phrase would arrive as twelve arguments and `am` would refuse the command line.
     */
    private fun phrase(): String = when (role()) {
        "declare" -> "legal winner thank year wave sausage worth useful legal winner thank yellow"
        else -> "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
    }

    @Before
    fun seedWallet() {
        assumeTrue("this device is not taking part", role() != null)
        val seed = WalletCrypto.deriveSeed(context, phrase())
        try {
            val identity = WalletCrypto.deriveIdentity(seed)
            val encrypted = WalletCrypto.encryptSeed(seed, password.toCharArray(), identity.address)
            try {
                store.save(
                    StoredWallet(
                        version = WALLET_VERSION,
                        address = identity.address,
                        publicKeyHex = identity.publicKeyHex,
                        createdAtMillis = identity.createdAtMillis,
                        updatedAtMillis = System.currentTimeMillis(),
                        encryptedSeedBase64 = Base64.encodeToString(encrypted.ciphertext, Base64.NO_WRAP),
                        saltBase64 = Base64.encodeToString(encrypted.salt, Base64.NO_WRAP),
                        ivBase64 = Base64.encodeToString(encrypted.iv, Base64.NO_WRAP),
                        iterations = encrypted.iterations,
                    ),
                    allowDifferentWalletReplacement = true,
                )
            } finally {
                encrypted.ciphertext.fill(0)
                encrypted.salt.fill(0)
                encrypted.iv.fill(0)
            }
        } finally {
            seed.fill(0)
        }
    }

    @After
    fun removeTheSeededWallet() {
        if (role() != null) store.delete()
    }

    @Test
    fun announce() {
        assumeTrue(role() == "announce")
        runBlocking {
            val controller = unlocked()
            val address = controller.state.storedWallet?.address ?: error("no wallet")
            Log.i(TAG, "ADDRESS=$address")
        }
    }

    @Test
    fun declareAndStake() {
        assumeTrue(role() == "declare")
        val host = argument("pvpHostAddress") ?: error("pvpHostAddress is required for the declaring device")
        runBlocking {
            val controller = unlocked()

            val created = when (val outcome = lobby(controller).create(host)) {
                is PvpLobbyOutcome.Created -> outcome
                else -> throw AssertionError("the declaration was refused: $outcome")
            }
            Log.i(TAG, "DECLARED=${created.code}")

            // The other device joins; this one is bound only when the service says so.
            // `pending` is a state too: the probe must wait for the one state that allows a stake, or this device
            // stakes before the other has accepted and is refused.
            await("active") {
                (api.registeredMatch(CHESS_REGISTRY_ID, created.code) as? GamesResult.Ok)
                    ?.value?.takeIf { it.state == "active" }?.state
            }

            val staked = stake(controller, created.code)
            Log.i(TAG, "STAKED=$staked")
            assertTrue(
                "this device's stake was not held: $staked",
                staked is PvpStakeOutcome.Held || staked is PvpStakeOutcome.Waiting,
            )

            val both = await("both stakes") {
                (api.registeredMatch(CHESS_REGISTRY_ID, created.code) as? GamesResult.Ok)
                    ?.value?.takeIf { it.bothStakesHeld }?.state
            }
            assertEquals("active", both)
            Log.i(TAG, "BOTH_HELD=${created.code}")
        }
    }

    @Test
    fun acceptAndStake() {
        assumeTrue(role() == "accept")
        val code = argument("pvpCode") ?: error("pvpCode is required for the accepting device")
        runBlocking {
            val controller = unlocked()

            val joined = lobby(controller).join(code)
            assertTrue(
                "the join was refused: $joined",
                joined is PvpLobbyOutcome.Joined || joined is PvpLobbyOutcome.Waiting,
            )

            // The negative case runs here, on this match and before this side has staked: a deadline the service
            // considers dead must be refused with `bad_terms`, and the match must still show neither side held.
            // (After the positive stake the same attempt would be answered `Waiting` — the stake is already in —
            // which would prove nothing.)
            if (argument("pvpSkew") == "dead") {
                val stale = stakeFlow(controller, offsetSeconds = -7_200L).stake(code)
                assertTrue("a dead term was not refused: $stale", stale is PvpStakeOutcome.Refused)
                assertEquals("bad_terms", (stale as PvpStakeOutcome.Refused).code)
                val untouched = (api.registeredMatch(CHESS_REGISTRY_ID, code) as GamesResult.Ok).value
                assertTrue(
                    "a refused stake must not look held",
                    untouched.whiteStake != "held" && untouched.blackStake != "held",
                )
                Log.i(TAG, "STALE_REFUSED=${stale.code}")
            }

            val staked = stake(controller, code)
            Log.i(TAG, "STAKED=$staked")
            assertTrue(
                "this device's stake was not held: $staked",
                staked is PvpStakeOutcome.Held || staked is PvpStakeOutcome.Waiting,
            )

            val both = await("both stakes") {
                (api.registeredMatch(CHESS_REGISTRY_ID, code) as? GamesResult.Ok)
                    ?.value?.takeIf { it.bothStakesHeld }?.state
            }
            assertEquals("active", both)
            Log.i(TAG, "BOTH_HELD=$code")
        }
    }

    /**
     * The same negative case, for a device run on its own. In the script it runs inside `acceptAndStake` instead,
     * because it has to happen **before** this side stakes: after a stake is held the flow answers `Waiting`, which
     * is correct and proves nothing about a dead deadline.
     */
    @Test
    fun aSkewedServerClockIsRefused() {
        assumeTrue(role() == "skewed")
        val code = argument("pvpCode") ?: error("pvpCode is required")
        // Two hours behind the phone's clock, so the deadline the terms carry is already past. The value is fixed
        // rather than read from `-e pvpSkew`: a leading `-` reaches `am` as an option, which is why the script
        // passes that argument as a word instead, and why this role does not depend on it.
        val skew = -7_200L
        runBlocking {
            val controller = unlocked()
            val outcome = stakeFlow(controller, offsetSeconds = skew).stake(code)
            assertTrue("a dead term was not refused: $outcome", outcome is PvpStakeOutcome.Refused)
            assertEquals("bad_terms", (outcome as PvpStakeOutcome.Refused).code)
            val after = (api.registeredMatch(CHESS_REGISTRY_ID, code) as GamesResult.Ok).value
            assertTrue(
                "a refused stake must not look held",
                after.whiteStake != "held" && after.blackStake != "held",
            )
            Log.i(TAG, "STALE_REFUSED=${outcome.code}")
        }
    }

    // --- plumbing ---------------------------------------------------------------------------------

    private suspend fun stake(controller: WalletController, code: String): PvpStakeOutcome =
        stakeFlow(controller, offsetSeconds = 0L).stake(code)

    private fun stakeFlow(controller: WalletController, offsetSeconds: Long): PvpStakeFlow =
        PvpStakeFlow(
            address = { controller.state.storedWallet?.address },
            read = { gameId, matchId -> api.registeredMatch(gameId, matchId) },
            terms = { _, _ ->
                PvpStakeTerms(
                    accountNonce = 0,
                    fee = 10,
                    gasLimit = 21_000,
                    gasPrice = 1,
                    serverNowSeconds = System.currentTimeMillis() / 1_000L + offsetSeconds,
                    lifetimeSeconds = 3_600,
                )
            },
            sign = { request -> controller.signMatchStake(request) },
            declare = { gameId, matchId, body -> api.declareStake(gameId, matchId, body) },
        )

    private fun lobby(controller: WalletController): PvpLobbyFlow = PvpLobbyFlow(
        address = { controller.state.storedWallet?.address },
        sign = { preimage -> controller.signGameMessage(preimage) },
        declare = { declaration: MatchDeclaration ->
            api.registerMatch(
                action = declaration.action,
                gameId = declaration.gameId,
                chainId = declaration.chainId,
                matchId = declaration.matchId,
                white = declaration.white,
                black = declaration.black,
                nonce = declaration.nonce,
                timestamp = declaration.timestamp,
                publicKeyHex = declaration.publicKeyHex,
                signatureHex = declaration.signatureHex,
            )
        },
        read = { gameId, matchId -> api.registeredMatch(gameId, matchId) },
        chainId = chainId(),
    )

    private suspend fun unlocked(): WalletController {
        val controller = WalletController(context, api = SilentNode, appChainApi = PvpUnusedGateway)
        controller.initialize()
        controller.unlock(password.toCharArray())
        check(controller.state.unlocked) { "the wallet did not unlock" }
        return controller
    }

    /**
     * Poll `probe` until it answers, for a minute, then fail with what was being waited for.
     *
     * The probes answer `null` until the state they are watching for arrives, so there is no "last thing the
     * service said" to quote here — the old message pretended there was. What is worth saying is what was waited
     * for and for how long.
     */
    private suspend fun await(what: String, probe: suspend () -> String?): String? {
        repeat(20) {
            probe()?.let { return it }
            delay(3_000)
        }
        throw AssertionError("the service never reported $what within 60 s")
    }

    private fun chainId(): Int {
        val body = (java.net.URL("$BASE_URL/status").openConnection() as java.net.HttpURLConnection).run {
            connectTimeout = 5_000
            readTimeout = 10_000
            try {
                JSONObject(inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() })
            } finally {
                disconnect()
            }
        }
        val games = body.optJSONArray("games") ?: error("no games in $body")
        for (index in 0 until games.length()) {
            val game = games.getJSONObject(index)
            if (game.optString("game") == "chess") return game.getInt("chain_id")
        }
        error("the service does not serve chess")
    }

    private companion object {
        const val TAG = "PVP"
        const val BASE_URL = "http://10.0.2.2:8095/api/games"
    }
}

/** A node that answers the one question a stake asks — nothing — so no transfer is ever submitted by a test. */
private object SilentNode : cc.ultranet.ultraverse.wallet.WalletApi {
    override fun account(address: String) = cc.ultranet.ultraverse.wallet.AccountSnapshot(
        address = address,
        balanceBaseUnits = 0,
        nonce = 0,
        decimals = 6,
        updatedAt = 0,
    )

    override fun history(address: String, limit: Int) = emptyList<cc.ultranet.ultraverse.wallet.TransactionRecord>()

    override fun estimate(recipient: String, amount: Long) = cc.ultranet.ultraverse.wallet.FeeEstimate(
        recipient = recipient,
        amountBaseUnits = amount,
        feeBaseUnits = 10,
        gasLimit = 21_000,
        gasPrice = 1,
        totalBaseUnits = amount + 10,
    )

    override fun submit(transfer: cc.ultranet.ultraverse.wallet.SignedTransfer) =
        throw AssertionError("a stake is not submitted to the node by a client")

    override fun transactionStatus(hash: String) =
        throw AssertionError("a stake is not polled at the node by a client")
}
