package cc.ultranet.ultraverse

import android.util.Base64
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.AppChainAnchorRecord
import cc.ultranet.ultraverse.data.AppChainGateway
import cc.ultranet.ultraverse.data.AppChainLedger
import cc.ultranet.ultraverse.data.AppChainSubmission
import cc.ultranet.ultraverse.data.AppChainTerms
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.data.matchStakeBody
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.wallet.AccountSnapshot
import cc.ultranet.ultraverse.wallet.DILITHIUM_SIGNATURE_BYTES
import cc.ultranet.ultraverse.wallet.EncryptedWalletStore
import cc.ultranet.ultraverse.wallet.FeeEstimate
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.MatchStake
import cc.ultranet.ultraverse.wallet.MatchStakeRequest
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.SignedTransfer
import cc.ultranet.ultraverse.wallet.StoredWallet
import cc.ultranet.ultraverse.wallet.TransactionRecord
import cc.ultranet.ultraverse.wallet.TransactionSigner
import cc.ultranet.ultraverse.wallet.ULTRA_DECIMALS
import cc.ultranet.ultraverse.wallet.ULTRA_GAS_LIMIT
import cc.ultranet.ultraverse.wallet.ULTRA_GAS_PRICE
import cc.ultranet.ultraverse.wallet.WALLET_VERSION
import cc.ultranet.ultraverse.wallet.WalletApi
import cc.ultranet.ultraverse.wallet.WalletController
import cc.ultranet.ultraverse.wallet.WalletCrypto
import java.security.SecureRandom
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The stake, signed on a device by the real wallet, against the real Dilithium library.
 *
 * The JVM suite pins the encoding, but it cannot load `libdilithium`, so it proves nothing about the signature
 * itself: only this source set can. Three of the assertions below are therefore the ones that close the gap —
 * a signature the wallet produced verifies against the key it names, the device's own SHA3-256 reproduces the
 * pinned digest, and a live games service accepts the resulting body through `verify_stake` rather than telling
 * the phone its proof is invalid.
 *
 * The live half talks to the QA instance on the host's loopback (`10.0.2.2`), the same one `ChessLiveServiceTest`
 * uses. Nothing is skipped when it is missing: a test that passes because nothing answered is worse than no test.
 */
@RunWith(AndroidJUnit4::class)
class WalletControllerSignMatchStakeTest {

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
    private val password = "correct horse battery"
    private val store by lazy { EncryptedWalletStore(context) }

    /** The opponent: a throwaway key that is not this device's wallet. Fixed, so a run is reproducible. */
    private val opponentSeed: ByteArray by lazy { ByteArray(32) { index -> ((index * 5) + 3).toByte() } }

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

    // --- the device's own signature ---------------------------------------------------------------

    /**
     * An unlocked wallet signs the transfer and the binding in one pass, and everything it produced is what the
     * service would check: a 13-field envelope from this wallet to the opponent for 100 base units, a 32-byte hash
     * over exactly those bytes, and a Dilithium-5 signature the key it names actually verifies.
     */
    @Test
    fun anUnlockedWalletSignsTheTransferAndTheStake() {
        val seeded = store.load() ?: throw AssertionError("the wallet store is empty before the test ran")
        val request = stakeRequest(seeded.address, opponentAddress())
        val controller = unlockedController()

        val payload = runBlocking { controller.signMatchStake(request) }
            ?: throw AssertionError("an unlocked wallet refused to sign: ${controller.state.error}")

        // The transfer inside the envelope is this wallet's, to the opponent, for the staked amount.
        val envelope = JSONObject(String(hex(payload.envelopeHex), Charsets.UTF_8))
        assertEquals("the envelope is not from this wallet", seeded.address, envelope.getString("sender"))
        assertEquals("the envelope does not pay the opponent", request.payee, envelope.getString("recipient"))
        assertEquals(100L, envelope.getLong("amount"))
        assertEquals(0, envelope.getInt("chain_id"))

        // The hash is over those bytes and nothing else, computed by the device's own SHA3.
        assertEquals(
            "the envelope hash is not the hash of the envelope",
            GameEventSigner.toHex(NativeDilithium.sha3_256(hex(payload.envelopeHex))),
            payload.envelopeHashHex,
        )

        // The proof names the wallet's key, and is a real signature: verified here against that key.
        val publicKey = WalletCrypto.publicKeyFromHex(payload.publicKeyHex)
        assertEquals(
            "the proof names a key that is not this wallet",
            seeded.address,
            WalletCrypto.toHex(NativeDilithium.sha3_256(publicKey)),
        )
        val digest = GameEventSigner.stakeDigest(
            matchId = request.matchId,
            payer = request.payer,
            payee = request.payee,
            amountUnits = request.amountUnits,
            nonce = request.nonce,
            expiresAt = request.expiresAt,
            envelopeHash = hex(payload.envelopeHashHex),
        )
        assertTrue(
            "the signature does not verify against the wallet's own key",
            NativeDilithium.verify(publicKey, digest, hex(payload.signatureHex)),
        )
        assertEquals(DILITHIUM_SIGNATURE_BYTES, hex(payload.signatureHex).size)

        // Signing a stake is not preparing a transfer: the wallet holds nothing in its retry slot.
        assertNull("a stake must not become an unresolved transfer", controller.state.unresolvedTransfer)
        assertNull(controller.state.error)
    }

