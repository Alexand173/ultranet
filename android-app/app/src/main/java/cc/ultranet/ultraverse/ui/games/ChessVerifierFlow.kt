package cc.ultranet.ultraverse.ui.games

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.SubmittedVerifier
import org.json.JSONObject

/**
 * What became of preparing a submission for signature.
 *
 * Deliberately not a boolean: a refusal names the rule that stopped it, because "this wallet is not the chain's
 * owner" and "the package does not hold together" are two different afternoons for the person reading it.
 */
internal sealed interface PrepareOutcome {
    data class Ready(val request: VerifierRequest) : PrepareOutcome

    data class Refused(val message: String) : PrepareOutcome
}

/** What became of the signature. [Signed] carries the two values the service verifies; nothing was sent. */
internal sealed interface SignOutcome {
    data class Signed(
        val request: VerifierRequest,
        val publicKeyHex: String,
        val signatureHex: String,
    ) : SignOutcome

    /** No key was used: a locked wallet, a refused role, or a native failure. Not a refusal by the service. */
    data class NothingSigned(val message: String) : SignOutcome
}

/** What became of the submission. */
internal sealed interface SubmitOutcome {
    data class Accepted(val verifierId: String, val status: String) : SubmitOutcome

    /** The service read the request and said no; [code] is its own word for why. */
    data class Refused(val code: String, val message: String) : SubmitOutcome

    /** It may or may not have landed. The next step is to look, not to sign again. */
    data class Unsent(val message: String) : SubmitOutcome

    /** Nothing was sent, and nothing was wrong with the service: an expired window, or no signature at all. */
    data class NothingSent(val message: String) : SubmitOutcome
}

/**
 * The one path from a shipped referee package to a submission the owner signed — in three separate steps.
 *
 * The separation is the design, not tidiness:
 *
 * * [prepare] is free. It builds the nonce, timestamp and digest and checks the package against itself.
 * * [sign] uses the key. It produces a signature and **sends nothing**, so the screen can show the exact public key
 *   and signature to the person who is about to hand them to a service.
 * * [submit] is the write. It runs only when called, so a tap that signs cannot also file a record with the registry.
 *
 * Everything the steps touch is injected: the wallet is read through lambdas, the network through a function, and the
 * clock and hash through values. That is what lets the decisions be tested without a keystore or a server — and a
 * wrong role is refused before a key is used, not after a refused round trip.
 */
