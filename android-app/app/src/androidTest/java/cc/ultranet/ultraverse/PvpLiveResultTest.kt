package cc.ultranet.ultraverse

import android.util.Base64
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.ChessEndingFlow
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessPayload
import cc.ultranet.ultraverse.ui.chess.ChessResignOutcome
import cc.ultranet.ultraverse.ui.chess.EventSubmission
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.PvpBoardFlow
import cc.ultranet.ultraverse.ui.chess.pvpWallet
import cc.ultranet.ultraverse.ui.chess.PvpLobbyFlow
import cc.ultranet.ultraverse.ui.chess.PvpLobbyOutcome
import cc.ultranet.ultraverse.ui.chess.PvpPlyOutcome
import cc.ultranet.ultraverse.ui.chess.PvpStakeFlow
import cc.ultranet.ultraverse.ui.chess.PvpStakeOutcome
import cc.ultranet.ultraverse.ui.chess.ChessGameSnapshot
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.wallet.EncryptedWalletStore
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.MatchStake
import cc.ultranet.ultraverse.wallet.MatchStakePayload
import cc.ultranet.ultraverse.wallet.MatchStakeRequest
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.PvpStakeTerms
import cc.ultranet.ultraverse.wallet.SignedGameMessage
import cc.ultranet.ultraverse.wallet.StoredWallet
import cc.ultranet.ultraverse.wallet.TransactionSigner
import cc.ultranet.ultraverse.wallet.WALLET_VERSION
import cc.ultranet.ultraverse.wallet.WalletController
import cc.ultranet.ultraverse.wallet.WalletCrypto
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The same result event, signed by two different keys, against the live service.
 *
 * One match is declared, staked on both sides, begun, and two plies are played. Then a `result` over those two plies
 * is submitted **twice** — once signed by the opponent's key and once by this phone's wallet — from the same fields.
 * That is the isolation: a message that is wrong fails both, and a signature path that is wrong fails one.
 *
 * The submission lambda logs every field it sends, so the failure is a request to read rather than a mystery.
 */
@RunWith(AndroidJUnit4::class)
class PvpLiveResultTest {

    private companion object {
        const val BASE_URL = "http://10.0.2.2:8095/api/games"
        const val TAG = "PVP"
    }

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val password = "correct horse battery"
    private val store by lazy { EncryptedWalletStore(context) }
    private val api by lazy { UltraNetGamesApi(baseUrl = BASE_URL) }

    private val whitePhrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
    private val blackPhrase =
        "legal winner thank year wave sausage worth useful legal winner thank yellow"

    private lateinit var blackSeed: ByteArray
    private lateinit var blackAddress: String
    private lateinit var blackPublicKey: String

    @Before
    fun seedWallet() {
        val seed = WalletCrypto.deriveSeed(context, whitePhrase)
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
        blackSeed = WalletCrypto.deriveSeed(context, blackPhrase)
        val black = WalletCrypto.deriveIdentity(blackSeed)
        blackAddress = black.address
        blackPublicKey = black.publicKeyHex
    }

    @After
    fun removeTheSeededWallet() {
        store.delete()
        if (::blackSeed.isInitialized) blackSeed.fill(0)
    }

    private fun blackSign(preimage: ByteArray): SignedGameMessage {
        val digest = NativeDilithium.sha3_256(preimage)
        val signature = try {
            NativeDilithium.sign(blackSeed, digest)
        } finally {
            digest.fill(0)
        }
        return SignedGameMessage(blackAddress, blackPublicKey, WalletCrypto.toHex(signature))
    }

    private fun blackStake(request: MatchStakeRequest): MatchStakePayload {
        val transfer = TransactionSigner.sign(
            seed = blackSeed,
            publicKeyHex = blackPublicKey,
            sender = request.payer,
            recipient = request.payee,
            amount = request.amountUnits,
            fee = request.fee,
            nonce = request.transferNonce,
            timestamp = request.transferTimestamp,
            gasLimit = request.gasLimit,
            gasPrice = request.gasPrice,
        )
        val envelope = MatchStake.envelopeBytes(transfer)
        val envelopeHash = NativeDilithium.sha3_256(envelope)
        val digest = GameEventSigner.stakeDigest(
            matchId = request.matchId,
            payer = request.payer,
            payee = request.payee,
            amountUnits = request.amountUnits,
            nonce = request.nonce,
            expiresAt = request.expiresAt,
            envelopeHash = envelopeHash,
        )
        val signature = try {
            NativeDilithium.sign(blackSeed, digest)
        } finally {
            digest.fill(0)
        }
        return MatchStakePayload(
            matchId = request.matchId,
            payer = request.payer,
            payee = request.payee,
            amountUnits = request.amountUnits,
            nonce = request.nonce,
            expiresAt = request.expiresAt,
            envelopeHex = WalletCrypto.toHex(envelope),
            envelopeHashHex = WalletCrypto.toHex(envelopeHash),
            publicKeyHex = blackPublicKey,
            signatureHex = WalletCrypto.toHex(signature),
        )
    }

