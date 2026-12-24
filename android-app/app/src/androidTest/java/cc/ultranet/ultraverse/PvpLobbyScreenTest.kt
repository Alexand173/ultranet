package cc.ultranet.ultraverse

import android.util.Base64
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.PvpLobbyScreen
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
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
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The lobby as a player meets it, driven through the screen's own buttons against the live service.
 *
 * The walk a person actually takes: the Host pane with an address, the Join pane, a code that appears once the
 * declaration lands, and a pane that stops saying "waiting" only when the service says `active`.
 *
 * There is no picture. Compose can be asked to capture the root to a bitmap, but on a headless software-GPU device
 * the result compresses to nothing — the same reason `screencap` comes back black here. The screen's own semantics
 * are the evidence that survives: every string below is asserted, so the review is of what a person reads.
 */
@RunWith(AndroidJUnit4::class)
class PvpLobbyScreenTest {

    @get:Rule
    val compose = createComposeRule()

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

    @Test
    fun theLobbyWalksFromAddressToActiveAndCanBeLookedAt() {
        val opponentSeed = ByteArray(32) { index -> ((index * 5) + 3).toByte() }
        val opponentPublicKey = NativeDilithium.publicKey(opponentSeed)
        val opponentAddress =
            try {
                WalletCrypto.toHex(NativeDilithium.sha3_256(opponentPublicKey))
            } finally {
                opponentPublicKey.fill(0)
            }
        val controller = WalletController(context, api = PvpSilentWalletApi(), appChainApi = PvpUnusedGateway)
        // Only the API calls are blocking coroutines; the Compose waits must not run inside runBlocking.
        runBlocking {
            controller.initialize()
            controller.unlock(password.toCharArray())
        }

        var issued: String? = null
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                PvpLobbyScreen(
                    controller = controller,
                    gamesApi = api,
                    onBack = {},
                    onCodeIssued = { issued = it },
                )
            }
        }

        // 1. The host pane: what this phone shows a person on the other end.
        compose.waitUntil(15_000) { present("Your address") }
        compose.onNodeWithText("Your address").assertExists()
        compose.onNodeWithText("Play a person").assertExists()
        // The chosen pane is a state a screen reader can read, not a bullet.
        compose.onNodeWithTag("pvp-pane-host").assertIsSelected()
        compose.onNodeWithText("Copy address").assertExists()
        compose.onNodeWithText("Code from your opponent").assertExists()
        // Nothing can be accepted before a code is complete.
        compose.onNodeWithText("Accept the match").assertIsNotEnabled()

        // 2. The join pane: the address field, and the code field with it.
        compose.onNodeWithText("Join").performClick()
        compose.onNodeWithTag("pvp-pane-join").assertIsSelected()
        compose.onNodeWithText("0 of 64").assertExists()
        compose.waitUntil(5_000) { present("Opponent's wallet address") }
        compose.onNodeWithText("Opponent's wallet address").assertExists()
        compose.onNodeWithText("Create the match").assertIsNotEnabled()

        // 3. Declare: the phone signs over both wallets and the service answers with the code.
        compose.onNodeWithTag("pvp-address-field").performTextInput(opponentAddress)
        compose.onNodeWithText("Create the match").performClick()
        compose.waitUntil(20_000) { present("Match code") }
        compose.onNodeWithText("Send it to your opponent.").assertExists()

        // 4. The other wallet accepts, and the pane follows the service rather than its own memory.
        val code = requireNotNull(issued) { "the screen issued no code" }
        runBlocking { accept(opponentSeed, code) }
        compose.waitUntil(20_000) { present("Both wallets bound") }
        // The stakes line is the service's own words, and the next step is stated rather than implied.
        // The stakes are a section of their own now, in a player's words, and the form is gone.
        compose.onNodeWithTag("pvp-stake-section").assertExists()
        compose.onNodeWithText("Your stake is not up yet").assertExists()
        compose.onNodeWithTag("pvp-stake-amount").assertExists()
        compose.onNodeWithTag("pvp-sign-stake").assertExists()
        // No Start button until C2.3: nothing here may offer to begin a game.
        assertTrue(
            "a Start button appeared before the board exists",
            compose.onAllNodesWithText("Start", substring = true).fetchSemanticsNodes().isEmpty(),
        )
        compose.onNodeWithTag("pvp-create").assertDoesNotExist()
        compose.onNodeWithTag("pvp-accept").assertDoesNotExist()
        compose.onNodeWithTag("pvp-pane-host").assertDoesNotExist()
        assertTrue("the code is on screen: $code", code.length == 16)
    }

    // --- plumbing ---------------------------------------------------------------------------------

    private fun present(text: String): Boolean =
        compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty()

    private suspend fun accept(seed: ByteArray, code: String) {
        val report = when (val answer = api.registeredMatch(CHESS_REGISTRY_ID, code)) {
            is GamesResult.Ok -> answer.value
            else -> throw AssertionError("the match could not be read: $answer")
        }
        val digest = GameEventSigner.matchDigest(
            gameId = CHESS_REGISTRY_ID,
            chainId = chessChainId(),
            matchId = code,
            white = report.white,
            black = report.black,
            nonce = report.nonce ?: throw AssertionError("no nonce recorded"),
            timestamp = report.timestamp ?: throw AssertionError("no timestamp recorded"),
        )
        val publicKey = NativeDilithium.publicKey(seed)
        val signature = NativeDilithium.sign(seed, digest)
        val declaration = GameEventSigner.matchPreimage(
            gameId = CHESS_REGISTRY_ID,
            chainId = chessChainId(),
            matchId = code,
            white = report.white,
            black = report.black,
            nonce = report.nonce ?: throw AssertionError("no nonce recorded"),
            timestamp = report.timestamp ?: throw AssertionError("no timestamp recorded"),
        )
        declaration.fill(0)
        val answer = api.registerMatch(
            action = "join",
            gameId = CHESS_REGISTRY_ID,
            chainId = chessChainId(),
            matchId = code,
            white = report.white,
            black = report.black,
            nonce = report.nonce ?: throw AssertionError("no nonce recorded"),
            timestamp = report.timestamp ?: throw AssertionError("no timestamp recorded"),
            publicKeyHex = GameEventSigner.toHex(publicKey),
            signatureHex = GameEventSigner.toHex(signature),
        )
        publicKey.fill(0)
        signature.fill(0)
        digest.fill(0)
        assertTrue("the acceptance was refused: $answer", answer is GamesResult.Ok)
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
