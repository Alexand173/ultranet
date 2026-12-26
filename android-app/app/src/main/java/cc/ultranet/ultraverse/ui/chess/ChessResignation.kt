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

    /** `result/v1`: no variant byte, and Classic is all it can describe. */
    const val VERSION_V1 = 1

    /** `result/v2`: one byte longer, and the byte is the ruleset. */
    const val VERSION_V2 = 2

    /** `result/v1`, under the name this app has always used for it. */
    const val VERSION = VERSION_V1

    /** The rulesets `result/v2` names, in the payload's numbering. */
    const val VARIANT_CLASSIC = 0
    const val VARIANT_RANDOM = 1
    const val VARIANT_ANTI = 2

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

    /** `claimed` when this side lost. A loser can report a finished game, and saying so is the truthful claim. */
    const val CLAIM_LOSS = 2

    /** `claimed` when the game was drawn. */
    const val CLAIM_DRAW = 3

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

    /**
     * `1..=4` as the spec numbers them, or 0 for a move that does not promote.
     *
     * The fifth code is Anti-Chess's alone: a pawn there may become a king, and the payload says so with `5`. In the
     * other two rulesets a king is not a promotion the referee reads, so the code stays 0.
     */
    fun promotionCode(type: PieceType?, variant: Int? = null): Int = when (type) {
        null -> 0
        PieceType.Queen -> 1
        PieceType.Rook -> 2
        PieceType.Bishop -> 3
        PieceType.Knight -> 4
        PieceType.King -> if (variant == VARIANT_ANTI) 5 else 0
        // A pawn is not a promotion the referee knows, in any ruleset.
        PieceType.Pawn -> 0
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
        variant: Int? = null,
    ): ByteArray {
        require(chainId > 0) { "The chain id must be positive." }
        require(day >= 0) { "The day must not be negative." }
        require(claimed in CLAIM_NONE..CLAIM_DRAW) {
            "A claim is 0 (none), 1 (win), 2 (loss) or 3 (draw); $claimed is none of them."
        }
        require(moves.size <= MAX_MOVES) { "A game of ${moves.size} moves is longer than the referee reads." }
        require(variant == null || variant in VARIANT_CLASSIC..VARIANT_ANTI) {
            "A ruleset is 0, 1 or 2; $variant is none of them."
        }
        // Anti-Chess starts from the standard position: the referee refuses a start in an anti payload, so one is
        // never written. The refusal is here rather than at the service because this is where the game is described.
        require(variant != VARIANT_ANTI || startFen == null) {
            "Anti-Chess cannot carry a starting position."
        }
        // v2 removed the agreement flag. There is no bit to set, and a bit nobody defined is a refusal.
        require(variant == null || flags and FLAG_DRAW_AGREED == 0) {
            "result/v2 has no draw-agreement flag."
        }
        val fen = startFen?.toByteArray(Charsets.US_ASCII)
        if (fen != null) require(fen.size in 1..MAX_FEN) { "The starting position is not a FEN the referee reads." }

        val named = variant
        val out = ByteArrayOutputStream(22 + (fen?.size ?: 0) + moves.size * 3)
        out.write(if (named == null) VERSION_V1 else VERSION_V2)
        out.write(GAME)
        out.write(u32(chainId))
        out.write(u32(day))
        out.write(if (side == Side.White) 0 else 1)
        // v2 puts the ruleset here, which is why every field below it moves one byte to the right.
        if (named != null) out.write(named)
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
            out.write(promotionCode(move.promotion, named))
        }
        return out.toByteArray()
    }

    /**
     * The claim this side makes about a finished game, read off the referee's verdict.
     *
     * The referee does not believe the claim — it replays the payload and decides — but a payload that says "I won"
     * about a game this side lost is a lie written into a signed record. `null` is a game that is not over, which has
     * nothing to claim.
     */
    fun claimFor(winner: String?, myColour: String): Int = when (winner) {
        null -> CLAIM_NONE
        "draw" -> CLAIM_DRAW
        myColour -> CLAIM_WIN
        else -> CLAIM_LOSS
    }

    /**
     * The payload a finished game is reported with: the moves it was played with, this side, and its claim.
     *
     * A PvP result is this payload and nothing else — the same bytes the transcript holds, which is what lets the
     * service check that the result was played on the game it holds (`service.rs`, §3.3). The claim says what this
     * side believes; the referee replays and decides, so a loser's `CLAIM_LOSS` still settles on the board's verdict.
     *
     * Anti-Chess carries no start, because that ruleset has exactly one; Random carries the one it was issued.
     */
    fun forReport(
        mode: ChessMode,
        side: Side,
        claim: Int,
        chainId: Int,
        day: Int,
        startFen: String?,
        moves: List<Move>,
    ): ByteArray = when (mode) {
        ChessMode.Classic -> encode(chainId, day, side, startFen, moves, claimed = claim)
        ChessMode.Random ->
            encode(chainId, day, side, startFen, moves, claimed = claim, variant = VARIANT_RANDOM)
        ChessMode.AntiChess ->
            encode(chainId, day, side, null, moves, claimed = claim, variant = VARIANT_ANTI)
    }

    /**
     * The payload a reported win carries, one per ruleset: [forReport] with this side winning, as White.
     *
     * Classic stays on `result/v1`: nothing about it needs the variant byte, and a version that was never needed is
     * a version the other side has to support for nothing.
     *
     * Anti-Chess used to answer `null` here — "report it, prove nothing" — because v1 had no way to say which rules
     * judged it. The version fixed that, so every ruleset encodes now. The nullable type this replaced is gone
     * with it: there is no game the three encoders cannot describe.
     */
    fun forWin(
        mode: ChessMode,
        chainId: Int,
        day: Int,
        startFen: String?,
        moves: List<Move>,
    ): ByteArray = forReport(mode, Side.White, CLAIM_WIN, chainId, day, startFen, moves)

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
    /**
     * The other player's address, or null when the opponent is the computer.
     *
     * A PvP event names both players, and the service checks that the signer is one of the match's — so the opponent
     * is a fact the board reads (`GET /matches/{game}/{match}`) rather than a guess. Null is the machine case, and
     * only there: it is the one opponent whose address is `NO_WALLET`.
     */
    val opponent: String? = null,
    /**
     * The match is already registered by both players, so the ending declares nothing.
     *
     * The lobby declared it and the opponent joined; re-declaring from here would sign a *different* match under the
     * same id (`(me, NO_WALLET)`), which the service only tolerates because the row is older than the event.
     */
    val declared: Boolean = false,
    /**
     * The ruleset the game is being played under: the resignation's payload has to say which one judged it, or the
     * referee replays an anti game by standard rules and refuses a board that was finished.
     *
     * Deliberately **not** defaulted. A default would be the same bug in a smaller costume: a construction site that
     * forgot the ruleset would silently write `result/v1`, and nothing would say so.
     */
    val mode: ChessMode,
)

/** What became of a resignation, which is all the screen is allowed to show. */
internal sealed interface ChessResignOutcome {
    /**
     * The service verified the signatures, found the match open and the position undecided, and recorded it.
     * Only this outcome may be shown as a result.
     */
    data class Recorded(
        val outcome: String,
        /** The digest of the event's own bytes. */
        val digest: String,
        /** The transcript the event was recorded for, when the service named one. A different value. */
        val transcriptDigest: String? = null,
    ) : ChessResignOutcome

    /** The service applied a rule: no wallet, no match, a decided board, an event already recorded. */
    data class Refused(val code: String, val message: String) : ChessResignOutcome

    /** The wallet is locked, so there is no key to sign with. Nothing was sent. */
    data object WalletLocked : ChessResignOutcome

    /** The service could not be reached, or answered with something this app does not understand. */
    data class Unavailable(val message: String) : ChessResignOutcome
}

/** A fresh match id: a UUID is inside the service's 16..64 of `[a-z0-9_-]`. */
internal fun newChessMatchId(): String = UUID.randomUUID().toString()
