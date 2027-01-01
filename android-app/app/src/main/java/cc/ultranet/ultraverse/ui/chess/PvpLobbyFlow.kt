package cc.ultranet.ultraverse.ui.chess

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.SignedGameMessage
import java.security.SecureRandom

/**
 * The first half of a PvP match: two wallets agreeing on one declaration, before anybody plays or stakes.
 *
 * The protocol decides the shape, so it is worth stating. A declaration is **one signature over both wallets**
 * (`matches::MatchFields`), so whoever signs it must already know the opponent's address — a short code cannot carry
 * one, and no signature can cover a wallet that is not yet named. The lobby therefore runs address first:
 *
 * ```text
 *   host  ── shares its address ──────────────────────────────────────────►  guest
 *   guest ── declares the match, naming both wallets, and shows a code ──►  host
 *   host  ── enters the code, reads the terms, signs `join` ──────────────►  service
 * ```
 *
 * Two messages, no new routes, and the only thing either side has to read from the service is the declaration
 * itself: `nonce` and `timestamp` are the terms the creator signed, and a joiner cannot reproduce that digest
 * without them. That is why `registered_match` answers them.
 *
 * Everything here is a refusal or the service's own answer — never an assumption. A match is `active` because the
 * service said so; a wallet that cannot sign gets [PvpLobbyOutcome.WalletLocked] and nothing is sent.
 *
 * Injected dependencies, like `ChessEndingFlow`: the signing step needs the native library, so a JVM test
 * passes a stub and checks every byte this class would send.
 */
internal sealed interface PvpLobbyOutcome {
    /** The match exists and is waiting for the host: this is the code to read out. */
    data class Created(val code: String, val report: UltraNetGamesApi.MatchReport) : PvpLobbyOutcome

    /** The host signed the acceptance: the service says both participants are bound. */
    data class Joined(val report: UltraNetGamesApi.MatchReport) : PvpLobbyOutcome

    /** Both participants are bound and the match is `active`. Playing waits for both stakes, which is the next step. */
    data class Waiting(val report: UltraNetGamesApi.MatchReport) : PvpLobbyOutcome

    data class Refused(val code: String, val message: String) : PvpLobbyOutcome
    data object WalletLocked : PvpLobbyOutcome
    data class Unavailable(val message: String) : PvpLobbyOutcome
}