    private suspend fun unlocked(): WalletController {
        val controller = WalletController(context, api = PvpSilentWalletApi(), appChainApi = PvpUnusedGateway)
        controller.initialize()
        controller.unlock(password.toCharArray())
        check(controller.state.unlocked) { "the wallet did not unlock" }
        return controller
    }

    private fun chainId(): Int {
        val connection = java.net.URL("$BASE_URL/status").openConnection() as java.net.HttpURLConnection
        connection.connectTimeout = 5_000
        connection.readTimeout = 10_000
        val body = try {
            JSONObject(connection.inputStream.bufferedReader(Charsets.UTF_8).use { it.readText() })
        } finally {
            connection.disconnect()
        }
        val games = body.optJSONArray("games") ?: error("no games in $body")
        for (index in 0 until games.length()) {
            val game = games.getJSONObject(index)
            if (game.optString("game") == "chess") return game.getInt("chain_id")
        }
        error("the service does not serve chess")
    }

    private fun lobby(address: String, sign: suspend (ByteArray) -> SignedGameMessage?, chain: Int) =
        PvpLobbyFlow(
            address = { address },
            sign = sign,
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
            chainId = chain,
        )

    private fun stakes(address: String, sign: suspend (MatchStakeRequest) -> MatchStakePayload?) =
        PvpStakeFlow(
            address = { address },
            read = { gameId, matchId -> api.registeredMatch(gameId, matchId) },
            terms = { _, _ ->
                PvpStakeTerms(
                    accountNonce = 0,
                    // `max(1, amount / 100)`: what the node answers for 100 base units, and the floor the guard checks.
                    fee = 1,
                    // The limit travels inside the signature, so a fake that invents one models a transfer the
                    // chain would never mine. This is what the node answers for a Dilithium transfer.
                    gasLimit = cc.ultranet.ultraverse.wallet.ULTRA_GAS_LIMIT,
                    gasPrice = cc.ultranet.ultraverse.wallet.ULTRA_GAS_PRICE,
                    serverNowSeconds = System.currentTimeMillis() / 1_000L,
                    lifetimeSeconds = 3_600,
                )
            },
            sign = sign,
            declare = { gameId, matchId, body -> api.declareStake(gameId, matchId, body) },
        )

    private fun board(address: String, sign: suspend (ByteArray) -> SignedGameMessage?, chain: Int) =
        PvpBoardFlow(
            wallet = pvpWallet(sign),
            read = { gameId, matchId -> api.matchMoves(gameId, matchId) },
            readMatch = { gameId, matchId -> api.registeredMatch(gameId, matchId) },
            startRequest = { gameId, matchId, chainId, nonce, timestamp, pk, sig ->
                api.startMatch(gameId, matchId, chainId, nonce, timestamp, pk, sig)
            },
            moveRequest = { gameId, matchId, chainId, ply, move, nonce, timestamp, pk, sig ->
                api.submitMove(gameId, matchId, chainId, ply, move, nonce, timestamp, pk, sig)
            },
            chainId = chain,
        )

    /** A match begun and two plies played: white's e2e4 and black's e7e5. */
    private fun preparedMatch(controller: WalletController, chain: Int): String {
        val white = controller.state.storedWallet?.address ?: error("no wallet")
        return runBlocking {
            val created = lobby(white, { controller.signGameMessage(it) }, chain).create(blackAddress)
            val code = (created as? PvpLobbyOutcome.Created)?.code
                ?: throw AssertionError("the declaration was refused: $created")
            val joined = lobby(blackAddress, { blackSign(it) }, chain).join(code)
            assertTrue("the opponent could not join: $joined", joined is PvpLobbyOutcome.Joined)

            val blackHeld = stakes(blackAddress) { blackStake(it) }.stake(code)
            assertTrue("the opponent's stake was refused: $blackHeld", blackHeld !is PvpStakeOutcome.Refused)
            val whiteHeld = stakes(white) { controller.signMatchStake(it) }.stake(code)
            assertTrue("this phone's stake was refused: $whiteHeld", whiteHeld !is PvpStakeOutcome.Refused)

            val begun = board(white, { controller.signGameMessage(it) }, chain).begin(code)
            assertTrue("the match did not begin: $begun", begun is cc.ultranet.ultraverse.ui.chess.PvpBoardOutcome.Playing)

            // Scholar's mate, seven plies: a result needs a *finished* game, and the referee is the one who says so.
            val plies = listOf(
                1 to ("e2e4" to "white"),
                2 to ("e7e5" to "black"),
                3 to ("d1h5" to "white"),
                4 to ("b8c6" to "black"),
                5 to ("f1c4" to "white"),
                6 to ("g8f6" to "black"),
                7 to ("h5f7" to "white"),
            )
            val whiteBoard = board(white, { controller.signGameMessage(it) }, chain)
            val blackBoardFlow = board(blackAddress, { blackSign(it) }, chain)
            for ((ply, move) in plies) {
                val (uci, side) = move
                val answer = if (side == "white") {
                    whiteBoard.send(code, ply, uci, side)
                } else {
                    blackBoardFlow.send(code, ply, uci, side)
                }
                assertTrue("ply $ply ($uci) was refused: $answer", answer is PvpPlyOutcome.Sent)
            }
            val finished = (api.matchMoves(CHESS_REGISTRY_ID, code) as GamesResult.Ok).value
            assertEquals("the game the transcript holds is not finished", "white_wins", finished.outcome)
            MatchCode.normalize(code) ?: code
        }
    }