    /**
     * The device's SHA3-256 reproduces the digest the node, the website and the JVM tests all pin. If the native
     * library hashed differently, every stake this app signed would be refused — and the JVM suite could not see it.
     */
    @Test
    fun theDeviceHashesThePinnedStakeVector() {
        val preimage = GameEventSigner.stakePreimage(
            matchId = "abcdef0123456789",
            payer = "1".repeat(64),
            payee = "2".repeat(64),
            amountUnits = GameEventSigner.STAKE_UNITS,
            nonce = "abcdef0123456789",
            expiresAt = 1_800_000_000L,
            envelopeHash = hex("aa9a50356d35e58947e230d77468e5cdc1435a57015a270a3e7797cadd80a4ce"),
        )
        assertEquals(247, preimage.size)
        assertEquals(
            "the device hashes a different digest than the server pins",
            "d5d9c6c397ebddf5d28f55ead675a40d5a673225a3da914a36abede9a4597638",
            GameEventSigner.toHex(NativeDilithium.sha3_256(preimage)),
        )
    }

    /** A locked wallet signs no stake at all, and says so, rather than handing out a signature. */
    @Test
    fun aLockedWalletSignsNoStake() {
        val seeded = store.load() ?: throw AssertionError("the wallet store is empty before the test ran")
        val controller = unlockedController()
        controller.lock()

        val payload = runBlocking { controller.signMatchStake(stakeRequest(seeded.address, opponentAddress())) }

        assertNull("a locked wallet produced a stake", payload)
        assertNotNull("the refusal is not explained to the player", controller.state.error)
    }

    /** The transient fields of a signed transfer are zeroed, not merely dropped, once it has been copied out. */
    @Test
    fun theTransientFieldsAreZeroedByAWipe() {
        val seeded = store.load() ?: throw AssertionError("the wallet store is empty before the test ran")
        val seed = WalletCrypto.deriveSeed(context, phrase)
        val transfer = try {
            TransactionSigner.sign(
                seed = seed,
                publicKeyHex = seeded.publicKeyHex,
                sender = seeded.address,
                recipient = opponentAddress(),
                amount = 100,
                fee = 10,
                nonce = 1,
                timestamp = System.currentTimeMillis() / 1_000L,
            )
        } finally {
            seed.fill(0)
        }
        assertTrue("the nullifier was not 32 bytes", transfer.nullifier.size == 32)
        transfer.wipeTransient()
        assertArrayEquals("the nullifier survived the wipe", ByteArray(32), transfer.nullifier)
        assertArrayEquals(
            "the signature survived the wipe",
            ByteArray(DILITHIUM_SIGNATURE_BYTES),
            transfer.signature,
        )
    }

    // --- the service's own check ------------------------------------------------------------------

