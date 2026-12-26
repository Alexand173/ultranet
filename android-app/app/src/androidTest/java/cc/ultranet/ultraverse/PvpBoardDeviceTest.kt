package cc.ultranet.ultraverse

import android.util.Base64
import android.util.Log
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.PvpBoardFlow
import cc.ultranet.ultraverse.ui.chess.PvpWallet
import cc.ultranet.ultraverse.ui.chess.pvpWallet
import cc.ultranet.ultraverse.ui.chess.PvpDestination
import cc.ultranet.ultraverse.ui.chess.PvpLobbyFlow
import cc.ultranet.ultraverse.ui.chess.PvpLobbyOutcome
import cc.ultranet.ultraverse.ui.chess.PvpPlyOutcome
import cc.ultranet.ultraverse.ui.chess.PvpStakeFlow
import cc.ultranet.ultraverse.ui.chess.PvpStakeOutcome
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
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
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The PvP board on a device, entered the way a player enters it: the lobby's stake card, `Start the game`, and only
 * then the board.
 *
 * # Two players on one device
 *
 * The match needs two wallets — the service refuses a match between one wallet and itself — and a phone has one open
 * wallet at a time. So this phone plays White with its own real `WalletController` (the same code path a player uses,
 * including the stake and every signature), and the opponent is a fixed testing seed whose signatures are made here
 * with `NativeDilithium`. The opponent is played through the same injected flows the screens use, never through a
 * shortcut: `PvpLobbyFlow.join`, `PvpStakeFlow.stake`, `PvpBoardFlow.send`.
 *
 * # Why the screen is `PvpDestination` and not `PvpBoardScreen`
 *
 * Because the transition is the thing being tested. §4 of the plan says the board opens when the service says the
 * match is `playing`, and that `Start the game` lives on the stake card. A test that mounted the board directly would
 * prove the board works and say nothing about the two buttons that lead to it. This mounts the real destination, so
 * the press on `pvp-start-game` is what opens the board, and a reconnect to a `playing` match reaches it through
 * `pvp-open-board`.
 *
 * # What is asserted, and what is not
 *
 * Asserted: the transcript is the state (every ply appears on the other side), a tap out of turn signs nothing, the
 * referee's verdict reaches the screen, and reporting it settles the match. Not asserted: that money moved. The stake
 * transfers are signed but these wallets hold nothing on chain 3, so the collection worker will fail the charge and
 * say so in `match_charges`; paying from a funded wallet is a two-device, LIVE step.
 */
@RunWith(AndroidJUnit4::class)
class PvpBoardDeviceTest {

    private companion object {
        /** The host's loopback as the emulator sees it: the QA service listens on the host's 127.0.0.1:8095. */
        const val BASE_URL = "http://10.0.2.2:8095/api/games"
        const val TAG = "PVP"
    }

    @get:Rule
    val compose = createComposeRule()

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val password = "correct horse battery"
    private val store by lazy { EncryptedWalletStore(context) }
    private val api by lazy { UltraNetGamesApi(baseUrl = BASE_URL) }

    /** This phone's wallet: White, and the only key `WalletController` holds. */
    private val whitePhrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"

    /** The opponent: Black, and a testing seed with nothing behind it. */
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

    // ---------------------------------------------------------------- the opponent's key

    /** One message signed by the opponent: the same digest-then-sign shape the wallet controller uses. */
    private fun blackSign(preimage: ByteArray): SignedGameMessage {
        val digest = NativeDilithium.sha3_256(preimage)
        val signature = try {
            NativeDilithium.sign(blackSeed, digest)
        } finally {
            digest.fill(0)
        }
        return SignedGameMessage(
            address = blackAddress,
            publicKeyHex = blackPublicKey,
            signatureHex = WalletCrypto.toHex(signature),
        )
    }

    /** The opponent's half of a stake: a transfer signed in advance, and the stake that commits to it. */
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

