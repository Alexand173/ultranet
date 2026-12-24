package cc.ultranet.ultraverse.ui.chess

/**
 * The service speaks UCI (`e2e4`, `e7e8q`); this app speaks square indexes.
 *
 * The two numberings disagree, and that is the whole reason this file exists. The board draws rank 8 at index 0
 * (`ChessRules.ChessPosition.squares` is rank-major from the top), while the service counts `a1` as 0 and adds eight
 * per rank from the bottom: `e2` is 12 there and 52 here. A conversion written by eye is off by a board.
 *
 * Pure, and pinned by a test against the service's own numbers, so a ply this app sends is the ply the service
 * replays.
 */
internal object ChessUci {

    /** A board index as the service's square name: `a1`..`h8`, with the rank flipped. */
    fun name(index: Int): String {
        require(index in 0..63) { "a square index is 0..63" }
        val file = index % 8
        val rankFromTop = index / 8
        return "${'a' + file}${'1' + (7 - rankFromTop)}"
    }

    /** A board index as the service counts it: `a1` is 0, `h8` is 63. */
    fun serviceIndex(index: Int): Int {
        require(index in 0..63) { "a square index is 0..63" }
        val file = index % 8
        val rankFromTop = index / 8
        return file + 8 * (7 - rankFromTop)
    }

    /**
     * The ply as the service reads it.
     *
     * A promotion is a lowercase piece letter, and only a promotion carries one. PvP is Classic, where the king is
     * not a promotion piece: a king promotion here is a bug in the caller, not a move to send.
     */
    fun of(move: Move): String {
        val letter = when (move.promotion) {
            null -> ""
            PieceType.Rook -> "r"
            PieceType.Bishop -> "b"
            PieceType.Knight -> "n"
            PieceType.Queen -> "q"
            PieceType.Pawn, PieceType.King -> error("a pawn cannot promote to that piece")
        }
        return name(move.from) + name(move.to) + letter
    }

    /**
     * The position a transcript reaches, or `null` when a ply is not a legal move in the position it arrives at.
     *
     * The service is what decides whether a game is legal — this exists so the board can draw the game it is told
     * about rather than one it hopes for, and so a transcript it cannot follow is visibly not a board instead of a
     * board with an invented move in it.
     */
    fun position(moves: List<String>, mode: ChessMode = ChessMode.Classic): ChessPosition? {
        val played = movesOf(moves, mode) ?: return null
        return played.fold(ChessPosition.standard()) { at, move -> ChessRules.apply(at, move) }
    }

    /**
     * The transcript as moves, or `null` at the first ply that is not legal where it arrives.
     *
     * The resignation payload needs the moves themselves, and the board needs the position they reach: both come from
     * this one replay, so the two can never describe different games.
     */
    fun movesOf(moves: List<String>, mode: ChessMode = ChessMode.Classic): List<Move>? {
        var position = ChessPosition.standard()
        val played = ArrayList<Move>(moves.size)
        for (ply in moves) {
            val legal = ChessRules.legalMoves(position, mode).firstOrNull { of(it) == ply } ?: return null
            played += legal
            position = ChessRules.apply(position, legal)
        }
        return played
    }
}
