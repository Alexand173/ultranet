package cc.ultranet.ultraverse

import android.util.Base64
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.PvpLobbyFlow
import cc.ultranet.ultraverse.ui.chess.PvpLobbyOutcome
import cc.ultranet.ultraverse.wallet.EncryptedWalletStore
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.StoredWallet
import cc.ultranet.ultraverse.wallet.WALLET_VERSION
import cc.ultranet.ultraverse.wallet.WalletController
import cc.ultranet.ultraverse.wallet.WalletCrypto
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The C2.1 handshake against the live service, with two real keys.
 *
 * The lobby flow is what the screen drives, so this runs on a device with the real wallet controller: the phone
 * **declares** the match naming a second wallet, that wallet **accepts** it with its own native signature, and then
 * both sides read the same `active` state from the service. The one thing this is not is two phones — the second
 * wallet is a key inside this process — so it proves the protocol and the device's signing, not the two-device UX.
 *
 * The second signature uses the **service's** terms, read back from the declaration: without the recorded `nonce`
 * and `timestamp` there is no digest to agree on, which is why schema 27 exists.
 */
@RunWith(AndroidJUnit4::class)
class PvpLobbyHandshakeTest {

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
    private val password = "correct horse battery"
    private val store by lazy { EncryptedWalletStore(context) }
    private val api by lazy { UltraNetGamesApi(baseUrl = BASE_URL) }

    @Before
    fun seedWallet() {
        val seed = WalletCrypto.deriveSeed(context, phrase)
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
        store.delete()
    }

    /** The phone declares; the opponent accepts; both read `active`. */
    @Test
    fun thePhoneDeclaresAndTheOpponentAcceptsAndBothReadActive() = runBlocking {
        val wallet = store.load() ?: throw AssertionError("the wallet store is empty before the test ran")
        val opponentSeed = ByteArray(32) { index -> ((index * 3) + 7).toByte() }
        val opponentPublicKey = NativeDilithium.publicKey(opponentSeed)
        val opponentAddress =
            try {
                WalletCrypto.toHex(NativeDilithium.sha3_256(opponentPublicKey))
            } finally {
                opponentPublicKey.fill(0)
            }
        val controller = unlockedController()
        val flow = lobbyFlow(controller)

        // 1. This phone declares the match, naming the opponent it was given. It is White; the opponent is Black.
        val created = when (val outcome = flow.create(opponentAddress)) {
            is PvpLobbyOutcome.Created -> outcome
            else -> throw AssertionError("the declaration was refused: $outcome")
        }
        assertEquals("pending", created.report.state)
        assertEquals(wallet.address, created.report.white)
        assertEquals(opponentAddress, created.report.black)
        assertEquals("the code is 16 characters", 16, created.code.length)
        assertEquals(
            "the code reads as four groups of four: ${MatchCode.format(created.code)}",
            "#### #### #### ####".length,
            MatchCode.format(created.code).length,
        )
        val nonce = created.report.nonce ?: throw AssertionError("the service recorded no nonce")
        val timestamp = created.report.timestamp ?: throw AssertionError("the service recorded no timestamp")

        // 2. The opponent accepts, signing the service's terms with its own key.
        accept(
            seed = opponentSeed,
            declaration = MatchDeclaration(
                action = "join",
                gameId = CHESS_REGISTRY_ID,
                chainId = chessChainId(),
                matchId = created.code,
                white = created.report.white,
                black = created.report.black,
                nonce = nonce,
                timestamp = timestamp,
                publicKeyHex = "",
                signatureHex = "",
            ),
        )

        // 3. Both sides read the same state, and it is the service's.
        val match = when (val answer = api.registeredMatch(CHESS_REGISTRY_ID, created.code)) {
            is GamesResult.Ok -> answer.value
            else -> throw AssertionError("the match could not be read: $answer")
        }
        assertEquals("active", match.state)
        val fromStatus = when (val outcome = flow.status(created.code)) {
            is PvpLobbyOutcome.Waiting -> outcome.report
            else -> throw AssertionError("the lobby read: $outcome")
        }
        assertEquals(match, fromStatus)
        // Neither side has staked yet, which is the state the steps after the lobby work from.
        assertFalse("white already has a held stake: ${match.whiteStake}", match.bothStakesHeld)
        assertNotEquals("held", match.whiteStake)
        assertNotEquals("held", match.blackStake)
    }

