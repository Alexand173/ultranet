package cc.ultranet.ultraverse.ui.chess

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.SignedGameMessage
import java.security.SecureRandom

/**
 * The board's half of a PvP match: begin it, read it, and send one ply at a time.
 *
 * # What this class decides, and what it refuses to decide
 *
 * The service is the state. This flow never decides whose turn it is from a local count, never decides that a move
 * was legal, and never decides that the game is over — it asks, and it refuses to act on an answer that is not
 * `verified`. A transcript the service has not confirmed has no turn and no outcome, so the board is frozen and says
 * why, instead of letting a player move inside a game the referee does not agree exists.
 *
 * # Why a ply is signed with its own number
 *
 * The message covers the ply (`GameEventSigner.movePreimage`), so a signature cannot be re-pointed at another moment
 * of the same game: ply 7 is a different message from ply 8 even when the move is the same. That is what lets the
 * service refuse a ply out of order without having to trust a client's arithmetic.
 *
 * # What is not rebuilt
 *
 * A ply that was sent and whose answer was lost is resent with the same bytes, the same ply and the same signature:
 * the service treats the second copy as the same move, and a player must not lose a turn to a dropped answer triband.
 * Only a refusal — which is about the move itself — is signed again.
 *
 * Every dependency is injected, so a JVM test can check every byte this class would send and every refusal it makes
 * before touching a key.
 */
internal sealed interface PvpBoardOutcome {
    /**
     * The service reports the match as `playing`.
     *
     * There is no "already playing" answer beside this one on purpose: the service returns the match as it stands,
     * and a match that was already begun answers `playing` exactly as a match this signature just began does. Two
     * outcomes for one answer would be the client pretending to know which of the two happened.
     */
    data class Playing(val match: UltraNetGamesApi.MatchReport) : PvpBoardOutcome

    data class Refused(val code: String, val message: String) : PvpBoardOutcome
    data object WalletLocked : PvpBoardOutcome
    data class Unavailable(val message: String) : PvpBoardOutcome
}

internal sealed interface PvpTranscriptOutcome {
    /** A transcript the service stands behind: [report] carries the turn, the outcome and the digest. */
    data class Verified(val report: UltraNetGamesApi.MovesReport) : PvpTranscriptOutcome

    /**
     * A transcript the service does **not** stand behind. `report.verified` is false and the board fields are absent;
     * the screen shows the reason and accepts no moves.
     */
    data class Unverified(val report: UltraNetGamesApi.MovesReport) : PvpTranscriptOutcome

    data class Refused(val code: String, val message: String) : PvpTranscriptOutcome
    data class Unavailable(val message: String) : PvpTranscriptOutcome
}

internal sealed interface PvpPlyOutcome {
    /** The ply is stored. [plies] is the transcript's length as the service counts it. */
    data class Sent(val receipt: UltraNetGamesApi.MoveReport) : PvpPlyOutcome

    /** This phone is not on move: the service said so, or the transcript says the other side is. */
    data class NotYourTurn(val message: String) : PvpPlyOutcome

    data class Refused(val code: String, val message: String) : PvpPlyOutcome
    data object WalletLocked : PvpPlyOutcome
    data class Unavailable(val message: String) : PvpPlyOutcome
}

