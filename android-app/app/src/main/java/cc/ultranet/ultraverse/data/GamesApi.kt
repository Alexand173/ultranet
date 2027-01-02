package cc.ultranet.ultraverse.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import cc.ultranet.ultraverse.wallet.GameIdentityProof
import cc.ultranet.ultraverse.wallet.PoolFundingProof
import java.net.HttpURLConnection
import java.net.URL
import java.nio.charset.StandardCharsets

/** The games service lives beside the node API: the reverse proxy sends every path under `/api/games` to it. */
internal const val GAMES_API_BASE_URL = "https://api.ultranetwork.cc/api/games"

/**
 * What a call to the games service came to. The split matters to the player: [Refused] is the server
 * applying a rule ("you have collected today's rewarded wins"), and [Unavailable] is an outage ("try
 * again"). Showing one as the other would either blame the player or hide a rule.
 */
internal sealed interface GamesResult<out T> {
    data class Ok<T>(val value: T) : GamesResult<T>

    data class Refused(
        val code: String,
        val message: String,
        /** Set for `date_mismatch`: the day the server thinks it is. */
        val serverDate: String? = null,
        val availableUnits: Long? = null,
        val minimumUnits: Long? = null,
    ) : GamesResult<Nothing>

    data class Unavailable(val message: String) : GamesResult<Nothing>
}

internal data class GridOutcome(val moves: Int, val connected: Boolean, val par: Int, val limit: Int)

/**
 * The Random start the service issued to this wallet for one UTC day.
 *
 * [reused] is the service saying this wallet already had today's start and this is the same position, not a new
 * deal. The app shows the position either way: what a game was played from cannot change.
 */
internal data class ChessStartReport(
    val day: String,
    val fen: String,
    val reused: Boolean,
    val issuedAt: Long,
)

/**
 * One level of a day the games service has a recorded win for, as the day route reports it.
 *
 * [moves] is what that win cost, or null when the service did not say — a level is still recorded then, but
 * a phone that shows "solved in N turns" must not invent the N.
 */
internal data class RecordedLevel(val level: Int, val moves: Int?)

/**
 * What a finished Grid day was worth, when the tenth answer carried it.
 *
 * A level is worth nothing on its own, so `WinReport.outcome` describes the level and this describes the day.
 * `units` is the reservation's amount on `rewarded`, and zero on `recorded` with `reason` saying why.
 */
internal data class DayCompletion(
    val units: Long,
    /** `rewarded` or `recorded`. */
    val outcome: String?,
    val reason: String?,
    val message: String?,
)

internal data class WinReport(
    val game: String,
    /** False when the answer did not solve the puzzle: nothing was recorded. */
    val win: Boolean,
    /** True when the server replayed and proved the win; chess results are reported by the phone. */
    val verified: Boolean,
    /** `rewarded` or `recorded`; null when it was not a win. */
    val outcome: String?,
    val rewardUnits: Long,
    val reason: String?,
    val message: String?,
    val duplicate: Boolean,
    val balanceUnits: Long,
    val grid: GridOutcome?,
    /** The day's reward, present only on the answer that finished the day. */
    val completion: DayCompletion? = null,
)

internal data class PayoutReport(
    val id: String,
    val amountUnits: Long,
    val amountUltra: String,
    /** `queued`, `signed`, `submitted`, `confirmed` or `failed`. */
    val state: String,
    val transactionHash: String?,
    val message: String,
) {
    val isOpen: Boolean get() = state == "queued" || state == "signed" || state == "submitted"
}

internal data class DayCount(val game: String, val rewarded: Long, val recorded: Long)

internal data class WalletReport(
    val address: String,
    val creditedUnits: Long,
    val paidUnits: Long,
    val reservedUnits: Long,
    val availableUnits: Long,
    val availableUltra: String,
    val minWithdrawUnits: Long,
    val canWithdraw: Boolean,
    val payoutsPaused: Boolean,
    val openPayout: PayoutReport?,
    val today: List<DayCount>,
)

/** One answer entry: turn tile [cell] clockwise [turns] times. */
internal data class AnswerTurn(val cell: Int, val turns: Int)

/**
 * The body of `POST /chess/start`, pure so a JVM test can read it without a server.
 *
 * The address is a body field because the service files the start against it; the session on the request is what
 * proves the address is the caller's.
 */
internal fun chessStartBody(address: String): JSONObject = JSONObject().put("address", address)

/**
 * The body of `POST /matches/{game}/{match}/stake`, built as a pure function so a JVM test can read it without a
 * server.
 *
 * Every field comes straight out of a `MatchStakePayload`, and the payload is not rebuilt here: a retry passes
 * the same values and therefore sends the same envelope and the same signature. `envelope` is the signed transfer
 * as hex — the service's `deny_unknown_fields` struct declares these eight keys and no others.
 */
internal fun matchStakeBody(
    payer: String,
    payee: String,
    amountUnits: Long,
    nonce: String,
    expiresAt: Long,
    envelopeHex: String,
    envelopeHashHex: String,
    publicKeyHex: String,
    signatureHex: String,
): JSONObject = JSONObject()
    .put("payer", payer)
    .put("payee", payee)
    .put("amount_units", amountUnits)
    .put("nonce", nonce)
    .put("expires_at", expiresAt)
    .put("envelope_hash", envelopeHashHex)
    .put("envelope", envelopeHex)
    .put("proof", JSONObject().put("public_key", publicKeyHex).put("signature", signatureHex))