    /** The host entering a code it already accepted is a retry: `active`, not a second signature and not a failure. */
    @Test
    fun aSecondAcceptIsARetryNotASecondSignature() = runBlocking {
        val opponentSeed = ByteArray(32) { index -> ((index * 11) + 5).toByte() }
        val opponentPublicKey = NativeDilithium.publicKey(opponentSeed)
        val opponentAddress =
            try {
                WalletCrypto.toHex(NativeDilithium.sha3_256(opponentPublicKey))
            } finally {
                opponentPublicKey.fill(0)
            }
        val controller = unlockedController()
        val flow = lobbyFlow(controller)
        val created = when (val outcome = flow.create(opponentAddress)) {
            is PvpLobbyOutcome.Created -> outcome
            else -> throw AssertionError("the declaration was refused: $outcome")
        }
        accept(
            seed = opponentSeed,
            declaration = MatchDeclaration(
                action = "join",
                gameId = CHESS_REGISTRY_ID,
                chainId = chessChainId(),
                matchId = created.code,
                white = created.report.white,
                black = created.report.black,
                nonce = created.report.nonce ?: throw AssertionError("no nonce"),
                timestamp = created.report.timestamp ?: throw AssertionError("no timestamp"),
                publicKeyHex = "",
                signatureHex = "",
            ),
        )

        val second = flow.join(created.code)
        assertTrue("$second", second is PvpLobbyOutcome.Waiting)
        assertEquals("active", (second as PvpLobbyOutcome.Waiting).report.state)
    }

    // --- plumbing ---------------------------------------------------------------------------------

    private suspend fun unlockedController(): WalletController {
        val controller = WalletController(context, api = PvpSilentWalletApi(), appChainApi = PvpUnusedGateway)
        controller.initialize()
        controller.unlock(password.toCharArray())
        assertTrue("the wallet should be unlocked for this test", controller.state.unlocked)
        return controller
    }

    private fun lobbyFlow(controller: WalletController): PvpLobbyFlow {
        val chain = chessChainId()
        return PvpLobbyFlow(
            address = { controller.state.storedWallet?.address },
            sign = { preimage -> controller.signGameMessage(preimage) },
            declare = { declaration ->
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
            chainId = chain,
        )
    }

    /** The second wallet signs the same declaration with its own key and posts the acceptance. */
    private suspend fun accept(seed: ByteArray, declaration: MatchDeclaration) {
        // What a wallet signs is the digest of the preimage, exactly as `WalletController.signGameMessage` does.
        val digest = GameEventSigner.matchDigest(
            gameId = declaration.gameId,
            chainId = declaration.chainId,
            matchId = declaration.matchId,
            white = declaration.white,
            black = declaration.black,
            nonce = declaration.nonce,
            timestamp = declaration.timestamp,
        )
        val publicKey = NativeDilithium.publicKey(seed)
        val signature = NativeDilithium.sign(seed, digest)
        val answer = try {
            api.registerMatch(
                action = declaration.action,
                gameId = declaration.gameId,
                chainId = declaration.chainId,
                matchId = declaration.matchId,
                white = declaration.white,
                black = declaration.black,
                nonce = declaration.nonce,
                timestamp = declaration.timestamp,
                publicKeyHex = GameEventSigner.toHex(publicKey),
                signatureHex = GameEventSigner.toHex(signature),
            )
        } finally {
            publicKey.fill(0)
            signature.fill(0)
            digest.fill(0)
        }
        val report = when (answer) {
            is GamesResult.Ok -> answer.value
            is GamesResult.Refused ->
                throw AssertionError("the acceptance was refused: ${answer.code} ${answer.message}")
            is GamesResult.Unavailable ->
                throw AssertionError("no games service answered at $BASE_URL: ${answer.message}")
        }
        assertEquals("the acceptance did not bind the match", "active", report.state)
        assertTrue("the acceptance answered without a digest", report.digest.isNotEmpty())
    }

    private fun chessChainId(): Int {
        val body = try {
            (java.net.URL("$BASE_URL/status").openConnection() as java.net.HttpURLConnection).run {
                connectTimeout = 5_000
                readTimeout = 10_000
                try {
                    JSONObject(inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() })
                } finally {
                    disconnect()
                }
            }
        } catch (error: Exception) {
            throw AssertionError("no games service answered at $BASE_URL: ${error.message}")
        }
        val games = body.optJSONArray("games") ?: throw AssertionError("the status route listed no games")
        for (index in 0 until games.length()) {
            val game = games.getJSONObject(index)
            if (game.optString("game") == "chess") return game.getInt("chain_id")
        }
        throw AssertionError("the service does not serve chess: $body")
    }

    private companion object {
        const val BASE_URL = "http://10.0.2.2:8095/api/games"
    }
}
