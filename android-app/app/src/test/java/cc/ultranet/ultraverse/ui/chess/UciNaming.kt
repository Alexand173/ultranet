package cc.ultranet.ultraverse.ui.chess

/**
 * UCI long algebraic naming, so a test can play the moves it means by name.
 *
 * This lives in the test source set, not in the app: nothing the app ships formats a move as text any more. The
 * `result/v1` payload writes squares as bytes, and the retired `chess/v1` serializer that used to name them is gone.
 *
 * Same rules as the referee's own reader: castling is the king's move (`e1g1`), en passant the capturing pawn's
 * diagonal (`e5d6`), and promotion adds the piece as a lowercase letter. Squares are `rank * 8 + file` with rank 0
 * at the top, so the rank digit is `8 - rank`.
 */
internal fun squareName(square: Int): String {
    require(square in 0..63) { "square $square is not on the board" }
    return "${'a' + (square % 8)}${'8' - (square / 8)}"
}

internal fun uci(move: Move): String = buildString(5) {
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
