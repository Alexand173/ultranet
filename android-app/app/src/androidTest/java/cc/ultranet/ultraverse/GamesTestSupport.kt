package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.ui.chess.CHESS_CHAIN_ID
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessPayload
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.PieceType
import cc.ultranet.ultraverse.wallet.GameEventSigner

/**
 * What these tests need to name a move and to build the evidence the app would send.
 *
 * Neither belongs in the app: nothing shipped formats a move as text any more, and the payload is produced by the
 * screen. [payloadHex] calls the same builder the screen calls, so an assertion about the wire is about the bytes the
 * app really sends rather than about a fixture someone wrote by hand.
 *
 * Same UCI rules as the referee's reader: castling is the king's move (`e1g1`), en passant the capturing pawn's
 * diagonal (`e5d6`), promotion adds the piece as a lowercase letter. Squares are `rank * 8 + file`, rank 0 at the top.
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

/** The `result/v1` payload a reported win carries, as hex — `null` where the format cannot describe the game. */
internal fun payloadHex(
    mode: ChessMode,
    startFen: String?,
    moves: List<Move>,
    day: Int = 20_700,
): String? = runCatching { ChessPayload.forWin(mode, CHESS_CHAIN_ID, day, startFen, moves) }
    .getOrNull()
    ?.let(GameEventSigner::toHex)