    /**
     * The live service accepts the stake this device signed: `verify_stake` recomputes the digest, checks the payer
     * derived from the key, and holds the row. That is the one assertion a fake cannot make — it is the server
     * agreeing that the bytes, the key and the envelope are one statement.
     */
    @Test
    fun theServiceAcceptsTheStakeThisDeviceSigned() {
        val seeded = store.load() ?: throw AssertionError("the wallet store is empty before the test ran")
        val opponentPublicKey = NativeDilithium.publicKey(opponentSeed)
        val opponentAddress =
            try {
                WalletCrypto.toHex(NativeDilithium.sha3_256(opponentPublicKey))
            } finally {
                opponentPublicKey.fill(0)
            }
        val chainId = chessChainId()
        val matchId = "stake-" + ByteArray(8).also(SecureRandom()::nextBytes).joinToString("") { "%02x".format(it) }
        val api = UltraNetGamesApi(baseUrl = BASE_URL)
        declareTwoWalletMatch(api, chainId, matchId, seeded.address, seeded.publicKeyHex, opponentAddress)

        val controller = unlockedController()
        val request = stakeRequest(seeded.address, opponentAddress, matchId)
        val payload = runBlocking { controller.signMatchStake(request) }
            ?: throw AssertionError("an unlocked wallet refused to sign: ${controller.state.error}")
        val body = matchStakeBody(
            payer = payload.payer,
            payee = payload.payee,
            amountUnits = payload.amountUnits,
            nonce = payload.nonce,
            expiresAt = payload.expiresAt,
            envelopeHex = payload.envelopeHex,
            envelopeHashHex = payload.envelopeHashHex,
            publicKeyHex = payload.publicKeyHex,
            signatureHex = payload.signatureHex,
        )
        val report =
            when (val answer = runBlocking { api.declareStake(CHESS_REGISTRY_ID, matchId, body) }) {
                is GamesResult.Ok -> answer.value
                is GamesResult.Refused ->
                    throw AssertionError("the service refused the stake: ${answer.code} ${answer.message}")
                is GamesResult.Unavailable ->
                    throw AssertionError("no games service answered at $BASE_URL: ${answer.message}")
            }
        assertEquals("held", report.state)
        assertEquals(100L, report.amountUnits)
        assertEquals("the service held a different envelope", payload.envelopeHashHex, report.envelopeHash)
        assertEquals(seeded.address, report.payer)
    }

    // --- plumbing ---------------------------------------------------------------------------------

    private fun unlockedController(): WalletController =
        runBlocking {
            val controller = WalletController(context, api = SilentWalletApi(), appChainApi = UnusedGateway)
            controller.initialize()
            controller.unlock(password.toCharArray())
            assertTrue("the wallet should be unlocked for the signing half", controller.state.unlocked)
            controller
        }

    private fun opponentAddress(): String {
        val publicKey = NativeDilithium.publicKey(opponentSeed)
        return try {
            WalletCrypto.toHex(NativeDilithium.sha3_256(publicKey))
        } finally {
            publicKey.fill(0)
        }
    }

    private fun stakeRequest(payer: String, payee: String, matchId: String = freshMatchId()) = MatchStakeRequest(
        matchId = matchId,
        payer = payer,
        payee = payee,
        transferNonce = 1,
        transferTimestamp = System.currentTimeMillis() / 1_000L,
        fee = 10,
        gasLimit = ULTRA_GAS_LIMIT,
        gasPrice = ULTRA_GAS_PRICE,
        nonce = ByteArray(16).also(SecureRandom()::nextBytes).joinToString("") { "%02x".format(it) },
        expiresAt = System.currentTimeMillis() / 1_000L + 3_600L,
    )

    private fun freshMatchId(): String =
        "stake-" + ByteArray(8).also(SecureRandom()::nextBytes).joinToString("") { "%02x".format(it) }

    /**
     * The chain chess plays on, taken from the service's own status route.
     *
     * Not from `/explore`: that lists *published* games, and a QA deployment has none — the built-in rows exist and
     * are playable while the marketplace is empty. The status route reports every game the service will accept a
     * result for, with its chain, which is exactly what a declaration has to name.
     */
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

