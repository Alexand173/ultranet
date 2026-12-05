package cc.ultranet.ultraverse.data

/**
 * Signing in to the games service with the wallet the app already holds.
 *
 * The contract is the service's own, unchanged:
 *
 * 1. `POST /api/games/auth/challenge` `{address, purpose:"play"}` answers a one-time challenge and the 32 bytes to
 *    sign, as hex;
 * 2. the wallet signs **those bytes** — not the hex text — with the key it already uses for AppChain transactions;
 * 3. `POST /api/games/auth/verify` `{challenge_id, public_key, signature}` answers a session token;
 * 4. every later request carries it in `X-Wallet-Session`.
 *
 * `signDigest` is injected: this file never sees a seed, a key or an alias, and the test path uses a fake signer that
 * the fake server accepts. No part of this bypasses the service's verification — a signature it does not like earns
 * `auth_failed`, which is a refusal like any other.
 */
internal data class ChallengeReport(
    val challengeId: String,
    val address: String,
    val purpose: String,
    val issuedAt: Long,
    val expiresAt: Long,
    /** The 32 bytes to sign, hex. */
    val digestHex: String,
)

/** What `/api/games/auth/verify` answers. The token is shown once; only its hash is kept by the service. */
internal data class SessionReport(val token: String, val address: String, val expiresAt: Long)

internal suspend fun signIn(
    api: UltraNetGamesApi,
    address: String,
    publicKeyHex: String,
    signDigest: suspend (ByteArray) -> ByteArray?,
): GamesResult<SessionReport> {
    val challenge = when (val answer = api.authChallenge(address)) {
        is GamesResult.Ok -> answer.value
        is GamesResult.Refused -> return answer
        is GamesResult.Unavailable -> return answer
    }
    val digest = challenge.digestHex.hexToBytes()
        ?: return GamesResult.Unavailable("The games service sent a challenge this app cannot read.")
    // A wallet that refuses or cannot sign ends the attempt here: there is nothing to verify.
    val signature = signDigest(digest)
        ?: return GamesResult.Unavailable("The wallet did not sign the challenge; unlock it and try again.")
    return api.authVerify(challenge.challengeId, publicKeyHex, signature.toHex())
}

private fun String.hexToBytes(): ByteArray? {
    if (length % 2 != 0) return null
    val bytes = ByteArray(length / 2)
    for (index in bytes.indices) {
        val high = this[index * 2].digitToIntOrNull(16) ?: return null
        val low = this[index * 2 + 1].digitToIntOrNull(16) ?: return null
        bytes[index] = ((high shl 4) or low).toByte()
    }
    return bytes
}

private fun ByteArray.toHex(): String {
    val digits = "0123456789abcdef"
    return buildString(size * 2) {
        for (byte in this@toHex) {
            val value = byte.toInt() and 0xff
            append(digits[value ushr 4])
            append(digits[value and 0x0f])
        }
    }
}
