package cc.ultranet.ultraverse

import android.util.Base64
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.PvpBoardFlow
import cc.ultranet.ultraverse.ui.chess.PvpWallet
import cc.ultranet.ultraverse.ui.chess.PvpBoardOutcome
import cc.ultranet.ultraverse.ui.chess.PvpLobbyFlow
import cc.ultranet.ultraverse.ui.chess.PvpPlyOutcome
import cc.ultranet.ultraverse.ui.chess.ChessGameSnapshot
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessPayload
import cc.ultranet.ultraverse.ui.chess.ChessResignOutcome
import cc.ultranet.ultraverse.ui.chess.ChessUci
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.ui.games.reportChessResult
import cc.ultranet.ultraverse.ui.chess.PvpLobbyOutcome
import cc.ultranet.ultraverse.ui.chess.PvpStakeFlow
import cc.ultranet.ultraverse.ui.chess.PvpStakeOutcome
import cc.ultranet.ultraverse.wallet.EncryptedWalletStore
import cc.ultranet.ultraverse.wallet.PvpStakeTerms
import cc.ultranet.ultraverse.wallet.StoredWallet
import cc.ultranet.ultraverse.wallet.WALLET_VERSION
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.ui.chess.pvpWallet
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

    /** The two devices' wallets. Not secrets: a test AVD on a laptop, and the same phrases the runbook names. */
    private val PHRASE_A = "legal winner thank year wave sausage worth useful legal winner thank yellow"
    private val PHRASE_B = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
    private val store by lazy { EncryptedWalletStore(context) }
    private val api by lazy { UltraNetGamesApi(baseUrl = BASE_URL) }

    private fun argument(name: String): String? = arguments.getString(name)?.takeIf { it.isNotBlank() }

    private fun role(): String? = argument("pvpRole")

    /**
     * Each **device** is a different wallet, because a phrase is the identity — and the phrase is chosen by the
     * device, never by the role.
     *
     * This used to be chosen by role, which gave the declaring device one wallet and every other role another: the
     * declaration was signed by a key the same phone never used again, and a run that looked like a wrong wallet
     * was really a harness that swapped identities between processes. The marker is passed by the script, because a
     * twelve-word phrase would arrive as twelve arguments and `am` re-splits its command line on the device.
     */
    /**
     * The phrase this device's wallet is derived from.
     *
     * A run that funds its wallets must not use the two constants below: they are BIP39 test vectors, they sit in a
     * public repository, and anything paid into them is spendable by a stranger who reads it. The script can push
     * one file per device to [PHRASE_FILE]; when it is there it wins, and the phrase appears in this source neither
     * on disk here nor in any log.
     */
    private fun phrase(): String {
        val pushed = java.io.File(PHRASE_FILE)
        if (pushed.isFile) {
            val words = pushed.readText().trim()
            if (words.isNotEmpty()) return words
        }
        return if (argument("pvpWalletA") != null) PHRASE_A else PHRASE_B
    }

    /**
     * A fixed creation time for the seeded record.
     *
     * `deriveIdentity(seed)` stamps "now", and this harness deletes the record after every role, so each process
     * wrote a record whose `createdAtMillis` had moved while its address and public key had not. The run compares
     * the stored record across roles, and a field the harness itself regenerates cannot be evidence about the
     * wallet — it only looks like a replaced one. Pinned here, the record is the same record in every role, and a
     * difference in the comparison is then a real difference.
     */
    private val seededCreatedAtMillis = 1_798_000_000_000L

    @Before
    fun seedWallet() {
        assumeTrue("this device is not taking part", role() != null)
        val seed = WalletCrypto.deriveSeed(context, phrase())
        try {
            val identity = WalletCrypto.deriveIdentity(seed, seededCreatedAtMillis)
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

    /**
     * What wallet this device holds, and nothing else.
     *
     * A funded run cannot be prepared by guessing addresses: the phrase file decides the wallet, so the address has
     * to be read off the device before anybody is asked to pay into it.
     */
    @Test
    fun whoami() {
        assumeTrue(role() == "whoami")
        runBlocking {
            val controller = unlocked()
            Log.i(TAG, "ADDRESS=${controller.state.storedWallet?.address}")
        }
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
                // The gas limit is the one the chain will ask for, not a round number: it is part of the signed
                // envelope, and `calculate_gas()` for a Dilithium-5 transfer is 21 000 + 10 000 + the signature's
                // size — 81 475 at the time of writing. A limit below that is refused before the transfer is ever
                // mined, and no later party can repair it because the limit is inside the signature. The app's own
                // estimate returns `ULTRA_GAS_LIMIT` for exactly this reason.
                PvpStakeTerms(
                    accountNonce = 0,
                    // The node's answer for 100 base units, `max(1, amount / 100)`. The funded run that moved 110
                    // instead of 101 moved the difference here.
                    fee = 1,
                    gasLimit = cc.ultranet.ultraverse.wallet.ULTRA_GAS_LIMIT,
                    gasPrice = cc.ultranet.ultraverse.wallet.ULTRA_GAS_PRICE,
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

    /**
     * The device's wallet, opened for this role.
     *
     * Each role runs in its own process, so "the same wallet" can only mean the same stored record: the key this
     * logs is the one every proof of this device has to carry, and the run script compares it across roles before
     * it believes a refusal is about the move.
     */
    /** One line per process is enough: the first proof is the only one whose address has to agree with the record. */
    private val signedOnce = java.util.concurrent.atomic.AtomicBoolean(false)

    private suspend fun unlocked(): WalletController {
        val controller = WalletController(context, api = SilentNode, appChainApi = PvpUnusedGateway)
        controller.initialize()
        controller.unlock(password.toCharArray())
        check(controller.state.unlocked) { "the wallet did not unlock" }
        val stored = controller.state.storedWallet
        check(stored != null) { "this device prepared no wallet for role ${argument("pvpRole")}" }
        // The identity depends on the seed *and* on when the wallet was created, so both are logged: a changed
        // createdAtMillis re-derives a different address, and that looks like a foreign key. The phrase itself —
        // and anything derived from it — stays out of the logs.
        //
        // The key is Dilithium-5: 2 592 bytes, 5 184 hex characters. `logcat` cuts a line at 4 000, so a line
        // carrying the whole key loses whatever follows it — the address and createdAt of the first version of
        // this line never reached the buffer, and a comparison that found nothing compared nothing. What is
        // logged is a fingerprint, and the address and createdAt come first so no truncation can hide them.
        val fingerprint = stored.publicKeyHex.let {
            WalletCrypto.toHex(NativeDilithium.sha3_256(it.toByteArray())).take(32)
        }
        Log.i(
            TAG,
            "WALLET role=${argument("pvpRole")} address=${stored.address} createdAt=${stored.createdAtMillis} " +
                "keyHash=$fingerprint keyLength=${stored.publicKeyHex.length}",
        )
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

        /** Where a funded run leaves this device's phrase: pushed by the script, read here, never logged. */
        const val PHRASE_FILE = "/data/local/tmp/pvp-phrase"
    }
    // ---------------------------------------------------------------- korak 5: igra i settlement

    /** The board flow for this device's own wallet: sign with its key, read the service's transcript. */
    private fun boardFlow(controller: WalletController, chain: Int) = PvpBoardFlow(
        // The address inside the proof, once per process: this is the key that signs, not the record's claim.
        wallet = pvpWallet { preimage ->
            controller.signGameMessage(preimage)?.also { proof ->
                if (signedOnce.compareAndSet(false, true)) {
                    Log.i(TAG, "SIGNED role=${argument("pvpRole")} address=${proof.address}")
                }
            }
        },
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

    /** Scholar's mate, ply by ply: the same line on both devices, so the game ends where the script knows it will. */
    private val scripted: List<Pair<Int, String>> = listOf(
        1 to "e2e4",
        2 to "e7e5",
        3 to "d1h5",
        4 to "b8c6",
        5 to "f1c4",
        6 to "g8f6",
        7 to "h5f7",
    )

    /** How much of the transcript a deliberately short report carries: fewer plies than the game was played in. */
    private val SHORT_PLIES = 3

    @Test
    fun startGame() {
        assumeTrue(role() == "start")
        val code = MatchCode.normalize(argument("pvpCode") ?: error("pvpCode is required"))
            ?: error("pvpCode is not a match code")
        runBlocking {
            val controller = unlocked()
            val outcome = boardFlow(controller, chainId()).begin(code)
            assertTrue("the match did not begin: $outcome", outcome is PvpBoardOutcome.Playing)
            Log.i(TAG, "PLAYING=$code")
        }
    }

    /**
     * Play this side's plies, waiting for the opponent's between them.
     *
     * The device never counts plies for itself beyond the script: it waits until the service says it is on move at
     * the next ply in the line, and then sends that ply. A device that played on a stale transcript would be refused,
     * and that is the property this watches.
     */
    @Test
    fun playMyPlies() {
        assumeTrue(role() == "play")
        val code = MatchCode.normalize(argument("pvpCode") ?: error("pvpCode is required"))
            ?: error("pvpCode is not a match code")
        val side = argument("pvpSide") ?: error("pvpSide is required")
        runBlocking {
            val controller = unlocked()
            val flow = boardFlow(controller, chainId())
            val me = controller.state.storedWallet?.address
            val match = (api.registeredMatch(CHESS_REGISTRY_ID, code) as? GamesResult.Ok)?.value
            Log.i(TAG, "ME=$me WHITE=${match?.white} BLACK=${match?.black} STATE=${match?.state}")
            check(me == match?.white || me == match?.black) {
                "this device's wallet is neither player of $code: me=$me white=${match?.white} black=${match?.black}"
            }
            for ((ply, move) in scripted) {
                val mine = if (ply % 2 == 1) "white" else "black"
                if (mine != side) continue
                val ready = await("ply $ply") {
                    val report = when (val answer = api.matchMoves(CHESS_REGISTRY_ID, code)) {
                        is GamesResult.Ok -> answer.value
                        else -> null
                    }
                    report?.takeIf { it.verified && it.plies == ply - 1 && it.turn == side }?.let { "turn" }
                }
                requireNotNull(ready)
                val answer = flow.send(code, ply, move, side)
                assertTrue("ply $ply ($move) was refused: $answer", answer is PvpPlyOutcome.Sent)
                Log.i(TAG, "PLY=$ply")
            }
            Log.i(TAG, "PLAYED=$code")
        }
    }

    // ---------------------------------------------------------------- korak 6: tri negativne provere

    /**
     * A ply this wallet may not play, signed with its own key and posted anyway.
     *
     * [PvpBoardFlow.send] refuses a ply out of turn before it spends a signature, so asking the flow would prove the
     * client's arithmetic and not the service's rule. This posts the same message the flow would have posted, so the
     * answer has to come from the service — and it must be a refusal, never a stored ply.
     */
    @Test
    fun playOutOfTurn() {
        assumeTrue(role() == "outOfTurn")
        val code = MatchCode.normalize(argument("pvpCode") ?: error("pvpCode is required"))
            ?: error("pvpCode is not a match code")
        runBlocking {
            val controller = unlocked()
            val match = (api.registeredMatch(CHESS_REGISTRY_ID, code) as? GamesResult.Ok)?.value
                ?: error("the match $code cannot be read")
            val address = controller.state.storedWallet?.address
            val mine = when (address) {
                match.white -> "white"
                match.black -> "black"
                else -> error("this device's wallet is neither player of $code")
            }
            // The ply the transcript waits for, and the colour the service says plays it — never assumed.
            val next = (api.matchMoves(CHESS_REGISTRY_ID, code) as GamesResult.Ok).value.plies + 1
            val mover = if (next % 2 == 1) "white" else "black"
            check(mine != mover) {
                "this device is on move at ply $next, so it cannot play out of turn; the run picks the other side"
            }
            val move = if (mover == "white") "e2e4" else "e7e5"
            val nonce = java.util.UUID.randomUUID().toString().replace("-", "")
            val timestamp = System.currentTimeMillis() / 1_000L
            val preimage = GameEventSigner.movePreimage(
                CHESS_REGISTRY_ID, chainId(), code, next, move, nonce, timestamp,
            )
            val signed = controller.signGameMessage(preimage) ?: error("the wallet did not sign the ply")
            val answer = api.submitMove(
                CHESS_REGISTRY_ID, code, chainId(), next, move, nonce, timestamp,
                signed.publicKeyHex, signed.signatureHex,
            )
            when (answer) {
                is GamesResult.Refused -> Log.i(TAG, "OUT_OF_TURN=${answer.code}")
                is GamesResult.Ok -> throw AssertionError("the service stored a ply this wallet may not play")
                is GamesResult.Unavailable -> throw AssertionError("the service could not be asked: $answer")
            }
        }
    }

    /**
     * The same game reported with three plies instead of the seven the service holds.
     *
     * The payload is signed and posted exactly like a real result — nothing local decides this — and the service is
     * the one that has to notice it does not describe the transcript it settled. A three-ply prefix is a legal game,
     * so a refusal can only be about the transcript.
     */
    @Test
    fun reportShort() {
        assumeTrue(role() == "shortReport")
        val code = MatchCode.normalize(argument("pvpCode") ?: error("pvpCode is required"))
            ?: error("pvpCode is not a match code")
        val side = argument("pvpSide") ?: error("pvpSide is required")
        val opponent = argument("pvpOpponent") ?: error("pvpOpponent is required")
        runBlocking {
            val controller = unlocked()
            val transcript = (api.matchMoves(CHESS_REGISTRY_ID, code) as? GamesResult.Ok)?.value
                ?: error("the transcript of $code cannot be read")
            val moves = ChessUci.movesOf(transcript.moves) ?: error("the transcript is not a game this app can read")
            check(moves.size > SHORT_PLIES) { "the transcript is already shorter than $SHORT_PLIES plies" }
            val outcome = reportChessResult(
                controller = controller,
                gamesApi = api,
                snapshot = ChessGameSnapshot(
                    matchId = code,
                    startFen = null,
                    moves = moves.take(SHORT_PLIES),
                    side = if (side == "white") Side.White else Side.Black,
                    mode = ChessMode.Classic,
                    opponent = opponent,
                    declared = true,
                ),
                claim = ChessPayload.claimFor(transcript.outcome, side),
            )
            when (outcome) {
                is ChessResignOutcome.Refused -> Log.i(TAG, "SHORT_REPORT=${outcome.code}")
                is ChessResignOutcome.Recorded -> throw AssertionError("a ${SHORT_PLIES}-ply report settled the game")
                else -> throw AssertionError("the short report was neither recorded nor refused: $outcome")
            }
        }
    }

    /**
     * The match read back by a fresh process, at whatever length the run expects.
     *
     * Each role already runs in its own process, so there is no board in memory here: everything this reports came
     * from the service. Run twice by the script — at zero plies after the start, and at the finished length — because
     * an empty board and a played one are rebuilt from the same place and only the second proves the moves travel.
     */
    @Test
    fun reconnect() {
        assumeTrue(role() == "reconnect")
        val code = MatchCode.normalize(argument("pvpCode") ?: error("pvpCode is required"))
            ?: error("pvpCode is not a match code")
        val expected = argument("pvpExpectPlies")?.toIntOrNull()
            ?: error("pvpExpectPlies is required")
        runBlocking {
            val controller = unlocked()
            check(controller.state.unlocked) { "the wallet did not stay unlocked for the reconnect" }
            await("a transcript of $expected plies") {
                val report = (api.matchMoves(CHESS_REGISTRY_ID, code) as? GamesResult.Ok)?.value
                report?.takeIf { it.plies == expected }?.let { "read" }
            }
            val transcript = (api.matchMoves(CHESS_REGISTRY_ID, code) as GamesResult.Ok).value
            val moves = ChessUci.movesOf(transcript.moves) ?: error("the transcript is not a game this app can read")
            Log.i(
                TAG,
                "RECONNECTED=${transcript.plies} state=${transcript.matchState} turn=${transcript.turn} " +
                    "finished=${transcript.finished} moves=${moves.size}",
            )
        }
    }

    /**
     * Wait for the game to be over, then report it if this side is asked to.
     *
     * The loser is given the same order on purpose: the report is refused because the match is already settled, and
     * that refusal has to be an answer the app shows, not a crash.
     */
    @Test
    fun reportGame() {
        assumeTrue(role() == "report")
        val code = MatchCode.normalize(argument("pvpCode") ?: error("pvpCode is required"))
            ?: error("pvpCode is not a match code")
        val side = argument("pvpSide") ?: error("pvpSide is required")
        val opponent = argument("pvpOpponent") ?: error("pvpOpponent is required")
        runBlocking {
            val controller = unlocked()
            val finished = await("a finished game") {
                val report = when (val answer = api.matchMoves(CHESS_REGISTRY_ID, code)) {
                    is GamesResult.Ok -> answer.value
                    else -> null
                }
                report?.takeIf { it.verified && it.finished }?.outcome
            } ?: error("the transcript never finished")
            val plies = (api.matchMoves(CHESS_REGISTRY_ID, code) as GamesResult.Ok).value.moves
            val moves = ChessUci.movesOf(plies) ?: error("the transcript is not a game this app can read")
            val outcome = reportChessResult(
                controller = controller,
                gamesApi = api,
                snapshot = ChessGameSnapshot(
                    matchId = code,
                    startFen = null,
                    moves = moves,
                    side = if (side == "white") Side.White else Side.Black,
                    mode = ChessMode.Classic,
                    opponent = opponent,
                    declared = true,
                ),
                claim = ChessPayload.claimFor(finished, side),
            )
            Log.i(TAG, "REPORT=$outcome")
            when (outcome) {
                // The digest the receipt carries, so the run can hold it against the transcript's own: a report
                // that was recorded for a game the service then describes differently is a contradiction, and
                // the digest is the only thing both sides name.
                is ChessResignOutcome.Recorded -> {
                    Log.i(TAG, "DIGEST=${outcome.digest}")
                    Log.i(TAG, "TRANSCRIPT=${outcome.transcriptDigest ?: "none"}")
                    Log.i(TAG, "SETTLED=$code")
                }
                is ChessResignOutcome.Refused -> Log.i(TAG, "ALREADY_SETTLED=${outcome.code}")
                else -> throw AssertionError("the report was neither recorded nor refused: $outcome")
            }
            val state = await("the settled match") {
                (api.registeredMatch(CHESS_REGISTRY_ID, code) as? GamesResult.Ok)?.value?.state
                    ?.takeIf { it == "settled" }
            }
            assertEquals("settled", state)
        }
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
        // `max(1, amount / 100)`, the node's own answer, and the total it quotes beside it.
        feeBaseUnits = 1,
        // What the node answers for a transfer the wallet will sign: the same constant the app uses, so this fake
        // models the network instead of a number that happens to look like a transfer.
        gasLimit = cc.ultranet.ultraverse.wallet.ULTRA_GAS_LIMIT,
        gasPrice = cc.ultranet.ultraverse.wallet.ULTRA_GAS_PRICE,
        totalBaseUnits = amount + 1,
    )

    override fun submit(transfer: cc.ultranet.ultraverse.wallet.SignedTransfer) =
        throw AssertionError("a stake is not submitted to the node by a client")

    override fun transactionStatus(hash: String) =
        throw AssertionError("a stake is not polled at the node by a client")
}
