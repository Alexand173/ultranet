package cc.ultranet.ultraverse

import android.util.Base64
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.ui.games.ChessVerifierFlow
import cc.ultranet.ultraverse.ui.games.PrepareOutcome
import cc.ultranet.ultraverse.ui.games.RefereePackage
import cc.ultranet.ultraverse.ui.games.readRefereePackage
import cc.ultranet.ultraverse.ui.games.submissionDigest
import cc.ultranet.ultraverse.ui.games.toHex
import cc.ultranet.ultraverse.wallet.DILITHIUM_SIGNATURE_BYTES
import cc.ultranet.ultraverse.wallet.EncryptedWalletStore
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.StoredWallet
import cc.ultranet.ultraverse.wallet.WALLET_VERSION
import cc.ultranet.ultraverse.wallet.WalletController
import cc.ultranet.ultraverse.wallet.WalletCrypto
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The referee submission, signed on a device by the real wallet against the real Dilithium library.
 *
 * The JVM suite pins the layout and the digest, but it cannot load `libdilithium`, so it proves nothing about the two
 * facts that decide whether the service accepts this: that the phone's own SHA3-256 reproduces the generator's digest
 * over the package it ships, and that the key in the wallet produces a signature the service's verifier accepts.
 *
 * The third test is the one worth reading twice. The wallet this fixture seeds is **not** the owner of AppChain #3,
 * and the flow refuses to prepare a request for it — which is exactly what happens on any phone but the owner's. The
 * signature is still made and checked separately, so a green run here does not depend on who holds the key.
 */
@RunWith(AndroidJUnit4::class)
class ChessVerifierSigningTest {

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
    private val password = "correct horse battery"
    private val store by lazy { EncryptedWalletStore(context) }

    private val nonce = "00112233445566778899aabbccddeeff"
    private val timestamp = 1_767_290_400L

    /** What `scripts/p32-chess-package.py --digest` printed for that nonce and timestamp. */
    private val golden = "070b0120131c93b9a5ef60cb1ddfe8e2b069ecc931143c24b1291c5af3fc882d"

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

    private fun unlocked(): WalletController = runBlocking {
        val controller = WalletController(context, api = PvpSilentWalletApi(), appChainApi = PvpUnusedGateway)
        controller.initialize()
        controller.unlock(password.toCharArray())
        controller
    }

    private fun submission() =
        when (val parsed = readRefereePackage(context.assets) { NativeDilithium.sha3_256(it) }) {
            is RefereePackage.Loaded -> parsed.submission
            is RefereePackage.Broken -> throw AssertionError("the shipped package does not hold together: ${parsed.reason}")
        }

    /**
     * The device's SHA3-256 over the package it ships is the digest the generator produced.
     *
     * This is the assertion that makes the phone's signature meaningful: the service recomputes this digest from the
     * posted body, so a difference in one `u32` width or one length prefix would produce a signature over bytes the
     * service never hashes.
     */
    @Test
    fun theDeviceReproducesTheDigestTheGeneratorProduced() {
        val packaged = submission()
        assertNotNull(packaged)
        // Read from the app's own assets: the same file the screen reads at runtime.
        assertEquals(24, packaged.vectors.size)

        val digest = submissionDigest(packaged, nonce, timestamp) { NativeDilithium.sha3_256(it) }

        assertEquals(32, digest.size)
        assertEquals(golden, toHex(digest))
    }

    /** The wallet's key signs that digest, and the signature verifies against the public key the app would send. */
    @Test
    fun theWalletSignsTheDigestAndTheSignatureVerifies() {
        val packaged = submission()
        val digest = submissionDigest(packaged, nonce, timestamp) { NativeDilithium.sha3_256(it) }
        val controller = unlocked()
        val wallet = controller.state.storedWallet ?: throw AssertionError("the seeded wallet is not loaded")

        val signature = controller.signDigest(digest) ?: throw AssertionError("an unlocked wallet did not sign")

        assertEquals(DILITHIUM_SIGNATURE_BYTES, signature.size)
        val publicKey = WalletCrypto.publicKeyFromHex(wallet.publicKeyHex)
        assertTrue(
            "the signature must verify against the key it will be sent with",
            NativeDilithium.verify(publicKey, digest, signature),
        )
        // And a single flipped byte of the digest is not the same message.
        val tampered = digest.copyOf().also { it[0] = (it[0].toInt() xor 0xFF).toByte() }
        assertTrue(
            "a signature over the digest must not verify over a different one",
            !NativeDilithium.verify(publicKey, tampered, signature),
        )
        digest.fill(0)
        tampered.fill(0)
        publicKey.fill(0)
        signature.fill(0)
    }

    /**
     * A wallet that does not own AppChain #3 is refused before a key is used.
     *
     * The fixture phrase is a published test wallet, so its address is not the chain's owner — which is the situation
     * on every phone but one. The refusal names both addresses rather than letting the service answer 403.
     */
    @Test
    fun aWalletThatDoesNotOwnTheChainCannotPrepareASubmission() = runBlocking {
        val packaged = submission()
        val controller = unlocked()
        val flow = ChessVerifierFlow(
            walletAddress = { controller.state.storedWallet?.address },
            publicKeyHex = { controller.state.storedWallet?.publicKeyHex },
            signDigest = { digest -> controller.signDigest(digest) },
            submitRequest = { throw AssertionError("a refused preparation must not reach the network") },
            nowSeconds = { timestamp },
            newNonce = { nonce },
            sha3 = { NativeDilithium.sha3_256(it) },
            verify = { key, message, signature -> NativeDilithium.verify(key, message, signature) },
        )

        val outcome = flow.prepare(packaged)

        assertTrue("a stranger must not prepare: $outcome", outcome is PrepareOutcome.Refused)
        val message = (outcome as PrepareOutcome.Refused).message
        // Both addresses are named: "wrong account" and "wrong phone" are different problems.
        assertTrue(message, message.contains(CHAIN_OWNER_PREFIX))
        assertTrue(message, message.contains("AppChain"))
        assertTrue(message, message.contains(controller.state.storedWallet?.address?.take(8) ?: "—"))
    }

    private companion object {
        /** Enough of the chain owner's address for the message to be recognisable, not the whole constant. */
        const val CHAIN_OWNER_PREFIX = "7d2cd1cc"
    }
}