internal class PvpLobbyFlow(
    /** This wallet's address, or null while it is locked. */
    private val address: () -> String?,
    private val sign: suspend (preimage: ByteArray) -> SignedGameMessage?,
    private val declare: suspend (MatchDeclaration) -> GamesResult<UltraNetGamesApi.MatchReport>,
    private val read: suspend (gameId: String, matchId: String) -> GamesResult<UltraNetGamesApi.MatchReport>,
    private val newMatchId: () -> String = { MatchCode.fresh(ByteArray(8).also(SecureRandom()::nextBytes)) },
    private val newNonce: () -> String = { ByteArray(16).also(SecureRandom()::nextBytes).joinToString("") { byte -> "%02x".format(byte) } },
    private val nowMillis: () -> Long = { System.currentTimeMillis() },
    private val gameId: String = CHESS_REGISTRY_ID,
    private val chainId: Int = CHESS_CHAIN_ID,
) {

    /**
     * Declare a match against [hostAddress], who shared it, and answer the code to send back.
     *
     * This wallet is White and the host is Black — an arbitrary pair of colours, but a fixed one, so both sides
     * name the same participants without another message. The signature covers both, which is what makes the
     * opponent real: an address this wallet does not control cannot produce the `join`.
     */
    suspend fun create(hostAddress: String, mode: ChessMode = ChessMode.Classic): PvpLobbyOutcome {
        val me = address() ?: return PvpLobbyOutcome.WalletLocked
        val opponent = hostAddress.trim().lowercase()
        if (!ADDRESS.matches(opponent)) {
            return PvpLobbyOutcome.Refused("invalid_address", "That is not a wallet address.")
        }
        if (opponent == me) {
            return PvpLobbyOutcome.Refused("same_wallet", "A wallet cannot play itself.")
        }
        val code = newMatchId()
        val nonce = newNonce()
        val timestamp = nowMillis() / 1_000L
        val proof = signOver(code, me, opponent, nonce, timestamp, mode) ?: return PvpLobbyOutcome.WalletLocked
        if (proof.address != me) return SIGNER_CHANGED
        return when (
            val answer = declare(
                MatchDeclaration(
                    action = "create",
                    gameId = gameId,
                    chainId = chainId,
                    matchId = code,
                    white = me,
                    black = opponent,
                    nonce = nonce,
                    timestamp = timestamp,
                    publicKeyHex = proof.publicKeyHex,
                    signatureHex = proof.signatureHex,
                    mode = mode.declared,
                ),
            )
        ) {
            is GamesResult.Ok -> PvpLobbyOutcome.Created(code, answer.value)
            is GamesResult.Refused -> PvpLobbyOutcome.Refused(answer.code, answer.message)
            is GamesResult.Unavailable -> PvpLobbyOutcome.Unavailable(answer.message)
        }
    }

    /**
     * Accept the match a code names, signing the same declaration its creator did.
     *
     * The terms come from the service, not from this phone: `nonce` and `timestamp` are what the creator signed,
     * so a different pair would be a different match and its `join` would be refused. A match this wallet created
     * is answered as [PvpLobbyOutcome.Waiting] rather than accepted on its own behalf, and a second `join` on an
     * `active` match is answered the same way — a retry is not an error.
     */
    suspend fun join(code: String): PvpLobbyOutcome {
        val me = address() ?: return PvpLobbyOutcome.WalletLocked
        val matchId = MatchCode.normalize(code)
            ?: return PvpLobbyOutcome.Refused("invalid_code", "A code is 16 characters, in four groups of four.")
        val report = when (val answer = read(gameId, matchId)) {
            is GamesResult.Ok -> answer.value
            is GamesResult.Refused ->
                return PvpLobbyOutcome.Refused(answer.code, "That code does not name a match this service knows.")
            is GamesResult.Unavailable -> return PvpLobbyOutcome.Unavailable(answer.message)
        }
        val mySide = when (me) {
            report.black -> "black"
            report.white -> "white"
            else -> return PvpLobbyOutcome.Refused(
                "not_your_match",
                "That match is between two other wallets.",
            )
        }
        if (report.state == "active" || report.state == "settled") {
            // Already bound: a retry of the join, or a match that has moved on. Nothing to sign, nothing lost.
            return if (report.state == "active") {
                PvpLobbyOutcome.Waiting(report)
            } else {
                PvpLobbyOutcome.Refused("match_settled", "That match already has a result.")
            }
        }
        if (mySide == "white") {
            return PvpLobbyOutcome.Refused("you_declared_it", "You declared this match; your opponent accepts it.")
        }
        val nonce = report.nonce
            ?: return PvpLobbyOutcome.Refused("terms_missing", "That match predates the terms a joiner signs; start it again.")
        val timestamp = report.timestamp
            ?: return PvpLobbyOutcome.Refused("terms_missing", "That match predates the terms a joiner signs; start it again.")
        // The ruleset is the one the creator declared: a signature that named a different one would be a different
        // statement, so the row is read here rather than assumed.
        val mode = ChessMode.fromWire(report.mode)
        val proof = signOver(matchId, report.white, report.black, nonce, timestamp, mode)
            ?: return PvpLobbyOutcome.WalletLocked
        if (proof.address != me) return SIGNER_CHANGED
        return when (
            val answer = declare(
                MatchDeclaration(
                    action = "join",
                    gameId = gameId,
                    chainId = chainId,
                    matchId = matchId,
                    white = report.white,
                    black = report.black,
                    nonce = nonce,
                    timestamp = timestamp,
                    publicKeyHex = proof.publicKeyHex,
                    signatureHex = proof.signatureHex,
                    // The body has to name what the signature named. The service rebuilds the message from the row
                    // and this request, so an acceptance that signed `v2` and then sent no ruleset would be a
                    // signature over one statement attached to another — and it refuses that rather than guessing.
                    mode = mode.declared,
                ),
            )
        ) {
            is GamesResult.Ok -> PvpLobbyOutcome.Joined(answer.value)
            is GamesResult.Refused -> PvpLobbyOutcome.Refused(answer.code, answer.message)
            is GamesResult.Unavailable -> PvpLobbyOutcome.Unavailable(answer.message)
        }
    }

    /** One read, for the screen that is waiting on the other wallet. */
    suspend fun status(code: String): PvpLobbyOutcome {
        val matchId = MatchCode.normalize(code)
            ?: return PvpLobbyOutcome.Refused("invalid_code", "A code is 16 characters, in four groups of four.")
        return when (val answer = read(gameId, matchId)) {
            is GamesResult.Ok -> PvpLobbyOutcome.Waiting(answer.value)
            is GamesResult.Refused -> PvpLobbyOutcome.Refused(answer.code, answer.message)
            is GamesResult.Unavailable -> PvpLobbyOutcome.Unavailable(answer.message)
        }
    }

    private suspend fun signOver(
        matchId: String,
        white: String,
        black: String,
        nonce: String,
        timestamp: Long,
        mode: ChessMode,
    ): SignedGameMessage? = sign(
        GameEventSigner.matchPreimage(
            gameId = gameId,
            chainId = chainId,
            matchId = matchId,
            white = white,
            black = black,
            nonce = nonce,
            timestamp = timestamp,
            mode = mode.declared,
        ),
    )

    private companion object {
        val ADDRESS = Regex("^[0-9a-f]{64}$")
        val SIGNER_CHANGED = PvpLobbyOutcome.Refused(
            "signer_changed",
            "The wallet changed between signing steps; nothing was sent.",
        )
    }
}