/**
 * The body of `POST /chess/results`, built as a pure function so a JVM test can read it without a server.
 *
 * `payload` is the hex of the `result/v1` bytes, which is what the service's approved referee reads; absent means the
 * client could not describe the game, and the win is still reported and still recorded.
 */
internal fun chessResultBody(
    address: String,
    gameId: String,
    mode: String,
    plies: Int,
    payloadHex: String?,
): JSONObject = JSONObject()
    .put("address", address)
    .put("game_id", gameId)
    .put("mode", mode)
    .put("result", "player_win")
    .put("plies", plies)
    .put("app", "android")
    .apply {
        if (payloadHex != null) put("payload", payloadHex)
    }

/**
 * A game's reward pool, as `GET /api/games/pools/{game_id}` reports it.
 *
 * The service **flattens** the pool into the envelope — `{success, game_id, funded, reserved, …}` — so every column
 * is read from the top level. The website's `normalizePool` reads the same keys; a client that expected a nested
 * `{pool: …}` object would parse a perfectly good answer as unreadable, or worse, as zero.
 */
internal data class PoolSnapshot(
    val gameId: String,
    val funded: Long,
    val reserved: Long,
    val paid: Long,
    val withdrawn: Long,
    val feesReserved: Long,
    val feesPaid: Long,
    val available: Long,
)

/**
 * One game on a chain this wallet owns, from the owner view of the catalog.
 *
 * [createdBy] is the address that registered the listing, and `/catalog` is the only place the service publishes
 * it: the public `/explore` view omits it on purpose. It is null when a build predates the field, which the link
 * action treats as *unknown* and refuses — comparing against an empty string would let an unknown registrant pass.
 */
internal data class OwnedGame(
    val gameId: String,
    val chainId: Int?,
    val name: String,
    val createdBy: String?,
    val status: String,
)

/**
 * The four owner-side calls the administration layer depends on, as an interface so the decisions above it can be
 * tested without a server. [UltraNetGamesApi] is the only implementation in the app; the tests use fakes, which is
 * the only way to exercise "a timeout must not read as a refusal" without an outage.
 */
internal interface AdminGamesApi {
    suspend fun pool(gameId: String): GamesResult<PoolSnapshot>

    suspend fun ownedCatalog(): GamesResult<List<OwnedGame>>

    suspend fun claimPoolFunding(gameId: String, proof: PoolFundingProof): GamesResult<PoolSnapshot>

    suspend fun linkGameIdentity(proof: GameIdentityProof): GamesResult<Boolean>

    /**
     * Make sure the next request carries a session, signing in when there is none.
     *
     * The owner view of the catalog is behind a session and a session is a signature, so whatever reads the catalog
     * has to be able to make one — otherwise the read earns a `401` that reads like an empty catalog. The same rule
     * the reward paths apply: an existing session is used as it is, and a token that has expired is never sent.
     * `false` means no session could be made: a locked wallet, a refused challenge, a failed verify.
     */
    suspend fun ensureSession(
        address: String,
        publicKeyHex: String,
        signDigest: suspend (ByteArray) -> ByteArray?,
    ): Boolean
}

/**
 * The body of `POST /api/games/pools/{game_id}/funding`.
 *
 * The service's struct is `deny_unknown_fields`, so this key set is exact: one extra key is a 400 and one missing
 * key is a 400. Built from the proof's own fields rather than from screen state, so what is sent is what was signed.
 */
internal fun poolFundingBody(
    txHash: String,
    nonce: String,
    timestamp: Long,
    publicKeyHex: String,
    signatureHex: String,
): JSONObject = JSONObject()
    .put("tx_hash", txHash)
    .put("nonce", nonce)
    .put("timestamp", timestamp)
    .put("public_key", publicKeyHex)
    .put("signature", signatureHex)

/** The body of `POST /api/games/identities`, with the same exactness and the same reason. */
internal fun identityLinkBody(
    listingId: String,
    runtimeId: String,
    chainId: Int,
    nonce: String,
    timestamp: Long,
    publicKeyHex: String,
    signatureHex: String,
): JSONObject = JSONObject()
    .put("listing_id", listingId)
    .put("runtime_id", runtimeId)
    .put("chain_id", chainId)
    .put("nonce", nonce)
    .put("timestamp", timestamp)
    .put("public_key", publicKeyHex)
    .put("signature", signatureHex)

/**
 * Read a pool. Every column must be present: a missing `available` is not zero available, and a screen that showed
 * it as zero would tell the owner their game holds nothing.
 */
internal fun parsePool(json: JSONObject): PoolSnapshot = PoolSnapshot(
    gameId = json.getString("game_id"),
    funded = json.getLong("funded"),
    reserved = json.getLong("reserved"),
    paid = json.getLong("paid"),
    withdrawn = json.getLong("withdrawn"),
    feesReserved = json.getLong("fees_reserved"),
    feesPaid = json.getLong("fees_paid"),
    available = json.getLong("available"),
)