    private fun blackLobby(chain: Int) = PvpLobbyFlow(
        address = { blackAddress },
        sign = { preimage -> blackSign(preimage) },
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

    private fun blackStakes() = PvpStakeFlow(
        address = { blackAddress },
        read = { gameId, matchId -> api.registeredMatch(gameId, matchId) },
        // The terms the node would supply. These wallets hold nothing, and the run is about the protocol: a stake is
        // signed and stored, and what the ledger later makes of the transfer is the collection worker's problem.
        // The gas limit still has to be the network's: it travels inside the signature, and a limit below
        // `calculate_gas()` makes the envelope unminable no matter who submits it afterwards.
        terms = { _, _ ->
            PvpStakeTerms(
                accountNonce = 0,
                // `max(1, amount / 100)`: what the node answers for 100 base units, and the floor the guard checks.
                fee = 1,
                gasLimit = cc.ultranet.ultraverse.wallet.ULTRA_GAS_LIMIT,
                gasPrice = cc.ultranet.ultraverse.wallet.ULTRA_GAS_PRICE,
                serverNowSeconds = System.currentTimeMillis() / 1_000L,
                lifetimeSeconds = 3_600,
            )
        },
        sign = { request -> blackStake(request) },
        declare = { gameId, matchId, body -> api.declareStake(gameId, matchId, body) },
    )

    private fun blackBoard(chain: Int) = PvpBoardFlow(
        wallet = pvpWallet { preimage -> blackSign(preimage) },
        read = { gameId, matchId -> api.matchMoves(gameId, matchId) },
        readMatch = { gameId, matchId -> api.registeredMatch(gameId, matchId) },
        startRequest = { gameId, matchId, chainId, nonce, timestamp, publicKeyHex, signatureHex ->
            api.startMatch(gameId, matchId, chainId, nonce, timestamp, publicKeyHex, signatureHex)
        },
        moveRequest = { gameId, matchId, chainId, ply, move, nonce, timestamp, publicKeyHex, signatureHex ->
            api.submitMove(gameId, matchId, chainId, ply, move, nonce, timestamp, publicKeyHex, signatureHex)
        },
        chainId = chain,
    )

    // ---------------------------------------------------------------- the phone's wallet

    private suspend fun unlocked(): WalletController {
        val controller = WalletController(context, api = PvpSilentWalletApi(), appChainApi = PvpUnusedGateway)
        controller.initialize()
        controller.unlock(password.toCharArray())
        check(controller.state.unlocked) { "the wallet did not unlock" }
        return controller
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

    /** This phone's own lobby flow, for a read the screen has already made: the same wiring, asked directly. */
    private fun whiteLobby(controller: WalletController, chain: Int) = PvpLobbyFlow(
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
        chainId = chain,
    )

    // ---------------------------------------------------------------- screen helpers

    private fun tagged(tag: String) = compose.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()

    private fun textOf(tag: String): String =
        compose.onNodeWithTag(tag).fetchSemanticsNode().config
            .getOrNull(SemanticsProperties.Text)
            ?.joinToString(" ") { line -> line.text }
            .orEmpty()

    /** The text of [tag], or null while the node is not on screen yet — which is how most of this test waits. */
    private fun textOrNull(tag: String): String? = try {
        textOf(tag)
    } catch (missing: AssertionError) {
        null
    }

    /**
     * Wait for the screen to say something, moving both clocks it depends on.
     *
     * The screens read the service on a `delay` loop. Under the Compose test rule that delay is **virtual time**, so
     * a real-time sleep waits for something that can never happen: this advances the clock a poll interval at a time
     * and then gives the network the real half-second it needs. The first version of this test slept in real time and
     * reported a lobby that never noticed the opponent had joined, while the service had said `active` all along.
     */
    private fun awaitScreen(what: String, rounds: Int = 120, probe: () -> Boolean) {
        repeat(rounds) {
            if (probe()) return
            compose.mainClock.advanceTimeBy(3_000)
            compose.waitForIdle()
            Thread.sleep(500)
        }
        throw AssertionError("the screen never showed $what after $rounds polls; it shows ${onScreen()}")
    }

    /**
     * What the lobby is saying, for a failure that cannot show a screenshot.
     *
     * The emulator's screencap is black here, so a timeout with "it never showed X" is a dead end. These are the
     * screen's own words, and the state the service holds, which is what the screen is reading.
     */
    private fun onScreen(): String {
        val tags = listOf(
            "pvp-code",
            "pvp-match-state",
            "pvp-stake-state",
            "pvp-stake-error",
            "pvp-ready",
            "pvp-start-error",
            "pvp-board-state",
            "pvp-board-plies",
            "pvp-board-detail",
            "pvp-report-note",
        )
        val said = tags.joinToString("; ") { tag -> "$tag=${textOrNull(tag) ?: "-"}" }
        return "$said; start=${tagged("pvp-start-game")} stake=${tagged("pvp-sign-stake")} board=${tagged("pvp-board-state")}"
    }

    /** Tap a square by the name in its content description — the same names a screen reader announces. */
    private fun tap(square: String) {
        compose.onNode(hasContentDescription(square, substring = true)).performClick()
        compose.waitForIdle()
    }

    private fun transcript(code: String): UltraNetGamesApi.MovesReport {
        val answer = runBlocking { api.matchMoves(CHESS_REGISTRY_ID, code) }
        return (answer as? GamesResult.Ok)?.value
            ?: throw AssertionError("the transcript could not be read: $answer")
    }

    /** Wait until the *board* knows about ply [plies] — the screen, not only the service. */
    private fun awaitBoardPly(plies: Int) {
        awaitScreen("$plies plies on the board") { textOf("pvp-board-plies") == "$plies plies" }
    }

    private fun awaitPly(code: String, plies: Int) {
        val until = System.currentTimeMillis() + 60_000
        while (System.currentTimeMillis() < until) {
            if (transcript(code).plies >= plies) return
            Thread.sleep(1_000)
        }
        throw AssertionError(
            "the transcript never reached $plies plies (it is ${transcript(code).plies}: ${transcript(code).moves}); " +
                "the screen says ${onScreen()}",
        )
    }

    // ---------------------------------------------------------------- the run

    @Test
    fun the_stake_card_starts_the_game_and_the_board_plays_the_transcript() {
        val chain = chainId()
        val controller = runBlocking { unlocked() }
        val white = controller.state.storedWallet?.address ?: error("no wallet")

        compose.mainClock.autoAdvance = false
        compose.setContent {
            UltraVerseTheme {
                PvpDestination(controller = controller, gamesApi = api, onLeave = {})
            }
        }
        compose.waitForIdle()

        // ---- the lobby: name the opponent and let the service issue the code -------------------
        // The lobby opens on the side that receives a code; this phone is the one that declares, so it switches to
        // that pane first. The toggle is the player's own choice, so the test makes it as a player would.
        compose.onNodeWithTag("pvp-pane-join").performClick()
        awaitScreen("the address field") { tagged("pvp-address-field") }
        compose.onNodeWithTag("pvp-address-field").performTextInput(blackAddress)
        compose.onNodeWithTag("pvp-create").performClick()
        awaitScreen("the match code") { textOrNull("pvp-code")?.isNotBlank() == true }
        // The screen shows the code the way a player reads it out, in four groups of four; the API takes the id.
        val shown = textOf("pvp-code")
        val code = MatchCode.normalize(shown) ?: error("the lobby issued a code this app cannot read: '$shown'")
        Log.i(TAG, "DECLARED=$code")
        assertTrue("the lobby did not issue a match code", code.isNotEmpty())

        // ---- the opponent joins and stakes its own side, with its own key ----------------------
        val joined = runBlocking { blackLobby(chain).join(code) }
        assertTrue("the opponent could not join: $joined", joined is PvpLobbyOutcome.Joined)
        val blackHeld = runBlocking { blackStakes().stake(code) }
        assertTrue(
            "the opponent's stake was refused: $blackHeld",
            blackHeld is PvpStakeOutcome.Held || blackHeld is PvpStakeOutcome.Waiting,
        )

        // What the lobby's own read says right now. If this is `active` and the screen still shows the waiting
        // pane, the screen's poll is the thing that is wrong, not the service.
        val seen = runBlocking { whiteLobby(controller, chain).status(code) }
        Log.i(TAG, "STATUS_AFTER_JOIN=$seen")

        // ---- this phone stakes through the card, and the service then says both are held -------
        awaitScreen("this phone's stake button ($seen)") { tagged("pvp-sign-stake") }
        compose.onNodeWithTag("pvp-sign-stake").performClick()
        awaitScreen("both stakes confirmed") {
            runCatching { textOf("pvp-stake-state") }.getOrNull() == "Both stakes confirmed"
        }

        // `Start the game` is on the card while the match is `active`; the board is not open yet.
        awaitScreen("Start the game") { tagged("pvp-start-game") }
        assertTrue("the board opened before the game began", !tagged("pvp-board-state"))

        // ---- the press that begins the match, and the board it opens --------------------------
        compose.onNodeWithTag("pvp-start-game").performClick()
        awaitScreen("the board") { tagged("pvp-board-state") }
        val afterStart = transcript(code)
        assertEquals("the service began the match", "playing", afterStart.matchState)
        assertEquals("no ply has been played yet", 0, afterStart.plies)
        assertEquals("White is on move", "white", afterStart.turn)
        Log.i(TAG, "PLAYING=$code")

        // ---- a ply this phone plays ----------------------------------------------------------
        tap("e2")
        tap("e4")
        awaitPly(code, 1)
        awaitBoardPly(1)
        assertEquals("the service stored the move this phone made", listOf("e2e4"), transcript(code).moves)

        // ---- a tap out of turn signs nothing -------------------------------------------------
        // Black is on move, so the board is not enabled: this must cost neither a ply nor a signature.
        tap("d2")
        tap("d4")
        Thread.sleep(2_000)
        assertEquals("a tap out of turn moved a piece", 1, transcript(code).plies)
        assertTrue("the board is still this phone's", !tagged("pvp-report"))

        // ---- the opponent's ply arrives through the poll -------------------------------------
        val blackFlow = blackBoard(chain)

        val blackMove = runBlocking { blackFlow.send(code, 2, "e7e5", "black") }
        assertTrue("the opponent's move was refused: $blackMove", blackMove is PvpPlyOutcome.Sent)
        awaitPly(code, 2)
        awaitBoardPly(2)

        // ---- reconnect: a `playing` match is entered from the card, not started again --------
        compose.onAllNodesWithText("Back")[0].performClick()
        awaitScreen("the lobby again") { textOrNull("pvp-ready") == "Game in progress" }
        awaitScreen("Open the board") { tagged("pvp-open-board") }
        assertTrue("a playing match must not offer to start again", !tagged("pvp-start-game"))
        compose.onNodeWithTag("pvp-open-board").performClick()
        awaitScreen("the board after reconnecting") { tagged("pvp-board-state") }

        // ---- to the end of the game ----------------------------------------------------------
        // 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7#
        tap("d1")
        tap("h5")
        awaitPly(code, 3)
        awaitBoardPly(3)
        val second = runBlocking { blackFlow.send(code, 4, "b8c6", "black") }
        assertTrue("black's reply was refused: $second", second is PvpPlyOutcome.Sent)
        awaitPly(code, 4)
        awaitBoardPly(4)

        tap("f1")
        tap("c4")
        awaitPly(code, 5)
        awaitBoardPly(5)
        val third = runBlocking { blackFlow.send(code, 6, "g8f6", "black") }
        assertTrue("black's reply was refused: $third", third is PvpPlyOutcome.Sent)
        awaitPly(code, 6)
        awaitBoardPly(6)

        tap("h5")
        tap("f7")
        awaitPly(code, 7)
        awaitBoardPly(7)
        val finished = transcript(code)
        assertEquals("white_wins", finished.outcome)
        assertTrue("the service does not report the game as finished", finished.finished)
        awaitScreen("the result") { textOf("pvp-board-state") == "You won" }

        // ---- reporting the finished game, which is what settles it ---------------------------
        awaitScreen("the report button") { tagged("pvp-report") }
        compose.onNodeWithTag("pvp-report").performClick()
        val until = System.currentTimeMillis() + 90_000
        var settled = ""
        while (System.currentTimeMillis() < until) {
            settled = ((runBlocking { api.registeredMatch(CHESS_REGISTRY_ID, code) }) as? GamesResult.Ok)
                ?.value?.state.orEmpty()
            if (settled == "settled") break
            // The screen's own answer lands through a coroutine: give it the clock and the real time it needs.
            compose.mainClock.advanceTimeBy(3_000)
            compose.waitForIdle()
            Thread.sleep(1_000)
        }
        assertEquals(
            "reporting the game did not settle the match (it is $settled); the screen says ${onScreen()}",
            "settled",
            settled,
        )
        Log.i(TAG, "SETTLED=$code")
        // The screen learns it settled through its own read, which lands a moment later: wait for the button to go.
        awaitScreen("the report button to disappear") { !tagged("pvp-report") }

        // The transcript is the game that was reported: seven plies, and the digest the service named.
        val settledTranscript = transcript(code)
        assertEquals(7, settledTranscript.plies)
        assertEquals("white_wins", settledTranscript.outcome)
        assertEquals(
            "the board and this phone played the same game",
            white,
            ((runBlocking { api.registeredMatch(CHESS_REGISTRY_ID, code) }) as GamesResult.Ok).value.white,
        )
        Log.i(TAG, "PLIES=${settledTranscript.plies}")
    }
}
