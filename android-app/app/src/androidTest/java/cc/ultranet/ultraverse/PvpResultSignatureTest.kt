package cc.ultranet.ultraverse

import android.util.Base64
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.ui.chess.CHESS_CHAIN_ID
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.wallet.EncryptedWalletStore
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.StoredWallet
import cc.ultranet.ultraverse.wallet.WALLET_VERSION
import cc.ultranet.ultraverse.wallet.WalletController
import cc.ultranet.ultraverse.wallet.WalletCrypto
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Where the `BadProof` comes from: the signing step, measured on the device.
 *
 * # The question, and why this test answers it
 *
 * The service refused a signed `result` with "a signature does not verify against the key it names", while the same
 * wallet's **moves** verified. Two things can produce that, and they are not the same bug:
 *
 * * the wallet signs something other than the digest of the message it reports — then its own key rejects the
 *   signature, and the test below says so without any service;
 * * the message is fine and the signature is fine, and the service rebuilds different bytes — then everything here
 *   passes, and the fault is in the fields the request carries.
 *
 * So this test signs the *same* preimage twice, with the *same* key: once directly (`NativeDilithium.sign` over
 * `sha3(preimage)`, the shape the service verifies) and once through [WalletController.signGameMessage]. Then it
 * verifies the controller's signature against the controller's own public key. If that verification fails, nothing
 * downstream can matter; if it passes and the two signatures are identical, the wallet is cleared and the search
 * moves to the request.
 *
 * Dilithium signing is deterministic here, which is what makes the byte-for-byte comparison meaningful rather than
 * an accident.
 */
@RunWith(AndroidJUnit4::class)
class PvpResultSignatureTest {

    private companion object {
        const val BASE_URL = "http://10.0.2.2:8095/api/games"
    }

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val password = "correct horse battery"
    private val store by lazy { EncryptedWalletStore(context) }

    /** The wallet this phone plays with. The test derives the same seed, which is how it can sign beside it. */
    private val phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"

    /** The opponent. Only an address here: the message names both players, and this side is White. */
    private val opponent = "55f7cc8984f162e445d3bd0d5c8bd816e1284459f882d8ce9ce194c05c835657"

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

    private suspend fun unlocked(): WalletController {
        val controller = WalletController(context, api = PvpSilentWalletApi(), appChainApi = PvpUnusedGateway)
        controller.initialize()
        controller.unlock(password.toCharArray())
        check(controller.state.unlocked) { "the wallet did not unlock" }
        return controller
    }

    private fun unhex(text: String): ByteArray =
        ByteArray(text.length / 2) { index -> text.substring(index * 2, index * 2 + 2).toInt(16).toByte() }

    /** One `result` message, exactly as the ending flow builds it for a game this wallet has just won. */
    private fun resultPreimage(wallet: StoredWallet): ByteArray {
        val payload = GameEventSigner.toHex(
            cc.ultranet.ultraverse.ui.chess.ChessPayload.forReport(
                mode = cc.ultranet.ultraverse.ui.chess.ChessMode.Classic,
                side = cc.ultranet.ultraverse.ui.chess.Side.White,
                claim = cc.ultranet.ultraverse.ui.chess.ChessPayload.CLAIM_WIN,
                chainId = CHESS_CHAIN_ID,
                day = 20_700,
                startFen = null,
                moves = emptyList(),
            ),
        )
        val commitment = GameEventSigner.stateCommitment(
            CHESS_REGISTRY_ID,
            CHESS_CHAIN_ID,
            "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            unhex(payload),
        )
        return GameEventSigner.preimage(
            kind = GameEventSigner.RESULT,
            gameId = CHESS_REGISTRY_ID,
            chainId = CHESS_CHAIN_ID,
            matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            stateCommitment = commitment,
            white = wallet.address,
            black = opponent,
            side = 0,
            nonce = "0123456789abcdef",
            timestamp = 1_800_000_000L,
        )
    }

    @Test
    fun the_wallet_signs_a_result_message_its_own_key_accepts() = runBlocking {
        val controller = unlocked()
        val wallet = controller.state.storedWallet ?: error("no wallet")

        // Both digests are taken before the wallet sees the preimage: `signGameMessage` zeroes the caller's array.
        val preimage = resultPreimage(wallet)
        val digest = NativeDilithium.sha3_256(preimage.copyOf())
        // The same key that the controller holds, derived here so this test can sign beside it.
        val seed = WalletCrypto.deriveSeed(context, phrase)
        val direct: ByteArray
        try {
            assertEquals(
                "the wallet this test derived is not the wallet the controller holds",
                WalletCrypto.deriveIdentity(seed).address,
                wallet.address,
            )
            direct = NativeDilithium.sign(seed, digest.copyOf())
        } finally {
            seed.fill(0)
        }

        val signed = controller.signGameMessage(preimage) ?: throw AssertionError("the wallet did not sign")
        val publicKey = unhex(signed.publicKeyHex)
        val signature = unhex(signed.signatureHex)

        assertTrue(
            "the wallet's own key rejects the signature it just produced, so nothing downstream could verify it",
            NativeDilithium.verify(publicKey, digest.copyOf(), signature),
        )
        assertEquals(
            "the wallet signed something other than sha3(the message it reports)",
            GameEventSigner.toHex(direct),
            signed.signatureHex,
        )
        assertEquals("the wallet reported a key that is not its own", wallet.publicKeyHex, signed.publicKeyHex)
    }

    @Test
    fun the_qa_service_is_up_so_the_followup_can_use_it() {
        // The isolation test above needs no service; the run that follows does, and a test that fails on "nothing
        // answered" is worse than one that says the service was not there.
        val connection = java.net.URL("$BASE_URL/status").openConnection() as java.net.HttpURLConnection
        connection.connectTimeout = 5_000
        connection.readTimeout = 10_000
        try {
            assertEquals("the QA games service did not answer", 200, connection.responseCode)
        } finally {
            connection.disconnect()
        }
    }
}