/** `POST /identities` answers `{success: true, created: bool}`; a repeat link is refused, not repeated. */
internal fun parseCreated(json: JSONObject): Boolean = json.optBoolean("created", false)

/**
 * A verifier the registry accepted: its id and the status it now holds.
 *
 * The register answers the row flat, with `verifier_id` at the top level — not nested under `verifier`, and with
 * `class` rather than `verifier_class`. Reading it wrong is silent: the submission lands and the app reports a
 * failure, which is exactly the state where someone files the same version a second time and gets a 409.
 */
internal data class SubmittedVerifier(val verifierId: String, val status: String)

/** Read an accepted submission. The id is required: without it there is nothing to approve. */
internal fun parseSubmittedVerifier(json: JSONObject): SubmittedVerifier = SubmittedVerifier(
    verifierId = json.getString("verifier_id"),
    status = json.optString("status", "submitted"),
)

/**
 * Read the owner view of the catalog. A row without an id is dropped rather than shown as a game with no name, and
 * `created_by` stays null when absent so the callers can tell "unknown" from "nobody".
 */
internal fun parseOwnedCatalog(json: JSONObject): List<OwnedGame> {
    val rows = json.optJSONArray("games") ?: return emptyList()
    return (0 until rows.length()).mapNotNull { index ->
        val row = rows.optJSONObject(index) ?: return@mapNotNull null
        val gameId = row.optString("game_id").takeIf { it.isNotEmpty() } ?: return@mapNotNull null
        OwnedGame(
            gameId = gameId,
            chainId = if (row.has("chain_id") && !row.isNull("chain_id")) row.optInt("chain_id") else null,
            name = row.optString("name"),
            createdBy = if (row.has("created_by") && !row.isNull("created_by")) {
                row.optString("created_by").takeIf { it.isNotEmpty() }
            } else {
                null
            },
            status = row.optString("status"),
        )
    }
}

