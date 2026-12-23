package cc.ultranet.ultraverse.data

/**
 * The code a PvP player types to join a match: the match id itself, grouped so it can be read aloud.
 *
 * A code is a match id and nothing else — the service stores the declaration under it, and the rest of what a
 * joiner needs (who the players are, the nonce and the timestamp the first signature covered) comes from
 * `GET /matches/{game}/{match}`. Keeping the code short is only possible because the server keeps those terms; a
 * code that carried them itself would be a paragraph.
 *
 * **The ids this app issues are 16 lowercase hex characters**, so grouping and un-grouping are unambiguous: spaces,
 * dashes and capitals are separators a person adds while typing, never part of the id. An id another client created
 * with other characters stays valid to the service but does not pass this input, which is the honest answer — this
 * lobby reads codes it can also produce.
 */
internal object MatchCode {

    /** How many characters a code this app issues has. */
    const val LENGTH = 16

    private val CODE = Regex("^[0-9a-f]{$LENGTH}$")

    /** What a player reads out: `a1b2 c3d4 e5f6 a7b8`. */
    fun format(matchId: String): String = matchId.chunked(4).joinToString(" ")

    /**
     * What was typed, as a match id, or `null` when it is not one.
     *
     * Spaces, dashes, tabs and capitals are the separators people type; they are removed before the shape is
     * checked, because they are never part of an id this app issued.
     */
    fun normalize(input: String): String? {
        val stripped = input.lowercase().filterNot { it == ' ' || it == '-' || it == '\t' || it == '\n' || it == '\r' }
        return stripped.takeIf { CODE.matches(it) }
    }

    /** Progress for the input field: how many usable characters have been typed, 0..[LENGTH]. */
    fun typed(input: String): Int =
        input.lowercase().count { it in '0'..'9' || it in 'a'..'f' }.coerceAtMost(LENGTH)

    /** A fresh code, from bytes the caller supplies so a test can pin it. */
    fun fresh(bytes: ByteArray): String {
        require(bytes.size >= LENGTH / 2) { "A match code needs ${LENGTH / 2} bytes of randomness." }
        return bytes.copyOf(LENGTH / 2).joinToString("") { byte -> "%02x".format(byte) }
    }
}
