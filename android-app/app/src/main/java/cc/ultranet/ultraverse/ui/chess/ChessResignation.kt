package cc.ultranet.ultraverse.ui.chess

import java.io.ByteArrayOutputStream
import java.util.UUID

/**
 * The `result/v1` payload Ultra Chess's referee replays, and the game state a resignation is written over.
 *
 * This is the client half of `docs/ULTRACHESS_REFEREE_SPEC_V1.md`. The node's referee is a WebAssembly module
 * that reads exactly these bytes and decides, from the board alone, whether the game is over; the encoding is
 * specified there and pinned here, so a change has to be made in both places before either is believed.
 *
 * Two conversions are easy to get wrong and are done in one place only, [square]:
 *
 * * the board on screen has **rank 0 at the top** (it draws the way a player reads it), while `result/v1`
 *   counts from **a1 = 0 upwards**. Every square written into a payload goes through [square].
 * * casting is the **king's** two-square move in the payload, which is what [Move.to] already holds, so a
 *   castling move needs no special case — only its promotion byte is zero, as it always is.
 */
internal object ChessPayload {

    /** The only payload version this app writes. */
    const val VERSION = 1

    /** Ultra Chess's game byte in `result/v1`. UltraGrid is 1. */
    const val GAME = 2

    /** The spec's ceiling; the referee refuses a longer list and so do we, before signing anything. */
    const val MAX_MOVES = 1_300

    /** The longest FEN the referee's rules accept. */
    const val MAX_FEN = 92

    /** Flag bits. */
    const val FLAG_FEN_START = 0x01
    const val FLAG_DRAW_AGREED = 0x02

    /** `claimed`, from the submitting side's point of view. A resignation claims nothing. */
    const val CLAIM_NONE = 0

    /** `claimed` when the payload is the win that ended the game. The referee replays regardless. */
    const val CLAIM_WIN = 1

    private const val MILLIS_PER_DAY = 86_400_000L

    /** Days since 1970-01-01, UTC — the `day` field, which the referee commits to and never reads. */
    fun dayOf(epochMillis: Long): Int = (epochMillis / MILLIS_PER_DAY).toInt()

    /**
     * The board square in `result/v1` terms: `a1 = 0, b1 = 1, … h1 = 7, a2 = 8, … h8 = 63`.
     *
     * The app's board is rank-major from the top, so rank 0 is the eighth rank and a square's payload index is
     * its file plus eight times its rank counted from the bottom.
     */
    fun square(appSquare: Int): Int {
        val file = appSquare % 8
        val rank = appSquare / 8
        return (7 - rank) * 8 + file
    }

    /** `1..=4` as the spec numbers them, or 0 for a move that does not promote. */
    fun promotionCode(type: PieceType?): Int = when (type) {
        null -> 0
        PieceType.Queen -> 1
        PieceType.Rook -> 2
        PieceType.Bishop -> 3
        PieceType.Knight -> 4
        // A pawn or a king is not a promotion the referee knows; the app never offers either.
        PieceType.Pawn, PieceType.King -> 0
    }

    /**
     * Encode one game: the position it started from (null for the standard start), the moves played, and the
     * side whose view the payload is written from.
     *
     * The payload is refused rather than truncated when it would not fit: a signed commitment to a payload the
     * referee will not read is worse than a resignation the app declines to sign.
     */
    fun encode(
        chainId: Int,
        day: Int,
        side: Side,
        startFen: String?,
        moves: List<Move>,
        flags: Int = 0,
        claimed: Int = CLAIM_NONE,
    ): ByteArray {
        require(chainId > 0) { "The chain id must be positive." }
        require(day >= 0) { "The day must not be negative." }
        require(moves.size <= MAX_MOVES) { "A game of ${moves.size} moves is longer than the referee reads." }
        val fen = startFen?.toByteArray(Charsets.US_ASCII)
        if (fen != null) require(fen.size in 1..MAX_FEN) { "The starting position is not a FEN the referee reads." }

        val out = ByteArrayOutputStream(20 + (fen?.size ?: 0) + moves.size * 3)
        out.write(VERSION)
        out.write(GAME)
        out.write(u32(chainId))
        out.write(u32(day))
        out.write(if (side == Side.White) 0 else 1)
        out.write(if (fen != null) flags or FLAG_FEN_START else flags)
        out.write(claimed)
        out.write(u16(moves.size))
        if (fen != null) {
            out.write(fen.size)
            out.write(fen)
        }
        for (move in moves) {
            out.write(square(move.from))
            out.write(square(move.to))
            out.write(promotionCode(move.promotion))
        }
        return out.toByteArray()
    }

    /**
     * The payload a reported win carries, or `null` when no referee can adjudicate this game.
     *
     * Classic and Random are ordinary chess from a start position, which is exactly what `result/v1`
     * describes: the service's referee replays the moves and reads the result off the final position, so the
     * win it records is the board's, not the screen's.
     *
     * Anti-Chess is not. The format carries no variant byte, so a referee reading an anti game would apply
     * the standard rules and refuse a win that really happened. `null` here means the win is still reported
     * and still recorded — its receipt simply says nothing proved it, which is the truth.
     */
    fun forWin(
        mode: ChessMode,
        chainId: Int,
        day: Int,
        startFen: String?,
        moves: List<Move>,
    ): ByteArray? = if (mode.kingIsRoyal) {
        encode(chainId, day, Side.White, startFen, moves, claimed = CLAIM_WIN)
    } else {
        null
    }

    private fun u16(value: Int) = byteArrayOf((value and 0xFF).toByte(), ((value ushr 8) and 0xFF).toByte())

    private fun u32(value: Int) = byteArrayOf(
        (value and 0xFF).toByte(),
        ((value ushr 8) and 0xFF).toByte(),
        ((value ushr 16) and 0xFF).toByte(),
        ((value ushr 24) and 0xFF).toByte(),
    )
}

/**
 * One game, as it stands when a player resigns it: everything needed to describe the position, and nothing
 * about a reward.
 *
 * [startFen] is null when the game began from the standard position — the common case — and the current FEN
 * otherwise (Random mode, or a board restored from somewhere else).
 */
internal data class ChessGameSnapshot(
    val matchId: String,
    val startFen: String?,
    val moves: List<Move>,
    val side: Side = Side.White,
)

/** What became of a resignation, which is all the screen is allowed to show. */
internal sealed interface ChessResignOutcome {
    /**
     * The service verified the signatures, found the match open and the position undecided, and recorded it.
     * Only this outcome may be shown as a result.
     */
    data class Recorded(val outcome: String, val digest: String) : ChessResignOutcome

    /** The service applied a rule: no wallet, no match, a decided board, an event already recorded. */
    data class Refused(val code: String, val message: String) : ChessResignOutcome

    /** The wallet is locked, so there is no key to sign with. Nothing was sent. */
    data object WalletLocked : ChessResignOutcome

    /** The service could not be reached, or answered with something this app does not understand. */
    data class Unavailable(val message: String) : ChessResignOutcome
}

/** A fresh match id: a UUID is inside the service's 16..64 of `[a-z0-9_-]`. */
internal fun newChessMatchId(): String = UUID.randomUUID().toString()