internal class ChessVerifierFlow(
    private val walletAddress: () -> String?,
    private val publicKeyHex: () -> String?,
    private val signDigest: suspend (ByteArray) -> ByteArray?,
    private val submitRequest: suspend (JSONObject) -> GamesResult<SubmittedVerifier>,
    private val nowSeconds: () -> Long,
    private val newNonce: () -> String,
    private val sha3: (ByteArray) -> ByteArray,
    /** Optional check of the signature against the public key, when the platform can do it. */
    private val verify: ((publicKey: ByteArray, message: ByteArray, signature: ByteArray) -> Boolean)? = null,
) {

    /**
     * Build an attempt: a fresh nonce, the phone's clock, and the digest over the whole submission.
     *
     * Refuses when the wallet is not the chain's owner. The service decides that again from its own ledger, so this
     * is not the authorisation — it is the screen not offering a signature the owner of this phone cannot make.
     */
    fun prepare(submission: RefereeSubmission): PrepareOutcome {
        val address = walletAddress()
            ?: return PrepareOutcome.Refused("There is no wallet on this phone. Create or restore one first.")
        if (address != CHESS_CHAIN_OWNER) {
            return PrepareOutcome.Refused(
                "This wallet is ${shorten(address)}. AppChain #$CHESS_VERIFIER_CHAIN_ID belongs to " +
                    "${shorten(CHESS_CHAIN_OWNER)}, and the service accepts a submission only from the chain's " +
                    "current owner.",
            )
        }
        if (submission.gameId != CHESS_VERIFIER_GAME_ID) {
            return PrepareOutcome.Refused("The package is filed under ${submission.gameId}, not chess.")
        }
        val nonce = newNonce()
        if (nonce.length < 16 || nonce.length > 64 || !isHex(nonce)) {
            return PrepareOutcome.Refused("The nonce this phone produced is not 16 to 64 lowercase hex characters.")
        }
        val timestamp = nowSeconds()
        val digest = submissionDigest(submission, nonce, timestamp, sha3)
        return PrepareOutcome.Ready(
            VerifierRequest(
                submission = submission,
                nonce = nonce,
                timestamp = timestamp,
                digestHex = toHex(digest),
            ),
        )
    }

    /**
     * Sign the prepared digest with the wallet's own key. Nothing is sent and nothing is recorded.
     *
     * A null from the wallet is not one cause: it is locked, or the native signer failed, or the wallet locked while
     * the signature was being made. The message says all three rather than guessing at one.
     */
    suspend fun sign(request: VerifierRequest): SignOutcome {
        val address = walletAddress()
            ?: return SignOutcome.NothingSigned("There is no wallet on this phone. Create or restore one first.")
        if (address != CHESS_CHAIN_OWNER) {
            return SignOutcome.NothingSigned(
                "This wallet (${shorten(address)}) does not hold the key of AppChain " +
                    "#$CHESS_VERIFIER_CHAIN_ID's owner, so it cannot sign this submission.",
            )
        }
        val key = publicKeyHex()
            ?: return SignOutcome.NothingSigned("The wallet has no public key loaded. Unlock it and try again.")
        val digest = hexToBytes(request.digestHex)
        val signature = signDigest(digest)
            ?: return SignOutcome.NothingSigned(
                "The wallet did not sign: it is locked, or the local signer failed, or it locked while signing. " +
                    "Unlock it and try again.",
            )
        val signatureHex = toHex(signature)
        signature.fill(0)
        // A signature that does not verify against the key it will be sent with is one the service will refuse with
        // the same opaque 401 as a wrong key. Catching it here is the difference between "try again" and "why".
        if (verify != null) {
            val ok = runCatching {
                verify(hexToBytes(key), digest, hexToBytes(signatureHex))
            }.getOrDefault(false)
            if (!ok) {
                return SignOutcome.NothingSigned(
                    "The signature this phone produced does not verify against its own public key, so it is not " +
                        "submitted. Unlock the wallet and try again.",
                )
            }
        }
        digest.fill(0)
        return SignOutcome.Signed(request = request, publicKeyHex = key, signatureHex = signatureHex)
    }

    /**
     * Hand the signed attempt to the service. Only called from the screen's explicit submission.
     *
     * An attempt older than the service's window is not sent: the service would answer 401 with the same sentence it
     * reserves for a bad signature, which reads as "the owner signed wrongly" when the truth is "this is stale".
     */
    suspend fun submit(signed: SignOutcome.Signed): SubmitOutcome {
        if (hasExpired(signed.request, nowSeconds())) {
            return SubmitOutcome.NothingSent(
                "This attempt was signed more than $VERIFIER_PROOF_WINDOW_SECONDS seconds ago, so the service would " +
                    "refuse it as stale. Sign the request again.",
            )
        }
        val body = verifierSubmitBody(
            submission = signed.request.submission,
            nonce = signed.request.nonce,
            timestamp = signed.request.timestamp,
            publicKeyHex = signed.publicKeyHex,
            signatureHex = signed.signatureHex,
        )
        return when (val answer = submitRequest(body)) {
            is GamesResult.Ok -> SubmitOutcome.Accepted(
                verifierId = answer.value.verifierId,
                status = answer.value.status,
            )
            is GamesResult.Refused -> SubmitOutcome.Refused(code = answer.code, message = answer.message)
            is GamesResult.Unavailable -> SubmitOutcome.Unsent(answer.message)
        }
    }

    /** The first eight and last six characters of an address: enough to tell two wallets apart, short enough to read. */
    private fun shorten(address: String): String =
        if (address.length <= 18) address else "${address.take(8)}…${address.takeLast(6)}"
}
