package cc.ultranet.ultraverse.ui.chess

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.MatchStakePayload
import cc.ultranet.ultraverse.wallet.MatchStakeRequest
import cc.ultranet.ultraverse.wallet.PvpStakeTerms
import org.json.JSONObject
import java.security.SecureRandom

/**
 * The second half of a PvP match: each wallet puts up the same stake, before anybody plays.
 *
 * # Why a pre-signed transfer, and not a payment
 *
 * A PvP win is not paid from a pool — the loser's wallet pays the winner. The service never holds a key, so the
 * only way it can charge the loser later is if the loser signed the transfer **now**: a whole `SignedTransfer`
 * against the opponent as recipient, plus a signature over terms that commit to those exact bytes
 * (`GameEventSigner.stakeDigest`). That is what `POST /matches/{game}/{match}/stake` stores, and what the payout
 * worker submits when a result arrives.
 *
 * Two consequences shape this class, and neither is a convention:
 *
 * 1. **Nothing is rebuilt on a retry.** A stake is one authority over one wallet for one match; a second signature
 *    over a fresh nonce would be a second authority. So the payload is built once, kept in [pending], and resent
 *    byte for byte after an [PvpStakeOutcome.Unavailable] — the same nonce, the same deadline, the same envelope,
 *    the same signature. A service that already stored it answers with the same `held`.
 * 2. **Only the service decides that both sides are in.** [Held] carries the match as the service reports it after
 *    the stake landed. The screen reads [PvpStakeOutcome.Held.report] and never assumes that this side's signature
 *    made the agreement — a stake that is `held` on one side and missing on the other is a blocked match, not a
 *    half-agreement.
 *
 * # What is refused before a signature
 *
 * A match that is not `active`, a wallet that is not one of its two players, a machine opponent (no key hashes to
 * [GameEventSigner.NO_WALLET], so nothing could ever charge it), and terms whose deadline cannot be met are all
 * answered as [PvpStakeOutcome.Refused] with a message, without touching a key.
 *
 * Every dependency is injected, like `PvpLobbyFlow`: the signing step needs the native library and the terms need
 * the node, so a JVM test passes stubs and checks every byte this class would send.
 */
internal sealed interface PvpStakeOutcome {
    /** The match as the service reports it, including each side's stake. Reads nothing else, signs nothing. */
    data class Waiting(val report: UltraNetGamesApi.MatchReport) : PvpStakeOutcome

    /**
     * This side's stake is stored, and the match is reported **as it stands after it landed**.
     *
     * A stake that is stored but whose match could not be read back is [Unavailable], never this: the report here
     * is what the screen draws its state from, so handing it a report from before the stake would show
     * "not staked" beside a live Sign button for a payment that has already happened.
     */
    data class Held(val stake: UltraNetGamesApi.StakeReport, val report: UltraNetGamesApi.MatchReport) : PvpStakeOutcome

    data class Refused(val code: String, val message: String) : PvpStakeOutcome
    data object WalletLocked : PvpStakeOutcome
    data class Unavailable(val message: String) : PvpStakeOutcome
}

