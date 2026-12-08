package cc.ultranet.ultraverse.data

/**
 * The games session this process holds.
 *
 * In memory only. A session token is a bearer credential for this wallet's writes, so the app never writes it to
 * disk: it is used within one run and a restart simply signs in again, which the service expects anyway — its tokens
 * last an hour and there is no refresh.
 *
 * An expired token is never sent. Sending one would earn a `401` that looks like a refusal of the player's result,
 * and the honest thing to do with a credential that has run out is to stop using it.
 */
internal class GamesSession(private val now: () -> Long = System::currentTimeMillis) {

    @Volatile
    private var token: String? = null

    @Volatile
    private var expiresAtMillis: Long = 0

    /** The token to send, or `null` when there is none or it has expired. */
    fun current(): String? {
        val held = token ?: return null
        if (now() >= expiresAtMillis) {
            token = null
            return null
        }
        return held
    }

    /** Takes the token the service just issued, with the expiry the service named (seconds, its own clock). */
    fun adopt(token: String, expiresAtSeconds: Long) {
        this.token = token.takeIf { it.isNotBlank() }
        this.expiresAtMillis = expiresAtSeconds * 1000
    }

    /** Drops the token: on sign-out, or when the service says it is no longer valid. */
    fun clear() {
        token = null
        expiresAtMillis = 0
    }
}