    /**
     * A match between two wallets is only `active` when both have signed, so the opponent key signs the same
     * declaration this device's wallet does. That is the shape of a real PvP game, not a shortcut.
     */
    private fun declareTwoWalletMatch(
        api: UltraNetGamesApi,
        chainId: Int,
        matchId: String,
        payer: String,
        payerPublicKeyHex: String,
        opponent: String,
    ) {
        val nonce = "0123456789abcdef"
        val timestamp = System.currentTimeMillis() / 1_000L
        fun signature(seed: ByteArray): Pair<String, String> {
            val digest = GameEventSigner.matchDigest(
                gameId = CHESS_REGISTRY_ID,
                chainId = chainId,
                matchId = matchId,
                white = payer,
                black = opponent,
                nonce = nonce,
                timestamp = timestamp,
            )
            val publicKey = NativeDilithium.publicKey(seed)
            return try {
                GameEventSigner.toHex(publicKey) to GameEventSigner.toHex(NativeDilithium.sign(seed, digest))
            } finally {
                publicKey.fill(0)
                digest.fill(0)
            }
        }
        val seed = WalletCrypto.deriveSeed(context, phrase)
        val (_, createSignature) = try {
            signature(seed)
        } finally {
            seed.fill(0)
        }
        val (opponentPublicKeyHex, joinSignature) = signature(opponentSeed)

        for ((action, publicKey, signatureHex) in listOf(
            Triple("create", payerPublicKeyHex, createSignature),
            Triple("join", opponentPublicKeyHex, joinSignature),
        )) {
            val answer = runBlocking {
                api.registerMatch(
                    action = action,
                    gameId = CHESS_REGISTRY_ID,
                    chainId = chainId,
                    matchId = matchId,
                    white = payer,
                    black = opponent,
                    nonce = nonce,
                    timestamp = timestamp,
                    publicKeyHex = publicKey,
                    signatureHex = signatureHex,
                )
            }
            when (answer) {
                is GamesResult.Ok -> Unit
                is GamesResult.Refused ->
                    throw AssertionError("the $action of $matchId was refused: ${answer.code} ${answer.message}")
                is GamesResult.Unavailable ->
                    throw AssertionError("no games service answered at $BASE_URL: ${answer.message}")
            }
        }
    }

    private fun hex(value: String): ByteArray {
        require(value.length % 2 == 0) { "hex is not an even number of characters" }
        return ByteArray(value.length / 2) { index ->
            value.substring(index * 2, index * 2 + 2).toInt(16).toByte()
        }
    }

    private class SilentWalletApi : WalletApi {
        override fun account(address: String) = AccountSnapshot(
            address = address,
            balanceBaseUnits = 0,
            nonce = 0,
            decimals = ULTRA_DECIMALS,
            updatedAt = 0,
        )

        override fun history(address: String, limit: Int): List<TransactionRecord> = emptyList()

        override fun estimate(recipient: String, amount: Long) =
            FeeEstimate(recipient, amount, 10, ULTRA_GAS_LIMIT, ULTRA_GAS_PRICE, amount + 10)

        override fun submit(transfer: SignedTransfer): TransactionRecord =
            throw AssertionError("a stake must not submit a transfer")

        override fun transactionStatus(hash: String): TransactionRecord =
            throw AssertionError("a stake does not poll the node")
    }

    private object UnusedGateway : AppChainGateway {
        override suspend fun appChainLedger(): AppChainLedger = AppChainLedger(
            terms = AppChainTerms(
                version = 5,
                recipient = "appchain",
                registerFeeBaseUnits = 10_000L,
                anchorFeeBaseUnits = 1_000L,
                transferFeeBaseUnits = 1_000L,
                activationHeight = 0L,
            ),
            chains = emptyList(),
        )

        override suspend fun appChainAnchors(chainId: Int, limit: Int, from: Long): List<AppChainAnchorRecord> =
            emptyList()

        override suspend fun submitAppChain(tx: cc.ultranet.ultraverse.wallet.SignedAppChainTransaction): AppChainSubmission =
            throw AssertionError("a stake is not an AppChain transaction")
    }

    private companion object {
        const val BASE_URL = "http://10.0.2.2:8095/api/games"
    }
}
