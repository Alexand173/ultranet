package cc.ultranet.ultraverse.ui.chess

/**
 * The canonical `chess/v1` replay the games service verifies.
 *
 * The service replays the game itself and only then marks the result verified, so this is the evidence, not a
 * description of it. The shape is the one `ChessResultRequest.replay` parses on the server (serde with
 * `deny_unknown_fields`), and the moves are UCI long algebraic — the same strings the referee reads:
 *
 * ```json
 * {"v":1,"rules":"chess/v1","chain_id":3,"mode":"classic","player":"<64 lowercase hex>",
 *  "start":{"fen":"..."},"moves":["e2e4","e7e5"],"claimed":{"result":"player_win","plies":2}}
 * ```
 *
 * Two fields carry rules rather than data. `start.fen` is the position the game began from, so `random` needs no
 * special case on the server — its shuffled back rank *is* the start. And `player` must be the same address the
 * submission names, normalised to 64 lowercase hex, because the referee refuses a replay addressed to someone else.
 *
 * Built by hand rather than through a JSON library: every value here is hex, a FEN or a UCI move, the output is
 * compared byte for byte by a golden test, and a replay that serialised differently on two runs would be a defect
 * the service could see and would refuse.
 */
internal object ChessReplay {

    /** The format version this app writes; the service refuses anything else. */
    const val FORMAT_VERSION = 1

    /** The only rules version the server implements. */
    const val RULES = "chess/v1"

    /** Ultra Chess lives on AppChain #3; the replay names the chain the submission is for. */
    const val CHAIN_ID = 3

    /** The one result the app reports: it only submits games the player won. */
    const val CLAIMED_RESULT = "player_win"

    private val MODES = setOf("classic", "random", "anti")

    /**
     * `a1`..`h8`. Squares are `rank * 8 + file` with rank 0 at the top, so the rank digit is `8 - rank`.
     */
    fun squareName(square: Int): String {
        require(square in 0..63) { "square $square is not on the board" }
        return "${'a' + (square % 8)}${'8' - (square / 8)}"
    }

    /**
     * UCI long algebraic: castling is the king's own move (`e1g1`), en passant the capturing pawn's diagonal
     * (`e5d6`), and promotion adds the piece as a lowercase letter. Nothing else is added — no checks, no captures,
     * no disambiguation — because the service compares the string against its own move generator.
     */
    fun uci(move: Move): String = buildString(5) {
        append(squareName(move.from))
        append(squareName(move.to))
        when (move.promotion) {
            PieceType.Queen -> append('q')
            PieceType.Rook -> append('r')
            PieceType.Bishop -> append('b')
            PieceType.Knight -> append('n')
            null, PieceType.Pawn, PieceType.King -> Unit
        }
    }

    /**
     * 64 lowercase hex with no `0x`, the form the service stores and compares — or `null` when the text is not an
     * address at all, so a caller can refuse to send rather than send something the server will reject.
     */
    fun normalizeAddress(address: String): String? {
        val trimmed = address.trim()
            .removePrefix("0x")
            .removePrefix("0X")
            .lowercase()
        val isHex = trimmed.length == 64 && trimmed.all { character ->
            character in '0'..'9' || character in 'a'..'f'
        }
        return if (isHex) trimmed else null
    }

    /**
     * The replay as JSON, or `null` when the inputs cannot describe one: an address that is not an address, a mode
     * the service does not know, an empty start position, or no moves (a game with no moves cannot be a win).
     *
     * `claimed.plies` is the number of moves actually played, which is the number the referee recomputes — the
     * submission's own `plies` has to agree with it or the result is recorded unverified.
     */
    fun toJson(
        startFen: String,
        mode: String,
        player: String,
        moves: List<Move>,
        result: String = CLAIMED_RESULT,
    ): String? {
        val address = normalizeAddress(player) ?: return null
        if (mode !in MODES) return null
        if (startFen.isBlank()) return null
        if (moves.isEmpty()) return null
        return buildString(180 + moves.size * 9) {
            append("{\"v\":").append(FORMAT_VERSION)
            append(",\"rules\":\"").append(RULES).append('"')
            append(",\"chain_id\":").append(CHAIN_ID)
            append(",\"mode\":\"").append(mode).append('"')
            append(",\"player\":\"").append(address).append('"')
            append(",\"start\":{\"fen\":\"").append(escaped(startFen)).append("\"}")
            append(",\"moves\":[")
            moves.forEachIndexed { index, move ->
                if (index > 0) append(',')
                append('"').append(uci(move)).append('"')
            }
            append(']')
            append(",\"claimed\":{\"result\":\"").append(result).append('"')
            append(",\"plies\":").append(moves.size)
            append("}}")
        }
    }

    /** A FEN holds no quotes or backslashes, but a value interpolated into JSON is escaped anyway. */
    private fun escaped(text: String): String =
        text.replace("\\", "\\\\").replace("\"", "\\\"")
}