internal class UltraNetGamesApi(
    private val baseUrl: String = GAMES_API_BASE_URL,
    private val connectTimeoutMillis: Int = 10_000,
    private val readTimeoutMillis: Int = 20_000,
    /** The wallet's session, if it has one; the token rides on every request. */
    val session: GamesSession = GamesSession(),
) : AdminGamesApi {
    suspend fun submitGridAnswer(
        address: String,
        date: String,
        level: Int,
        answer: List<AnswerTurn>,
    ): GamesResult<WinReport> {
        val body = JSONObject()
            .put("address", address)
            .put("date", date)
            .put("level", level)
            .put(
                "answer",
                JSONArray().also { array ->
                    answer.forEach { array.put(JSONObject().put("cell", it.cell).put("turns", it.turns)) }
                },
            )
        return call("POST", "/grid/answers", body, ::parseWin)
    }

    /**
     * Report a chess win, with the game itself when the app can describe it.
     *
     * [payloadHex] is the `result/v1` payload: the service replays it on its referee and refuses a win the
     * board does not support. It is optional — a game the format cannot describe is still reported — but a
     * receipt for a win that carried one says the board agreed.
     */
    suspend fun submitChessResult(
        address: String,
        gameId: String,
        mode: String,
        plies: Int,
        payloadHex: String? = null,
    ): GamesResult<WinReport> {
        val body = chessResultBody(address, gameId, mode, plies, payloadHex)
        return call("POST", "/chess/results", body, ::parseWin)
    }

    /**
     * This wallet's Random start for today.
     *
     * The service issues one position per wallet per UTC day, so asking again is not an error and does not deal
     * again: the second answer is the same FEN with `reused` set. The app has to play from this position and report
     * it back — a Random result whose FEN is not this one is refused, because a position the client chose is not a
     * position the referee can bind the game to.
     */
    suspend fun requestChessStart(address: String): GamesResult<ChessStartReport> =
        call("POST", "/chess/start", chessStartBody(address), ::parseChessStart)

    /**
     * The one-time challenge for this wallet and the 32 bytes it must sign. `purpose` is the service's own word for
     * playing; any other is refused.
     */
    suspend fun authChallenge(address: String): GamesResult<ChallengeReport> =
        call("POST", "/auth/challenge", JSONObject().put("address", address).put("purpose", "play"), ::parseChallenge)

    /** Verifies the wallet's signature and, when it holds, keeps the session every later request carries. */
    suspend fun authVerify(
        challengeId: String,
        publicKeyHex: String,
        signatureHex: String,
    ): GamesResult<SessionReport> {
        val result = call(
            "POST",
            "/auth/verify",
            JSONObject()
                .put("challenge_id", challengeId)
                .put("public_key", publicKeyHex)
                .put("signature", signatureHex),
            ::parseSession,
        )
        if (result is GamesResult.Ok) session.adopt(result.value.token, result.value.expiresAt)
        return result
    }

    /** Ends the session on the service, and keeps nothing afterwards whatever the answer. */
    suspend fun authLogout(): GamesResult<Boolean> {
        val result = call("POST", "/auth/logout", JSONObject(), { json -> json.optBoolean("signed_out", false) })
        session.clear()
        return result
    }

    /**
     * The wallet was locked, so the session it authorised must stop being used.
     *
     * The token is dropped in every branch, including a failure: a bearer credential that outlives the key it
     * was issued for is the one thing a lock exists to prevent. Telling the service is best-effort, because
     * the token is never used again either way and expires on its own an hour after it was issued.
     */
    suspend fun endSessionOnLock() {
        if (session.current() == null) {
            session.clear()
            return
        }
        authLogout()
    }

    /**
     * The public catalog: `GET /api/games/explore`, the same read the website makes.
     *
     * Returned as [GamesResult] rather than thrown, because the three outcomes mean different things to a
     * player: `Refused` is the service applying a rule, `Unavailable` is an outage or an answer this app
     * cannot read, and only `Ok` with an empty list is an empty marketplace.
     */
    suspend fun explore(): GamesResult<CatalogSnapshot> =
        when (val answer = call("GET", "/explore", null, ::parseCatalogEnvelope)) {
            is GamesResult.Ok -> when (val read = answer.value) {
                is CatalogRead.Readable -> GamesResult.Ok(read.snapshot)
                is CatalogRead.Unreadable -> GamesResult.Unavailable(read.reason)
            }
            is GamesResult.Refused -> answer
            is GamesResult.Unavailable -> answer
        }

    /**
     * Declare a match, or accept one that is waiting for this player.
     *
     * A match is a signed statement by its players, not a session: the service derives the signer from the
     * key, checks that the signer is one of the two players, and refuses a declaration naming two other
     * wallets. Against the computer, `black` is the zero address and one signature is enough — there is no
     * second party whose consent could be forged.
     */
    suspend fun registerMatch(
        action: String,
        gameId: String,
        chainId: Int,
        matchId: String,
        white: String,
        black: String,
        nonce: String,
        timestamp: Long,
        publicKeyHex: String,
        signatureHex: String,
        mode: String? = null,
    ): GamesResult<MatchReport> {
        val body = JSONObject()
            .put("action", action)
            .put("game_id", gameId)
            .put("chain_id", chainId)
            .put("match_id", matchId)
            .put("white", white)
            .put("black", black)
            // Absent for a Classic match, which is what the `v1` declaration already says: the service refuses an
            // unknown field, so the ruleset is written only when the signature named one.
            .apply { if (mode != null) put("mode", mode) }
            .put("nonce", nonce)
            .put("timestamp", timestamp)
            .put("proof", JSONObject().put("public_key", publicKeyHex).put("signature", signatureHex))
        return call("POST", "/matches", body, ::parseMatch)
    }

    /**
     * One authenticated game event: a resignation by one player, or a draw both of them signed.
     *
     * The proofs travel as hex, which is what the service verifies — the public key is the identity, so
     * there is no address field to trust. The answer says what the service decided, and nothing is shown
     * to the player as authenticated until this returns an outcome.
     */
    suspend fun submitSignedEvent(
        gameId: String,
        chainId: Int,
        matchId: String,
        kind: String,
        side: Int,
        payloadHex: String,
        stateCommitmentHex: String,
        white: String,
        black: String,
        nonce: String,
        timestamp: Long,
        proofs: List<Pair<String, String>>,
    ): GamesResult<EventReport> {
        val body = JSONObject()
            .put("game_id", gameId)
            .put("chain_id", chainId)
            .put("match_id", matchId)
            .put("kind", kind)
            .put("side", side)
            .put("payload", payloadHex)
            .put("state_commitment", stateCommitmentHex)
            .put("white", white)
            .put("black", black)
            .put("nonce", nonce)
            .put("timestamp", timestamp)
            .put(
                "proofs",
                JSONArray().also { array ->
                    proofs.forEach { (publicKey, signature) ->
                        array.put(JSONObject().put("public_key", publicKey).put("signature", signature))
                    }
                },
            )
        return call("POST", "/events", body, ::parseEvent)
    }

    /**
     * Hold this side's pre-signed transfer against one active match.
     *
     * A stake is a signed statement, not a session: the payer's key and the hash over the transfer are the whole
     * authentication, exactly like a match declaration. The body carries the envelope verbatim — the same bytes
     * that were signed — because the service stores them and submits them unchanged if this side loses. Nothing
     * is sent to the node here and no money moves: the route returns `held` and a transaction hash never exists
     * until the match is decided.
     */
    suspend fun declareStake(
        gameId: String,
        matchId: String,
        body: JSONObject,
    ): GamesResult<StakeReport> = call("POST", "/matches/$gameId/$matchId/stake", body, ::parseStake)

    /**
     * Begin a staked match: `POST /matches/{game}/{match}/start`.
     *
     * Signed over `UltraNet/game-start/v1`, which names no players — the service knows who they are, and a message
     * that claimed a colour could be signed by the wrong side of the board. The request is only meaningful once both
     * stakes are held; the service refuses it otherwise and the answer says so with `stakes_not_held`. A match that is
     * already `playing` is answered with itself, so pressing the button twice is not an error.
     */
    suspend fun startMatch(
        gameId: String,
        matchId: String,
        chainId: Int,
        nonce: String,
        timestamp: Long,
        publicKeyHex: String,
        signatureHex: String,
    ): GamesResult<MatchReport> {
        val body = JSONObject()
            .put("chain_id", chainId)
            .put("nonce", nonce)
            .put("timestamp", timestamp)
            .put(
                "proof",
                JSONObject().put("public_key", publicKeyHex).put("signature", signatureHex),
            )
        return call("POST", "/matches/$gameId/$matchId/start", body, ::parseMatch)
    }

    /**
     * One signed ply: `POST /matches/{game}/{match}/move`.
     *
     * The answer is a receipt for a stored claim, not a board: the service decides whether the game is legal when the
     * transcript is read. A resend of the same ply is accepted and changes nothing, so a lost answer can be retried
     * with the same bytes.
     */
    suspend fun submitMove(
        gameId: String,
        matchId: String,
        chainId: Int,
        ply: Int,
        move: String,
        nonce: String,
        timestamp: Long,
        publicKeyHex: String,
        signatureHex: String,
    ): GamesResult<MoveReport> {
        val body = JSONObject()
            .put("chain_id", chainId)
            .put("ply", ply)
            .put("move", move)
            .put("nonce", nonce)
            .put("timestamp", timestamp)
            .put(
                "proof",
                JSONObject().put("public_key", publicKeyHex).put("signature", signatureHex),
            )
        return call("POST", "/matches/$gameId/$matchId/move", body, ::parseMove)
    }

    /**
     * A match's transcript: `GET /matches/{game}/{match}/moves`.
     *
     * [MovesReport.verified] is the whole point of this answer. When it is false the service has **not** confirmed the
     * game — an illegal ply, a ply signed by the wrong side, or a transcript it could not name — and none of `turn`,
     * `outcome` or `transcriptDigest` are present. A board must treat that as no state at all, never as a board it
     * happens to disagree with.
     */
    suspend fun matchMoves(gameId: String, matchId: String): GamesResult<MovesReport> =
        call("GET", "/matches/$gameId/$matchId/moves", null, ::parseMoves)

    suspend fun wallet(address: String): GamesResult<WalletReport> =
        call("GET", "/wallet/$address", null, ::parseWallet)

    suspend fun withdraw(address: String): GamesResult<PayoutReport> =
        call("POST", "/withdraw", JSONObject().put("address", address), ::parsePayout)

    suspend fun payout(id: String): GamesResult<PayoutReport> = call("GET", "/payouts/$id", null, ::parsePayout)

    // --- the owner's side of a game ---------------------------------------------------------------
    //
    // Two reads the administration screen needs and the two owner-signed writes. The writes take the proof the
    // wallet produced and build the body from its fields alone. `data` importing `wallet`'s proof types is
    // deliberate: the proof is the wire contract of these endpoints, and passing its fields separately is how a
    // caller ends up signing one thing and sending another.

    /** A game's pool. Public — no session, and nothing here moves money. */
    override suspend fun pool(gameId: String): GamesResult<PoolSnapshot> =
        call("GET", "/pools/$gameId", null, ::parsePool)

    /**
     * Claim one confirmed transfer for one game's pool, signed by the chain's current owner.
     *
     * The service resolves the id through the identity link before it judges the claim, so a listing's pool is read
     * under its runtime. A listing with no link is funded under itself, which is why the admin screen makes the link
     * come first.
     */
    override suspend fun claimPoolFunding(gameId: String, proof: PoolFundingProof): GamesResult<PoolSnapshot> = call(
        "POST",
        "/pools/$gameId/funding",
        poolFundingBody(proof.txHash, proof.nonce, proof.timestamp, proof.publicKeyHex, proof.signatureHex),
        ::parsePool,
    )

    /** Link the chess listing to its built-in runtime. One pair, chain 3, once — the service accepts no other. */
    override suspend fun linkGameIdentity(proof: GameIdentityProof): GamesResult<Boolean> = call(
        "POST",
        "/identities",
        identityLinkBody(
            proof.listingId,
            proof.runtimeId,
            proof.chainId,
            proof.nonce,
            proof.timestamp,
            proof.publicKeyHex,
            proof.signatureHex,
        ),
        ::parseCreated,
    )

    /**
     * The owner view of the catalog: every game on a chain this wallet owns, unpublished included.
     *
     * The session's own address is the authority here — a `chain_id` argument filters rows and proves nothing — so
     * none is sent, and the answer is the only place a listing's registrant is published.
     */
    override suspend fun ownedCatalog(): GamesResult<List<OwnedGame>> =
        call("GET", "/catalog", null, ::parseOwnedCatalog)

    /**
     * Make sure the next request carries a session, signing in when there is none.
     *
     * `signIn` adopts the token it earns, so the call this exists for — the catalog read — goes out with it. An
     * existing session short-circuits: a fresh challenge on every visit would ask the wallet for a signature that
     * proves nothing new.
     */
    override suspend fun ensureSession(
        address: String,
        publicKeyHex: String,
        signDigest: suspend (ByteArray) -> ByteArray?,
    ): Boolean {
        if (session.current() != null) return true
        return signIn(this, address, publicKeyHex, signDigest) is GamesResult.Ok
    }

    /**
     * Submit a referee for the registry, signed by the chain's owner.
     *
     * The body is built by `verifierSubmitBody` from the package and the signature alone, and the service refuses
     * both an unknown field and a missing one. No session is required: the proof is the authority, and the service
     * derives the submitting address from the public key rather than believing anything this app says about itself.
     */
    suspend fun submitVerifier(body: JSONObject): GamesResult<SubmittedVerifier> =
        call("POST", "/verifiers", body, ::parseSubmittedVerifier)

    /**
     * The levels of [date] this wallet's board already has a recorded win for.
     *
     * `GET /grid/day` belongs to a player: the service reads the wins it stored for `(date, address)` and
     * answers them beside the boards. A service that predates that field answers without `solved`, which is
     * not a failure — it means nothing is known, and what this phone holds stands.
     */
    suspend fun recordedLevels(address: String, date: String): GamesResult<List<RecordedLevel>> =
        call("GET", "/grid/day?address=$address&date=$date", null, ::parseRecordedLevels)

    private suspend fun <T> call(
        method: String,
        path: String,
        body: JSONObject?,
        parse: (JSONObject) -> T,
    ): GamesResult<T> = withContext(Dispatchers.IO) {
        val connection = try {
            (URL(baseUrl + path).openConnection() as HttpURLConnection).apply {
                requestMethod = method
                connectTimeout = connectTimeoutMillis
                readTimeout = readTimeoutMillis
                setRequestProperty("Accept", "application/json")
                // The session, when there is one. Without it the request is the anonymous one the service accepts
                // only where it does not demand a sign-in.
                session.current()?.let { setRequestProperty("X-Wallet-Session", it) }
                instanceFollowRedirects = false
                if (body != null) {
                    doOutput = true
                    setRequestProperty("Content-Type", "application/json")
                    outputStream.use { it.write(body.toString().toByteArray(StandardCharsets.UTF_8)) }
                }
            }
        } catch (error: Exception) {
            return@withContext GamesResult.Unavailable("Could not reach the games service (${error.message ?: error.javaClass.simpleName}).")
        }
        try {
            val status = connection.responseCode
            val stream = if (status in 200..299) connection.inputStream else connection.errorStream
            val text = stream?.bufferedReader(StandardCharsets.UTF_8)?.use { it.readText() }.orEmpty()
            val json = runCatching { JSONObject(text) }.getOrNull()
                ?: return@withContext GamesResult.Unavailable("The games service answered with something unexpected (HTTP $status).")
            if (json.optBoolean("success", false)) {
                runCatching { GamesResult.Ok(parse(json)) }
                    .getOrElse { GamesResult.Unavailable("The games service sent an answer this app does not understand.") }
            } else {
                val code = json.optString("code", "refused")
                // A token the service does not accept is a token to stop sending: left in place, every later write
                // retries a dead credential. Only the credential is dropped here — `auth_failed` is a refused proof,
                // not a refused session, and must not sign a player out.
                if (status == HttpURLConnection.HTTP_UNAUTHORIZED && code == "auth_required") {
                    session.clear()
                }
                GamesResult.Refused(
                    code = code,
                    message = json.optString("message", "The games service refused the request."),
                    serverDate = json.optString("server_date").takeIf { it.isNotEmpty() },
                    availableUnits = json.optLongOrNull("available_units"),
                    minimumUnits = json.optLongOrNull("min_withdraw_units"),
                )
            }
        } catch (error: Exception) {
            GamesResult.Unavailable("The games service did not answer (${error.message ?: error.javaClass.simpleName}).")
        } finally {
            connection.disconnect()
        }
    }

    /**
     * A registered match, as the service answers for it.
     *
     * [nonce] and [timestamp] are the declaration's own terms — what the second player must reproduce to sign the
     * same match — and are null for a match registered before the service recorded them. [whiteStake] and
     * [blackStake] are the service's own words for each side's stake: `held`, `charged`, `released`, or null for a
     * wallet that has not staked. Nothing here is inferred from what this phone did.
     */
    data class MatchReport(
        val matchId: String,
        val state: String,
        val digest: String,
        val signer: String,
        // Absent in an answer from a service that does not record them yet, so they default to "not recorded".
        val nonce: String? = null,
        val timestamp: Long? = null,
        val whiteStake: String? = null,
        val blackStake: String? = null,
        // Who plays which colour, from the declaration. Empty only for an answer this app cannot read.
        val white: String = "",
        val black: String = "",
        /**
         * The ruleset the match is played under: `classic` or `anti`.
         *
         * From the service, never chosen here — the board, the payload the referee is given and the receipt all have
         * to be about the same game. A service that predates the field answers without it, and such a match could
         * only have been Classic, which is what the default says.
         */
        val mode: String = "classic",
    ) {
        /** The ruleset as this app's own enum. */
        val ruleset: cc.ultranet.ultraverse.ui.chess.ChessMode
            get() = cc.ultranet.ultraverse.ui.chess.ChessMode.fromWire(mode)

        /** Both players have staked and neither stake has been used: the only state a PvP game may start in. */
        val bothStakesHeld: Boolean get() = whiteStake == "held" && blackStake == "held"
    }

    /** A ply the service accepted, and how long the transcript is now. */
    data class MoveReport(
        val matchId: String,
        val ply: Int,
        val by: String,
        val plies: Int,
    )

    /**
     * A transcript as the service answers it.
     *
     * The board fields are optional because "unverified" is not a state with empty values: it is the absence of a
     * state, and the service omits them rather than sending something a client could read as a position.
     */
    data class MovesReport(
        val matchId: String,
        val plies: Int,
        val matchState: String,
        val moves: List<String>,
        val verified: Boolean,
        val reason: String? = null,
        val turn: String? = null,
        val outcome: String? = null,
        val transcriptDigest: String? = null,
    ) {
        /** The game is over, and the service's referee said so. */
        val finished: Boolean get() = verified && outcome != null && outcome != "ongoing"

        /** Somebody won, or it was a draw. `null` while the game runs, or when it is not verified. */
        val winner: String?
            get() = when (outcome) {
                "white_wins" -> "white"
                "black_wins" -> "black"
                "draw" -> "draw"
                else -> null
            }
    }

    internal fun parseMove(json: JSONObject): MoveReport = MoveReport(
        matchId = json.getString("match_id"),
        ply = json.getInt("ply"),
        by = json.optString("by"),
        plies = json.optInt("plies"),
    )

    internal fun parseMoves(json: JSONObject): MovesReport {
        val moves = json.optJSONArray("moves")
        return MovesReport(
            matchId = json.getString("match_id"),
            plies = json.optInt("plies"),
            matchState = json.optString("match_state"),
            moves = buildList {
                if (moves != null) for (index in 0 until moves.length()) add(moves.getString(index))
            },
            verified = json.optBoolean("verified"),
            reason = json.optString("reason").takeIf { it.isNotEmpty() },
            turn = json.optString("turn").takeIf { it.isNotEmpty() },
            outcome = json.optString("outcome").takeIf { it.isNotEmpty() },
            transcriptDigest = json.optString("transcript_digest").takeIf { it.isNotEmpty() },
        )
    }

    internal fun parseChallenge(json: JSONObject): ChallengeReport = ChallengeReport(
        challengeId = json.getString("challenge_id"),
        address = json.getString("address"),
        purpose = json.getString("purpose"),
        issuedAt = json.getLong("issued_at"),
        expiresAt = json.getLong("expires_at"),
        digestHex = json.getString("digest"),
    )

    internal fun parseSession(json: JSONObject): SessionReport = SessionReport(
        token = json.getString("token"),
        address = json.getString("address"),
        expiresAt = json.getLong("expires_at"),
    )

    internal fun parseMatch(json: JSONObject): MatchReport {
        // A service that predates the terms answers without them; null says "not recorded", not zero.
        val stakes = json.optJSONObject("stakes")
        return MatchReport(
            matchId = json.getString("match_id"),
            state = json.getString("state"),
            digest = json.optString("digest"),
            signer = json.optString("signer"),
            nonce = json.optString("nonce").takeIf { it.isNotEmpty() },
            timestamp = if (json.has("timestamp") && !json.isNull("timestamp")) json.getLong("timestamp") else null,
            whiteStake = stakes?.optString("white")?.takeIf { it.isNotEmpty() },
            blackStake = stakes?.optString("black")?.takeIf { it.isNotEmpty() },
            white = json.optString("white"),
            black = json.optString("black"),
            mode = json.optString("mode").takeIf { it.isNotEmpty() } ?: "classic",
        )
    }

    /**
     * One registered match, read back: `GET /matches/{game}/{match}`.
     *
     * This is what a lobby polls. It is a declaration, not a secret — the players, the state, the terms a joiner
     * has to sign over, and each side's stake.
     */
    suspend fun registeredMatch(gameId: String, matchId: String): GamesResult<MatchReport> =
        call("GET", "/matches/$gameId/$matchId", null, ::parseMatch)

    /**
     * A held stake, as the service answers for it.
     *
     * There is no transaction hash: a stake is the payment that would be made if this side loses, not a payment.
     * `state` is `held` for a stake this route accepted; a charged or released one is not answered for here.
     */
    data class StakeReport(
        val matchId: String,
        val payer: String,
        val payee: String,
        val amountUnits: Long,
        val envelopeHash: String,
        val state: String,
        val expiresAt: Long,
        val heldAt: Long,
    )

    internal fun parseStake(json: JSONObject): StakeReport = StakeReport(
        matchId = json.getString("match_id"),
        payer = json.getString("payer"),
        payee = json.getString("payee"),
        amountUnits = json.getLong("amount_units"),
        envelopeHash = json.optString("envelope_hash"),
        state = json.optString("state"),
        expiresAt = json.optLong("expires_at"),
        heldAt = json.optLong("held_at"),
    )

    /** What the service decided about a signed event. */
    data class EventReport(
        val kind: String,
        val outcome: String,
        val digest: String,
        val signers: List<String>,
        /** The signatures verified and the position was checked — the result may be shown. */
        val authenticated: Boolean,
        /** The referee's reading of the position: `undecided`. */
        val board: String,
        /** No approved verifier judges chess, so nothing about this is payable. False, and it stays false. */
        val verified: Boolean,
        /**
         * The digest of the transcript this event was recorded for, when the service bound one.
         *
         * Not [digest]: that one covers the event's own bytes. Holding these two against each other compares a
         * receipt to a game, which is why the app names both rather than one "digest".
         */
        val transcriptDigest: String? = null,
    )

    private fun parseEvent(json: JSONObject): EventReport = EventReport(
        kind = json.optString("kind"),
        outcome = json.optString("outcome"),
        digest = json.optString("digest"),
        signers = json.optJSONArray("signers")?.let { array ->
            (0 until array.length()).map { index -> array.optString(index) }
        }.orEmpty(),
        // What the service established: the signatures verified, the match was the registered one and the
        // referee read the position as undecided. The app shows a result only when this is true.
        authenticated = json.optBoolean("authenticated", false),
        board = json.optString("board"),
        verified = json.optBoolean("verified", false),
        transcriptDigest = json.optStringOrNull("transcript_digest"),
    )

    private fun JSONObject.optLongOrNull(name: String): Long? = if (has(name) && !isNull(name)) optLong(name) else null

    private fun JSONObject.optStringOrNull(name: String): String? =
        if (has(name) && !isNull(name)) optString(name).takeIf { it.isNotEmpty() } else null

    /**
     * A start, read strictly: `fen`, `day` and `reused` are all required, because a board cannot be placed without a
     * position, cannot be said to belong to today without a day, and must not claim a fresh deal it did not get.
     */
    internal fun parseChessStart(json: JSONObject): ChessStartReport = ChessStartReport(
        day = json.getString("day"),
        fen = json.getString("fen"),
        reused = json.getBoolean("reused"),
        issuedAt = json.optLong("issued_at", 0L),
    )

    internal fun parseWin(json: JSONObject): WinReport = WinReport(
        game = json.getString("game"),
        win = json.getBoolean("win"),
        verified = json.getBoolean("verified"),
        outcome = json.optStringOrNull("outcome"),
        rewardUnits = json.getLong("reward_units"),
        reason = json.optStringOrNull("reason"),
        message = json.optStringOrNull("message"),
        duplicate = json.getBoolean("duplicate"),
        balanceUnits = json.getLong("balance_units"),
        grid = json.optJSONObject("grid")?.let {
            GridOutcome(it.getInt("moves"), it.getBoolean("connected"), it.getInt("par"), it.getInt("limit"))
        },
        // Read leniently: a build that predates this key simply has no completion to report.
        completion = json.optJSONObject("completion")?.let {
            DayCompletion(
                units = it.optLong("units", 0),
                outcome = it.optStringOrNull("outcome"),
                reason = it.optStringOrNull("reason"),
                message = it.optStringOrNull("message"),
            )
        },
    )

    /**
     * What the day says is already won, read leniently.
     *
     * An entry this build cannot read is dropped rather than failing the read: these are merged into progress
     * the player already has, and refusing everything because one row is odd would hide wins the service did
     * record. A level named twice is one level, and a level below zero is not a level.
     */
    internal fun parseRecordedLevels(json: JSONObject): List<RecordedLevel> {
        val rows = json.optJSONArray("solved") ?: return emptyList()
        val seen = mutableSetOf<Int>()
        val levels = mutableListOf<RecordedLevel>()
        for (index in 0 until rows.length()) {
            val row = rows.optJSONObject(index) ?: continue
            val level = row.optInt("level", -1)
            if (level < 0 || !seen.add(level)) continue
            levels += RecordedLevel(
                level = level,
                moves = if (row.has("moves") && !row.isNull("moves")) row.optInt("moves") else null,
            )
        }
        return levels.sortedBy { it.level }
    }

    internal fun parsePayout(json: JSONObject): PayoutReport = PayoutReport(
        id = json.getString("id"),
        amountUnits = json.getLong("amount_units"),
        amountUltra = json.getString("amount_ultra"),
        state = json.getString("state"),
        transactionHash = json.optStringOrNull("transaction_hash"),
        message = json.optString("message"),
    )

    internal fun parseWallet(json: JSONObject): WalletReport = WalletReport(
        address = json.getString("address"),
        creditedUnits = json.getLong("credited_units"),
        paidUnits = json.getLong("paid_units"),
        reservedUnits = json.getLong("reserved_units"),
        availableUnits = json.getLong("available_units"),
        availableUltra = json.getString("available_ultra"),
        minWithdrawUnits = json.getLong("min_withdraw_units"),
        canWithdraw = json.getBoolean("can_withdraw"),
        payoutsPaused = json.getBoolean("payouts_paused"),
        openPayout = json.optJSONObject("open_payout")?.let(::parsePayout),
        today = json.optJSONArray("today").let { array ->
            if (array == null) {
                emptyList()
            } else {
                (0 until array.length()).map {
                    val row = array.getJSONObject(it)
                    DayCount(row.getString("game"), row.getLong("rewarded"), row.getLong("recorded"))
                }
            }
        },
    )
}