internal class PvpStakeFlow(
    /** This wallet's address, or null while it is locked. */
    private val address: () -> String?,
    /** One registered match, as the service answers it. */
    private val read: suspend (gameId: String, matchId: String) -> GamesResult<UltraNetGamesApi.MatchReport>,
    /** The node's terms for this wallet's next transfer, or null when the node did not answer. */
    private val terms: suspend (payer: String, payee: String) -> PvpStakeTerms?,
    /** Sign the transfer and the binding over it. Never called for a match this side cannot stake. */
    private val sign: suspend (MatchStakeRequest) -> MatchStakePayload?,
    private val declare: suspend (gameId: String, matchId: String, body: JSONObject) -> GamesResult<UltraNetGamesApi.StakeReport>,
    private val newNonce: () -> String = { ByteArray(16).also(SecureRandom()::nextBytes).joinToString("") { byte -> "%02x".format(byte) } },
    /**
     * The phone's own clock, used for **one** thing: naming a term that is obviously dead before a signature is
     * spent. It never stamps a stake — the values come from [PvpStakeTerms] — and a term it accepts is not thereby
     * valid: the service decides that.
     */
    private val phoneNowSeconds: () -> Long = { System.currentTimeMillis() / 1_000L },
    private val gameId: String = CHESS_REGISTRY_ID,
) {

    /**
     * The bytes of the last stake this flow built, kept so a retry sends the same ones.
     *
     * One entry, not a map: a lobby stakes one match at a time, and a stale payload for another match would be a
     * signature reused across matches if it were ever sent.
     */
    private var pending: MatchStakePayload? = null

    /**
     * Put this side's stake up for [matchId], or answer why it cannot be.
     *
     * A stake that is already `held` for this wallet is not an error and is not signed again: the service is asked
     * for the match and [PvpStakeOutcome.Waiting] carries it, which is the same information the screen needs.
     */
    suspend fun stake(matchId: String): PvpStakeOutcome {
        val me = address() ?: return PvpStakeOutcome.WalletLocked
        val code = MatchCode.normalize(matchId)
            ?: return PvpStakeOutcome.Refused("invalid_match", "That is not a match code.")

        val report = when (val answer = read(gameId, code)) {
            is GamesResult.Ok -> answer.value
            is GamesResult.Refused -> return PvpStakeOutcome.Refused(answer.code, answer.message)
            is GamesResult.Unavailable -> return PvpStakeOutcome.Unavailable(answer.message)
        }

        val payee = when (me) {
            report.white -> report.black
            report.black -> report.white
            else -> return PvpStakeOutcome.Refused("not_your_match", "That match is between two other wallets.")
        }
        if (report.state != "active") {
            return PvpStakeOutcome.Refused("match_not_active", "Both wallets have to accept the match before staking.")
        }
        if (payee == GameEventSigner.NO_WALLET) {
            return PvpStakeOutcome.Refused("machine_opponent", "A machine has no wallet to pay, so it cannot be staked against.")
        }
        val mine = if (me == report.white) report.whiteStake else report.blackStake
        if (mine == "held") {
            // Already stored, by this phone or by an answer that was lost. Nothing to sign, nothing to send.
            return PvpStakeOutcome.Waiting(report)
        }

        val payload = pending?.takeIf { it.matchId == code && it.payer == me && it.payee == payee }
            ?: run {
                // The nonce and the fee come from the node, and a signature over terms nobody supplied would be a
                // transfer the service could not use.
                val schedule = terms(me, payee) ?: return PvpStakeOutcome.Unavailable(
                    "The node did not answer with this wallet's nonce, so nothing was signed.",
                )
                when (val built = build(code, me, payee, schedule)) {
                    is Built.Signed -> built.payload
                    is Built.BadTerms -> return PvpStakeOutcome.Refused("bad_terms", built.message)
                    Built.Unsigned -> return PvpStakeOutcome.WalletLocked
                }
            }

        val answer = declare(gameId, code, stakeBody(payload))
        return when (answer) {
            is GamesResult.Ok -> {
                if (answer.value.state != "held") {
                    // A stored stake that does not claim `held` is not something this phone may report as staked.
                    // The bytes are kept: the same envelope can be resent, which is exactly what a retry needs.
                    return PvpStakeOutcome.Unavailable(
                        "The service answered ${answer.value.state} instead of held; the stake is not confirmed.",
                    )
                }
                // The stake is stored; the agreement is the service's to report, so the match is read again.
                val after = when (val refreshed = read(gameId, code)) {
                    is GamesResult.Ok -> refreshed.value
                    is GamesResult.Refused -> {
                        pending = null
                        return PvpStakeOutcome.Refused(refreshed.code, refreshed.message)
                    }
                    // The stake landed but the match could not be read back. The old report is *before* this
                    // stake, and its card would say "not up yet" beside a live Sign button — so this answers
                    // "unconfirmed" instead of claiming anything. The bytes stay: a retry is the same payment
                    // (and the next read, which sees this side held, answers `Waiting` without resending).
                    is GamesResult.Unavailable -> return PvpStakeOutcome.Unavailable(refreshed.message)
                }
                pending = null
                PvpStakeOutcome.Held(answer.value, after)
            }
            is GamesResult.Refused -> {
                // A refusal is about the terms themselves, so the next attempt has to sign new ones.
                pending = null
                PvpStakeOutcome.Refused(answer.code, answer.message)
            }
            // The answer was lost, not the stake: keep the bytes and let the caller retry them unchanged.
            is GamesResult.Unavailable -> PvpStakeOutcome.Unavailable(answer.message)
        }
    }

    /** One read, for the screen that is waiting on the other side's stake. */
    suspend fun status(matchId: String): PvpStakeOutcome {
        val code = MatchCode.normalize(matchId)
            ?: return PvpStakeOutcome.Refused("invalid_match", "That is not a match code.")
        return when (val answer = read(gameId, code)) {
            is GamesResult.Ok -> PvpStakeOutcome.Waiting(answer.value)
            is GamesResult.Refused -> PvpStakeOutcome.Refused(answer.code, answer.message)
            is GamesResult.Unavailable -> PvpStakeOutcome.Unavailable(answer.message)
        }
    }

    /** What building one stake produced: a payload, a term this phone refuses to sign, or no signature. */
    private sealed interface Built {
        data class Signed(val payload: MatchStakePayload) : Built
        data class BadTerms(val message: String) : Built
        data object Unsigned : Built
    }

    /** Build and sign one stake. */
    private suspend fun build(
        matchId: String,
        payer: String,
        payee: String,
        schedule: PvpStakeTerms,
    ): Built {
        // The node's clock, not the phone's: see `PvpStakeTerms`.
        val now = schedule.serverNowSeconds
        val request = MatchStakeRequest(
            matchId = matchId,
            payer = payer,
            payee = payee,
            transferNonce = schedule.accountNonce,
            transferTimestamp = now,
            fee = schedule.fee,
            gasLimit = schedule.gasLimit,
            gasPrice = schedule.gasPrice,
            nonce = newNonce(),
            expiresAt = now + schedule.lifetimeSeconds,
        )
        // The same four rules the service applies without the signature; failing here names the rule instead of
        // spending a signature on a body that would be refused.
        request.problem(now)?.let { return Built.BadTerms(it) }
        // A deadline already behind this phone's clock is dead whatever the server thinks of it, and a signature
        // over it is spent for nothing. This is the screen the decision asked for: a courtesy, not a proof.
        if (request.expiresAt <= phoneNowSeconds()) {
            return Built.BadTerms("That deadline has already passed, so the transfer could never be used.")
        }
        val payload = sign(request) ?: return Built.Unsigned
        pending = payload
        return Built.Signed(payload)
    }

}

/**
 * The body `POST /api/games/matches/{game}/{match}/stake` reads, field for field (`StakeHoldRequest`).
 *
 * Written out rather than assembled from a map because the names are the service's, and a typo here is a refusal
 * with a message about a missing field. The envelope travels as the hex of the transfer's JSON, and `proof` is the
 * payer's signature over the terms plus the hash of exactly those bytes.
 */
internal fun stakeBody(payload: MatchStakePayload): JSONObject = JSONObject()
    .put("payer", payload.payer)
    .put("payee", payload.payee)
    .put("amount_units", payload.amountUnits)
    .put("nonce", payload.nonce)
    .put("expires_at", payload.expiresAt)
    .put("envelope_hash", payload.envelopeHashHex)
    .put("envelope", payload.envelopeHex)
    .put(
        "proof",
        JSONObject()
            .put("public_key", payload.publicKeyHex)
            .put("signature", payload.signatureHex),
    )