internal class PvpBoardFlow(
    /** This wallet's address, or null while it is locked. */
    private val address: () -> String?,
    /** The transcript, as the service answers it. */
    private val read: suspend (gameId: String, matchId: String) -> GamesResult<UltraNetGamesApi.MovesReport>,
    /** `POST /matches/{game}/{match}/start`, already bound to the API. */
    private val startRequest: suspend (
        gameId: String,
        matchId: String,
        chainId: Int,
        nonce: String,
        timestamp: Long,
        publicKeyHex: String,
        signatureHex: String,
    ) -> GamesResult<UltraNetGamesApi.MatchReport>,
    /** `POST /matches/{game}/{match}/move`, already bound to the API. */
    private val moveRequest: suspend (
        gameId: String,
        matchId: String,
        chainId: Int,
        ply: Int,
        move: String,
        nonce: String,
        timestamp: Long,
        publicKeyHex: String,
        signatureHex: String,
    ) -> GamesResult<UltraNetGamesApi.MoveReport>,
    /** Sign the bytes of one message. Hashes once, with the wallet's own key. */
    private val sign: suspend (preimage: ByteArray) -> SignedGameMessage?,
    private val newNonce: () -> String = {
        ByteArray(16).also(SecureRandom()::nextBytes).joinToString("") { byte -> "%02x".format(byte) }
    },
    private val now: () -> Long = { System.currentTimeMillis() / 1_000L },
    private val chainId: Int = CHESS_CHAIN_ID,
    private val gameId: String = CHESS_REGISTRY_ID,
) {

    /**
     * The last message this flow built, kept so a retry sends the same bytes.
     *
     * One entry, keyed by what it was for: a stale ply offered for another look would be a signature reused at a
     * different moment of the game, which is exactly what the ply inside the message exists to prevent.
     */
    private var pending: Pending? = null

    private data class Pending(
        val matchId: String,
        val ply: Int,
        val move: String,
        val nonce: String,
        val timestamp: Long,
        val signed: SignedGameMessage,
    )

    /** Begin the match, or answer that it has already begun. */
    suspend fun begin(matchId: String): PvpBoardOutcome {
        val me = address() ?: return PvpBoardOutcome.WalletLocked
        val code = MatchCode.normalize(matchId)
            ?: return PvpBoardOutcome.Refused("invalid_match", "That is not a match code.")
        val nonce = newNonce()
        val timestamp = now()
        val preimage = try {
            GameEventSigner.startPreimage(gameId, chainId, code, nonce, timestamp)
        } catch (broken: IllegalArgumentException) {
            return PvpBoardOutcome.Refused("invalid_match", broken.message ?: "That match cannot be started.")
        }
        val signed = sign(preimage) ?: return PvpBoardOutcome.WalletLocked
        if (!signed.address.equals(me, ignoreCase = true)) {
            return PvpBoardOutcome.Refused("signer_changed", "The wallet that signed is not the one that is open.")
        }
        return when (
            val answer = startRequest(gameId, code, chainId, nonce, timestamp, signed.publicKeyHex, signed.signatureHex)
        ) {
            is GamesResult.Ok -> when (answer.value.state) {
                // Begun, by this phone or by the other one: an answer either way.
                "playing" -> PvpBoardOutcome.Playing(answer.value)
                "active" -> PvpBoardOutcome.Refused(
                    "stakes_not_held",
                    "Both stakes have to be in before the game begins.",
                )
                else -> PvpBoardOutcome.Refused("match_not_active", "That match is ${answer.value.state}.")
            }
            is GamesResult.Refused -> PvpBoardOutcome.Refused(answer.code, answer.message)
            is GamesResult.Unavailable -> PvpBoardOutcome.Unavailable(answer.message)
        }
    }

    /** One read of the transcript, and whether the service stands behind it. */
    suspend fun transcript(matchId: String): PvpTranscriptOutcome {
        val code = MatchCode.normalize(matchId)
            ?: return PvpTranscriptOutcome.Refused("invalid_match", "That is not a match code.")
        return when (val answer = read(gameId, code)) {
            is GamesResult.Ok ->
                if (answer.value.verified) {
                    PvpTranscriptOutcome.Verified(answer.value)
                } else {
                    PvpTranscriptOutcome.Unverified(answer.value)
                }
            is GamesResult.Refused -> PvpTranscriptOutcome.Refused(answer.code, answer.message)
            is GamesResult.Unavailable -> PvpTranscriptOutcome.Unavailable(answer.message)
        }
    }

    /**
     * Send one ply, signed over its own number in the game.
     *
     * `myColour` is the colour the match declared for this wallet. The check here is a courtesy — the service decides —
     * but a tap that could only be refused is not worth a signature.
     */
    suspend fun send(matchId: String, ply: Int, move: String, myColour: String): PvpPlyOutcome {
        val me = address() ?: return PvpPlyOutcome.WalletLocked
        val code = MatchCode.normalize(matchId)
            ?: return PvpPlyOutcome.Refused("invalid_match", "That is not a match code.")
        val expected = if (ply % 2 == 1) "white" else "black"
        if (expected != myColour) {
            return PvpPlyOutcome.NotYourTurn("Ply $ply is not this wallet's move.")
        }
        // The same ply and the same move resent is the same signature: a lost answer must not cost a turn.
        val resent = pending?.takeIf { it.matchId == code && it.ply == ply && it.move == move }
        val nonce: String
        val timestamp: Long
        val signed: SignedGameMessage
        if (resent != null) {
            // The same ply, the same bytes, the same signature: the service already may hold this one, and a second
            // signature over the same ply would be a second authority for one move.
            nonce = resent.nonce
            timestamp = resent.timestamp
            signed = resent.signed
        } else {
            nonce = newNonce()
            timestamp = now()
            val preimage = try {
                GameEventSigner.movePreimage(gameId, chainId, code, ply, move, nonce, timestamp)
            } catch (broken: IllegalArgumentException) {
                return PvpPlyOutcome.Refused("invalid_move", broken.message ?: "That move cannot be sent.")
            }
            signed = sign(preimage) ?: return PvpPlyOutcome.WalletLocked
        }
        if (!signed.address.equals(me, ignoreCase = true)) {
            return PvpPlyOutcome.Refused("signer_changed", "The wallet that signed is not the one that is open.")
        }
        pending = Pending(code, ply, move, nonce, timestamp, signed)
        return when (
            val answer = moveRequest(
                gameId,
                code,
                chainId,
                ply,
                move,
                nonce,
                timestamp,
                signed.publicKeyHex,
                signed.signatureHex,
            )
        ) {
            is GamesResult.Ok -> {
                pending = null
                PvpPlyOutcome.Sent(answer.value)
            }
            // A refusal is about the move, so the next attempt signs again rather than resending it.
            is GamesResult.Refused -> {
                pending = null
                if (answer.code == "not_your_turn" || answer.code == "wrong_ply") {
                    PvpPlyOutcome.NotYourTurn(answer.message)
                } else {
                    PvpPlyOutcome.Refused(answer.code, answer.message)
                }
            }
            // The answer was lost, not the move: keep the bytes so the retry sends exactly these.
            is GamesResult.Unavailable -> PvpPlyOutcome.Unavailable(answer.message)
        }
    }
}