    private var signedPreimage: String = "-"

    private fun hexOf(text: String): ByteArray =
        ByteArray(text.length / 2) { index -> text.substring(index * 2, index * 2 + 2).toInt(16).toByte() }

    /** The ending flow for one side, with the submission logged so a refusal names its own request. */
    private fun ending(
        who: String,
        sign: suspend (ByteArray) -> SignedGameMessage?,
        label: String,
    ) = ChessEndingFlow(
        address = { who },
        sign = { preimage ->
            val copy = preimage.copyOf()
            signedPreimage = GameEventSigner.toHex(copy)
            sign(preimage)
        },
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
        submit = { event: EventSubmission ->
            val rebuilt = GameEventSigner.preimage(
                kind = event.kind,
                gameId = event.gameId,
                chainId = event.chainId,
                matchId = event.matchId,
                stateCommitment = hexOf(event.stateCommitmentHex),
                white = event.white,
                black = event.black,
                side = event.side,
                nonce = event.nonce,
                timestamp = event.timestamp,
            )
            Log.i(TAG, "$label REBUILT=${GameEventSigner.toHex(rebuilt)}")
            Log.i(TAG, "$label SIGNED=$signedPreimage")
            api.submitSignedEvent(
                gameId = event.gameId,
                chainId = event.chainId,
                matchId = event.matchId,
                kind = event.kind,
                side = event.side,
                payloadHex = event.payloadHex,
                stateCommitmentHex = event.stateCommitmentHex,
                white = event.white,
                black = event.black,
                nonce = event.nonce,
                timestamp = event.timestamp,
                proofs = event.proofs,
            )
        },
    )

    private fun snapshot(code: String, side: Side, opponent: String) = ChessGameSnapshot(
        matchId = code,
        startFen = null,
        moves = listOf(
            Move(from = 52, to = 36),
            Move(from = 12, to = 28),
            Move(from = 59, to = 31),
            Move(from = 1, to = 18),
            Move(from = 61, to = 34),
            Move(from = 6, to = 21),
            Move(from = 31, to = 13),
        ),
        side = side,
        mode = ChessMode.Classic,
        opponent = opponent,
        declared = true,
    )

    @Test
    fun the_same_result_signed_by_the_opponents_key_settles_the_match() {
        val chain = chainId()
        val controller = runBlocking { unlocked() }
        val white = controller.state.storedWallet?.address ?: error("no wallet")
        val code = preparedMatch(controller, chain)

        // Black reports: side 1, its own claim (a loss, which is what the board will say).
        val answer = runBlocking {
            ending(blackAddress, { blackSign(it) }, "BLACK").report(
                snapshot(code, Side.Black, white),
                ChessPayload.claimFor(winner = "white", myColour = "black"),
            )
        }
        Log.i(TAG, "BLACK_RESULT=$answer")
        assertTrue("the opponent's own signature was refused: $answer", answer is ChessResignOutcome.Recorded)
        assertEquals(
            "the match did not settle",
            "settled",
            ((runBlocking { api.registeredMatch(CHESS_REGISTRY_ID, code) }) as GamesResult.Ok).value.state,
        )
    }

    @Test
    fun the_same_result_signed_by_this_wallet_also_settles_the_match() {
        val chain = chainId()
        val controller = runBlocking { unlocked() }
        val white = controller.state.storedWallet?.address ?: error("no wallet")
        val code = preparedMatch(controller, chain)

        val answer = runBlocking {
            ending(white, { controller.signGameMessage(it) }, "WHITE").report(
                snapshot(code, Side.White, blackAddress),
                ChessPayload.claimFor(winner = "white", myColour = "white"),
            )
        }
        Log.i(TAG, "WHITE_RESULT=$answer")
        assertTrue("this wallet's own signature was refused: $answer", answer is ChessResignOutcome.Recorded)
    }
}
