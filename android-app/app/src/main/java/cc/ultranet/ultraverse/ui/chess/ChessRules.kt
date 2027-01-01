package cc.ultranet.ultraverse.ui.chess

import kotlin.random.Random

/** Which side a piece belongs to. White is the player and sits at the bottom of the board. */
internal enum class Side {
    White,
    Black;

    fun opponent(): Side = if (this == White) Black else White
}

internal enum class PieceType { Pawn, Knight, Bishop, Rook, Queen, King }

/**
 * The three rulesets the one screen offers. [Classic] and [Random] differ only in the starting
 * position; [AntiChess] replaces the win condition.
 */
internal enum class ChessMode(val label: String) {
    Classic("Classic"),
    Random("Random"),
    AntiChess("Anti-Chess");

    /** Anti-Chess has no check and no checkmate: the king is a piece like any other. */
    val kingIsRoyal: Boolean get() = this != AntiChess

    /** Anti-Chess requires a capture whenever one is available. */
    val capturesAreCompulsory: Boolean get() = this == AntiChess

    /**
     * The word the service stores for this ruleset.
     *
     * Random has a word too (a solo Random game reports `mode: "random"`), but a networked match cannot be played
     * under it: a match carries no start position, and a Random game is played from one the service issues.
     */
    val wire: String
        get() = when (this) {
            Classic -> "classic"
            Random -> "random"
            AntiChess -> "anti"
        }

    /**
     * The ruleset a **declaration** names, or null for Classic.
     *
     * Classic returns null on purpose: the `v1` declaration has no room for a ruleset and already means Classic, so a
     * Classic match keeps the message every client has been taught to build. Anything else is named in the bytes.
     */
    val declared: String? get() = if (this == Classic) null else wire

    companion object {
        /** The ruleset a service answer names, or Classic for one that predates the field. */
        fun fromWire(value: String?): ChessMode = when (value) {
            null, "", "classic" -> Classic
            "anti" -> AntiChess
            "random" -> Random
            else -> Classic
        }
    }

    /**
     * Whether a pawn may become a king, which only Anti-Chess allows (B1.6).
     *
     * In the other two rulesets a king is royal, so a second one would be a position the rules cannot describe:
     * the king that may not be left attacked has to be findable.
     */
    val allowsKingPromotion: Boolean get() = this == AntiChess

    /**
     * The variant byte a `result/v2` payload names, or null where `result/v1` describes the game.
     *
     * Classic answers null: it is the ruleset v1 was written for, and a version nobody needs is a version the other
     * side has to support for nothing. Random and Anti-Chess answer a byte, because a referee has to know that a
     * Random start was issued and that an anti game's king is not royal.
     */
    val payloadVariant: Int? get() = when (this) {
        Classic -> null
        Random -> ChessPayload.VARIANT_RANDOM
        AntiChess -> ChessPayload.VARIANT_ANTI
    }
}

/** A move. [promotion] is set only when a pawn reaches the last rank. */
internal data class Move(
    val from: Int,
    val to: Int,
    val promotion: PieceType? = null,
    val castle: Boolean = false,
    val enPassant: Boolean = false,
)

/**
 * A board position.
 *
 * Squares are `rank * 8 + file` with **rank 0 at the top**, so the array reads the way the grid
 * draws: black's home rank is row 0, white's is row 7, file 0 is the a-file. Pieces are characters
 * (uppercase white, lowercase black, `' '` empty) because a position is copied thousands of times
 * by the search and a `CharArray.copyOf` is the cheapest faithful copy there is.
 */
internal class ChessPosition internal constructor(
    val squares: CharArray,
    val sideToMove: Side,
    /** Bitmask of the four castling rights; see the constants below. */
    val castling: Int,
    /** The square a pawn could capture onto this move, or null. */
    val enPassant: Int?,
    val halfmoveClock: Int,
    val fullmoveNumber: Int,
) {
    fun pieceAt(square: Int): Char = squares[square]

    fun copy(): ChessPosition = ChessPosition(
        squares = squares.copyOf(),
        sideToMove = sideToMove,
        castling = castling,
        enPassant = enPassant,
        halfmoveClock = halfmoveClock,
        fullmoveNumber = fullmoveNumber,
    )

    /** Pieces of [side] still on the board — the win condition in Anti-Chess. */
    fun count(side: Side): Int = squares.count { piece ->
        piece != ' ' && (piece.isUpperCase() == (side == Side.White))
    }

    /**
     * The FEN of this position: the exact six fields [fromFen] reads back.
     *
     * Rank 8 is written first, which is `rank 0` in this model, so a position that came from `fromFen` returns the
     * same string it was given. This is what a replay needs: the service verifies the game from this position, so
     * every field that changes how the game is replayed — the side to move, the castling rights, the en-passant
     * square — has to survive the round trip, not just the pieces.
     */
    fun toFen(): String = buildString(90) {
        for (rank in 0..7) {
            var empty = 0
            for (file in 0..7) {
                val piece = squares[square(file, rank)]
                if (piece == ' ') {
                    empty += 1
                    continue
                }
                if (empty > 0) {
                    append(empty)
                    empty = 0
                }
                append(piece)
            }
            if (empty > 0) append(empty)
            if (rank < 7) append('/')
        }
        append(' ').append(if (sideToMove == Side.White) 'w' else 'b')
        append(' ')
        if (castling == 0) {
            append('-')
        } else {
            if (castling and WHITE_KINGSIDE != 0) append('K')
            if (castling and WHITE_QUEENSIDE != 0) append('Q')
            if (castling and BLACK_KINGSIDE != 0) append('k')
            if (castling and BLACK_QUEENSIDE != 0) append('q')
        }
        append(' ')
        val enPassantSquare = enPassant
        if (enPassantSquare == null) {
            append('-')
        } else {
            append('a' + (enPassantSquare % 8))
            append('8' - (enPassantSquare / 8))
        }
        append(' ').append(halfmoveClock)
        append(' ').append(fullmoveNumber)
    }

    /**
     * What a repetition compares: the placement, the side to move, the castling rights and the en-passant square.
     *
     * The two clocks are dropped, because the same board reached again is the same position however much time has
     * passed, and a key that kept them would never repeat. The en-passant square is kept even where no pawn could
     * capture on it, which makes this key *stricter* than the referee's: a repetition it misses is a draw the client
     * does not claim early, and that is the only direction a client may err in.
     */
    fun repetitionKey(): String {
        val fen = toFen()
        return fen.substringBeforeLast(' ').substringBeforeLast(' ')
    }

    /** A square's colour, as the bishops' complexes: `a1` is dark, `a8` is light. */
    fun isLightSquare(square: Int): Boolean =
        (ChessPosition.fileOf(square) + ChessPosition.rankOf(square)) % 2 == 0

    companion object {
        const val WHITE_KINGSIDE = 1
        const val WHITE_QUEENSIDE = 2
        const val BLACK_KINGSIDE = 4
        const val BLACK_QUEENSIDE = 8

        /**
         * The position every game starts from unless it was shuffled.
         *
         * Not private: the screen compares a game's starting FEN against it to decide whether the payload needs to
         * carry one at all, and a standard game should not pay 60 bytes to say "the usual start".
         */
        internal const val STANDARD_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"

        internal fun square(file: Int, rank: Int): Int = rank * 8 + file

        internal fun fileOf(square: Int): Int = square % 8

        internal fun rankOf(square: Int): Int = square / 8

        fun standard(): ChessPosition = fromFen(STANDARD_FEN)

        /**
         * Classic rules, shuffled back ranks. The bishops are placed on opposite colours so neither
         * side starts crippled, and castling is disabled because the king and rooks no longer start
         * on the squares the rules require.
         */
        fun random(rng: Random): ChessPosition {
            val position = standard().copy()
            position.squares.fill(' ')
            val backRank = listOf('r', 'n', 'b', 'b', 'q', 'k', 'n', 'r')
            for (rank in intArrayOf(0, 7)) {
                val white = rank == 7
                val order = shuffledWithOppositeBishops(backRank, rng)
                order.forEachIndexed { file, piece ->
                    position.squares[square(file, rank)] = if (white) piece.uppercaseChar() else piece
                }
                val pawnRank = if (white) 6 else 1
                val pawn = if (white) 'P' else 'p'
                for (file in 0 until 8) position.squares[square(file, pawnRank)] = pawn
            }
            return ChessPosition(
                squares = position.squares,
                sideToMove = Side.White,
                castling = 0,
                enPassant = null,
                halfmoveClock = 0,
                fullmoveNumber = 1,
            )
        }

        /** A bishop's square colour follows its file parity, so opposite parities are opposite colours. */
        private fun shuffledWithOppositeBishops(pieces: List<Char>, rng: Random): List<Char> {
            repeat(64) {
                val candidate = pieces.shuffled(rng)
                val bishopFiles = candidate.withIndex().filter { it.value == 'b' }.map { it.index }
                if (bishopFiles.size == 2 && bishopFiles[0] % 2 != bishopFiles[1] % 2) return candidate
            }
            return pieces
        }

        fun fromFen(fen: String): ChessPosition {
            val parts = fen.trim().split(' ')
            val squares = CharArray(64) { ' ' }
            parts[0].split('/').forEachIndexed { rank, row ->
                var file = 0
                for (character in row) {
                    if (character.isDigit()) {
                        file += character.digitToInt()
                    } else {
                        squares[square(file, rank)] = character
                        file += 1
                    }
                }
            }
            val rights = parts.getOrNull(2).orEmpty()
            var castling = 0
            if (rights.contains('K')) castling = castling or WHITE_KINGSIDE
            if (rights.contains('Q')) castling = castling or WHITE_QUEENSIDE
            if (rights.contains('k')) castling = castling or BLACK_KINGSIDE
            if (rights.contains('q')) castling = castling or BLACK_QUEENSIDE
            val enPassant = parts.getOrNull(3)
                ?.takeIf { it.length == 2 && it != "-" }
                ?.let { square(it[0] - 'a', 8 - it[1].digitToInt()) }
            return ChessPosition(
                squares = squares,
                sideToMove = if (parts.getOrNull(1) == "b") Side.Black else Side.White,
                castling = castling,
                enPassant = enPassant,
                halfmoveClock = parts.getOrNull(4)?.toIntOrNull() ?: 0,
                fullmoveNumber = parts.getOrNull(5)?.toIntOrNull() ?: 1,
            )
        }
    }
}

/**
 * Why a game ended, in the words of the ruleset that ended it.
 *
 * A mate is a thing only a royal king can suffer; in Anti-Chess the two ways to win are losing every piece and
 * being unable to move, and the screen that called all three "mated" would be describing a different game.
 */
internal enum class WinReason {
    /** Classic and Random: the side to move has no legal move and is in check. */
    Checkmate,

    /** Anti-Chess: the winner has no pieces left. */
    AllPiecesLost,

    /** Anti-Chess: the winner had no legal move, so a stalemate is a win rather than a draw. */
    NoLegalMove,

    /** The player resigned; the service recorded it. */
    Resignation,
}

/** What the game is, after a move. */
internal sealed interface ChessOutcome {
    data object Ongoing : ChessOutcome

    data class Win(val side: Side, val reason: WinReason = WinReason.Checkmate) : ChessOutcome

    data object Draw : ChessOutcome
}

/**
 * Rules and move generation.
 *
 * Everything is a pure function of a [ChessPosition]: screens own "the current position" and the
 * search owns thousands of copies, so nothing here mutates shared state.
 */
internal object ChessRules {

    private val KNIGHT_STEPS = listOf(-2 to -1, -2 to 1, -1 to -2, -1 to 2, 1 to -2, 1 to 2, 2 to -1, 2 to 1)
    private val KING_STEPS = listOf(-1 to -1, -1 to 0, -1 to 1, 0 to -1, 0 to 1, 1 to -1, 1 to 0, 1 to 1)
    private val BISHOP_DIRS = listOf(-1 to -1, -1 to 1, 1 to -1, 1 to 1)
    private val ROOK_DIRS = listOf(-1 to 0, 1 to 0, 0 to -1, 0 to 1)
    private val QUEEN_DIRS = BISHOP_DIRS + ROOK_DIRS

    fun legalMoves(position: ChessPosition, mode: ChessMode): List<Move> {
        val pseudo = pseudoLegalMoves(position, mode)
        val legal = if (mode.kingIsRoyal) {
            pseudo.filter { move -> !leavesKingInCheck(position, move) }
        } else {
            pseudo
        }
        // A capture that exists must be played. Forced captures narrow the list rather than flagging
        // the move as illegal, so the player (and the search) only ever see the moves they may play.
        if (mode.capturesAreCompulsory) {
            val captures = legal.filter { isCapture(position, it) }
            if (captures.isNotEmpty()) return captures
        }
        return legal
    }

    fun isCapture(position: ChessPosition, move: Move): Boolean =
        move.enPassant || position.pieceAt(move.to) != ' '

    fun apply(position: ChessPosition, move: Move): ChessPosition {
        val next = position.copy()
        val piece = next.squares[move.from]
        val movingSide = position.sideToMove
        val white = movingSide == Side.White

        next.squares[move.to] = when (move.promotion) {
            null -> piece
            else -> {
                val promoted = when (move.promotion) {
                    PieceType.Rook -> 'r'
                    PieceType.Bishop -> 'b'
                    PieceType.Knight -> 'n'
                    // A king, not a queen: in Anti-Chess the promotion is legal and it has to be the piece that was
                    // paid for — a pawn spent to gain a king must not arrive as the strongest piece instead.
                    PieceType.King -> 'k'
                    PieceType.Queen, PieceType.Pawn -> 'q'
                }
                if (white) promoted.uppercaseChar() else promoted
            }
        }
        next.squares[move.from] = ' '

        if (move.enPassant) {
            // The captured pawn sits beside the destination square, not on it.
            next.squares[move.to + if (white) 8 else -8] = ' '
        }
        if (move.castle) {
            val rank = ChessPosition.rankOf(move.from)
            val kingside = ChessPosition.fileOf(move.to) == 6
            val rookFrom = ChessPosition.square(if (kingside) 7 else 0, rank)
            val rookTo = ChessPosition.square(if (kingside) 5 else 3, rank)
            next.squares[rookTo] = next.squares[rookFrom]
            next.squares[rookFrom] = ' '
        }

        val touchedWhiteKing = move.from == 60 || move.to == 60
        val touchedBlackKing = move.from == 4 || move.to == 4
        val touchedWhiteRookKingside = move.from == 63 || move.to == 63
        val touchedWhiteRookQueenside = move.from == 56 || move.to == 56
        val touchedBlackRookKingside = move.from == 7 || move.to == 7
        val touchedBlackRookQueenside = move.from == 0 || move.to == 0
        var rights = next.castling
        if (touchedWhiteKing || touchedWhiteRookKingside) rights = rights and ChessPosition.WHITE_KINGSIDE.inv()
        if (touchedWhiteKing || touchedWhiteRookQueenside) rights = rights and ChessPosition.WHITE_QUEENSIDE.inv()
        if (touchedBlackKing || touchedBlackRookKingside) rights = rights and ChessPosition.BLACK_KINGSIDE.inv()
        if (touchedBlackKing || touchedBlackRookQueenside) rights = rights and ChessPosition.BLACK_QUEENSIDE.inv()

        val movedTwoRanks = piece.lowercaseChar() == 'p' &&
            kotlin.math.abs(ChessPosition.rankOf(move.to) - ChessPosition.rankOf(move.from)) == 2

        return ChessPosition(
            squares = next.squares,
            sideToMove = movingSide.opponent(),
            castling = rights,
            enPassant = if (movedTwoRanks) (move.from + move.to) / 2 else null,
            halfmoveClock = if (isCapture(position, move) || piece.lowercaseChar() == 'p') 0 else position.halfmoveClock + 1,
            fullmoveNumber = if (movingSide == Side.Black) position.fullmoveNumber + 1 else position.fullmoveNumber,
        )
    }

    fun isInCheck(position: ChessPosition, side: Side): Boolean {
        val kingSquare = position.squares.indexOfFirst { it == if (side == Side.White) 'K' else 'k' }
        if (kingSquare < 0) return false
        return isAttackedBy(position, kingSquare, side.opponent())
    }

    private fun leavesKingInCheck(position: ChessPosition, move: Move): Boolean =
        isInCheck(apply(position, move), position.sideToMove)

    /** Whether [square] is attacked by any piece of [by]. Serves both check and castling safety. */
    fun isAttackedBy(position: ChessPosition, square: Int, by: Side): Boolean {
        for (from in 0 until 64) {
            val piece = position.pieceAt(from)
            if (piece == ' ') continue
            if ((piece.isUpperCase()) != (by == Side.White)) continue
            if (attacks(position, from, piece, square)) return true
        }
        return false
    }

    private fun attacks(position: ChessPosition, from: Int, piece: Char, to: Int): Boolean {
        val fileDelta = ChessPosition.fileOf(to) - ChessPosition.fileOf(from)
        val rankDelta = ChessPosition.rankOf(to) - ChessPosition.rankOf(from)
        return when (piece.lowercaseChar()) {
            'p' -> rankDelta == (if (piece.isUpperCase()) -1 else 1) && kotlin.math.abs(fileDelta) == 1
            'n' -> (kotlin.math.abs(fileDelta) to kotlin.math.abs(rankDelta)) in setOf(1 to 2, 2 to 1)
            'b' -> kotlin.math.abs(fileDelta) == kotlin.math.abs(rankDelta) && pathIsClear(position, from, to)
            'r' -> (fileDelta == 0 || rankDelta == 0) && pathIsClear(position, from, to)
            'q' -> (fileDelta == 0 || rankDelta == 0 || kotlin.math.abs(fileDelta) == kotlin.math.abs(rankDelta)) &&
                pathIsClear(position, from, to)
            'k' -> kotlin.math.abs(fileDelta) <= 1 && kotlin.math.abs(rankDelta) <= 1
            else -> false
        }
    }

    private fun pathIsClear(position: ChessPosition, from: Int, to: Int): Boolean {
        val fileStep = (ChessPosition.fileOf(to) - ChessPosition.fileOf(from)).compareTo(0)
        val rankStep = (ChessPosition.rankOf(to) - ChessPosition.rankOf(from)).compareTo(0)
        var file = ChessPosition.fileOf(from) + fileStep
        var rank = ChessPosition.rankOf(from) + rankStep
        while (file != ChessPosition.fileOf(to) || rank != ChessPosition.rankOf(to)) {
            if (position.pieceAt(ChessPosition.square(file, rank)) != ' ') return false
            file += fileStep
            rank += rankStep
        }
        return true
    }

    fun pseudoLegalMoves(position: ChessPosition, mode: ChessMode): List<Move> {
        val moves = mutableListOf<Move>()
        val side = position.sideToMove
        for (from in 0 until 64) {
            val piece = position.pieceAt(from)
            if (piece == ' ') continue
            if ((piece.isUpperCase()) != (side == Side.White)) continue
            val white = side == Side.White
            when (piece.lowercaseChar()) {
                'p' -> pawnMoves(position, from, white, mode, moves)
                'n' -> steps(position, from, white, KNIGHT_STEPS, moves)
                'b' -> slides(position, from, white, BISHOP_DIRS, moves)
                'r' -> slides(position, from, white, ROOK_DIRS, moves)
                'q' -> slides(position, from, white, QUEEN_DIRS, moves)
                'k' -> {
                    steps(position, from, white, KING_STEPS, moves)
                    if (mode.kingIsRoyal) castlingMoves(position, from, white, moves)
                }
            }
        }
        return moves
    }

    private fun steps(
        position: ChessPosition,
        from: Int,
        white: Boolean,
        steps: List<Pair<Int, Int>>,
        moves: MutableList<Move>,
    ) {
        val fromFile = ChessPosition.fileOf(from)
        val fromRank = ChessPosition.rankOf(from)
        for ((fileStep, rankStep) in steps) {
            val file = fromFile + fileStep
            val rank = fromRank + rankStep
            if (file !in 0..7 || rank !in 0..7) continue
            val target = ChessPosition.square(file, rank)
            val occupant = position.pieceAt(target)
            if (occupant != ' ' && occupant.isUpperCase() == white) continue
            moves.add(Move(from, target))
        }
    }

    private fun slides(
        position: ChessPosition,
        from: Int,
        white: Boolean,
        directions: List<Pair<Int, Int>>,
        moves: MutableList<Move>,
    ) {
        val fromFile = ChessPosition.fileOf(from)
        val fromRank = ChessPosition.rankOf(from)
        for ((fileStep, rankStep) in directions) {
            var file = fromFile + fileStep
            var rank = fromRank + rankStep
            while (file in 0..7 && rank in 0..7) {
                val target = ChessPosition.square(file, rank)
                val occupant = position.pieceAt(target)
                if (occupant == ' ') {
                    moves.add(Move(from, target))
                } else {
                    if (occupant.isUpperCase() != white) moves.add(Move(from, target))
                    break
                }
                file += fileStep
                rank += rankStep
            }
        }
    }

    private fun pawnMoves(
        position: ChessPosition,
        from: Int,
        white: Boolean,
        mode: ChessMode,
        moves: MutableList<Move>,
    ) {
        val forward = if (white) -1 else 1
        val file = ChessPosition.fileOf(from)
        val rank = ChessPosition.rankOf(from)
        val nextRank = rank + forward
        if (nextRank !in 0..7) return

        if (position.pieceAt(ChessPosition.square(file, nextRank)) == ' ') {
            addPawnMove(from, ChessPosition.square(file, nextRank), white, mode, moves)
            val startRank = if (white) 6 else 1
            val doubleRank = rank + forward * 2
            if (rank == startRank && position.pieceAt(ChessPosition.square(file, doubleRank)) == ' ') {
                moves.add(Move(from, ChessPosition.square(file, doubleRank)))
            }
        }
        for (fileStep in intArrayOf(-1, 1)) {
            val targetFile = file + fileStep
            if (targetFile !in 0..7) continue
            val target = ChessPosition.square(targetFile, nextRank)
            val occupant = position.pieceAt(target)
            if (occupant != ' ' && occupant.isUpperCase() != white) {
                addPawnMove(from, target, white, mode, moves)
            } else if (occupant == ' ' && target == position.enPassant) {
                moves.add(Move(from, target, enPassant = true))
            }
        }
    }

    private fun addPawnMove(
        from: Int,
        to: Int,
        white: Boolean,
        mode: ChessMode,
        moves: MutableList<Move>,
    ) {
        val promotes = ChessPosition.rankOf(to) == if (white) 0 else 7
        if (!promotes) {
            moves.add(Move(from, to))
            return
        }
        // Landing on the last rank must promote, and the pieces on offer are the ruleset's: Anti-Chess alone lets a
        // pawn become a king (B1.6), because there a king is not royal and a side may hold two.
        promotionTypes(mode).forEach { moves.add(Move(from, to, promotion = it)) }
    }

    /** The pieces a pawn may become in [mode], in the order the chooser shows them. */
    fun promotionTypes(mode: ChessMode): List<PieceType> =
        if (mode.allowsKingPromotion) {
            listOf(PieceType.Queen, PieceType.Rook, PieceType.Bishop, PieceType.Knight, PieceType.King)
        } else {
            listOf(PieceType.Queen, PieceType.Rook, PieceType.Bishop, PieceType.Knight)
        }

    private fun castlingMoves(position: ChessPosition, from: Int, white: Boolean, moves: MutableList<Move>) {
        val rank = if (white) 7 else 0
        if (from != ChessPosition.square(4, rank)) return
        val kingside = if (white) ChessPosition.WHITE_KINGSIDE else ChessPosition.BLACK_KINGSIDE
        val queenside = if (white) ChessPosition.WHITE_QUEENSIDE else ChessPosition.BLACK_QUEENSIDE
        val king = if (white) 'K' else 'k'
        val rook = if (white) 'R' else 'r'
        val enemy = if (white) Side.Black else Side.White

        if (position.castling and kingside != 0 &&
            position.pieceAt(ChessPosition.square(5, rank)) == ' ' &&
            position.pieceAt(ChessPosition.square(6, rank)) == ' ' &&
            position.pieceAt(ChessPosition.square(7, rank)) == rook &&
            position.pieceAt(from) == king &&
            !isAttackedBy(position, from, enemy) &&
            !isAttackedBy(position, ChessPosition.square(5, rank), enemy) &&
            !isAttackedBy(position, ChessPosition.square(6, rank), enemy)
        ) {
            moves.add(Move(from, ChessPosition.square(6, rank), castle = true))
        }
        if (position.castling and queenside != 0 &&
            position.pieceAt(ChessPosition.square(3, rank)) == ' ' &&
            position.pieceAt(ChessPosition.square(2, rank)) == ' ' &&
            position.pieceAt(ChessPosition.square(1, rank)) == ' ' &&
            position.pieceAt(ChessPosition.square(0, rank)) == rook &&
            position.pieceAt(from) == king &&
            !isAttackedBy(position, from, enemy) &&
            !isAttackedBy(position, ChessPosition.square(3, rank), enemy) &&
            !isAttackedBy(position, ChessPosition.square(2, rank), enemy)
        ) {
            moves.add(Move(from, ChessPosition.square(2, rank), castle = true))
        }
    }

    /**
     * What the game is after this position, in the order the referee reads it.
     *
     * [repetitions] is how many times the position on the board has now occurred, this occurrence included; 1 means
     * "once", which is what a caller with no history passes. The screen counts them from the positions it has played
     * through, so the two agree about what a repetition is.
     *
     * Classic and Random follow `result/v1` §4: mate and stalemate first, then material, then the repetition ladder
     * (fivefold, seventy-five moves) and the ordinary one (threefold, fifty moves).
     *
     * Anti-Chess follows `result/v2` §5.3, and its order is the interesting part: a finished game outranks a clock,
     * and a stalemate is a **win** here, so the clock may never be consulted before it. There is no fivefold and no
     * seventy-five-move rule — the ladder is three and a hundred — and a position is called dead only when §5.4
     * proves it.
     */
    fun outcome(position: ChessPosition, mode: ChessMode, repetitions: Int = 1): ChessOutcome =
        if (mode.kingIsRoyal) classicOutcome(position, repetitions) else antiOutcome(position, repetitions)

    private fun classicOutcome(position: ChessPosition, repetitions: Int): ChessOutcome {
        val moves = legalMoves(position, ChessMode.Classic)
        if (moves.isEmpty()) {
            return if (isInCheck(position, position.sideToMove)) {
                ChessOutcome.Win(position.sideToMove.opponent(), WinReason.Checkmate)
            } else {
                ChessOutcome.Draw
            }
        }
        if (isInsufficientMaterial(position)) return ChessOutcome.Draw
        if (repetitions >= 5) return ChessOutcome.Draw
        if (position.halfmoveClock >= 150) return ChessOutcome.Draw
        if (repetitions >= 3) return ChessOutcome.Draw
        if (position.halfmoveClock >= 100) return ChessOutcome.Draw
        return ChessOutcome.Ongoing
    }

    /**
     * Anti-Chess, in §5.3 order: pieces, then the stalemate, then the draws, then nothing.
     *
     * Counting pieces decides nothing here (§5.2): king against king is a win, because with kings two squares apart
     * the side to move steps into contact, the opponent must capture, and capturing the last enemy piece loses. That
     * is why the old "one piece each is a draw" shortcut is gone rather than tuned.
     */
    private fun antiOutcome(position: ChessPosition, repetitions: Int): ChessOutcome {
        val whitePieces = position.count(Side.White)
        val blackPieces = position.count(Side.Black)
        if (whitePieces == 0) return ChessOutcome.Win(Side.White, WinReason.AllPiecesLost)
        if (blackPieces == 0) return ChessOutcome.Win(Side.Black, WinReason.AllPiecesLost)
        if (legalMoves(position, ChessMode.AntiChess).isEmpty()) {
            return ChessOutcome.Win(position.sideToMove, WinReason.NoLegalMove)
        }
        if (repetitions >= 3) return ChessOutcome.Draw
        if (position.halfmoveClock >= 100) return ChessOutcome.Draw
        if (isProvablyDeadAnti(position)) return ChessOutcome.Draw
        return ChessOutcome.Ongoing
    }

    /**
     * §5.4's predicate, and only it: exactly two pieces, one bishop each, on opposite complexes.
     *
     * Sound and deliberately incomplete. With two or more bishops on one side, its own pieces can block its
     * diagonals, and a self-blocked cluster is a stalemate — which wins. Calling that dead would be a draw declared
     * in a won position, so anything wider than this exact shape falls to repetition or the hundred-ply rule.
     */
    fun isProvablyDeadAnti(position: ChessPosition): Boolean {
        val squares = IntArray(2)
        var seen = 0
        for (square in 0 until 64) {
            val piece = position.pieceAt(square)
            if (piece == ' ') continue
            if (piece.lowercaseChar() != 'b') return false
            if (seen == 2) return false
            squares[seen] = square
            seen += 1
        }
        if (seen != 2) return false
        return position.isLightSquare(squares[0]) != position.isLightSquare(squares[1])
    }

    /**
     * `result/v1`'s material rule: a position nobody can mate from.
     *
     * The three cases that are certain — bare kings, a lone minor, and opposite sides' bishops on one colour — and
     * nothing wider. A wider test would need a proof, and this one only ever stops a game, so it claims the minimum.
     */
    fun isInsufficientMaterial(position: ChessPosition): Boolean {
        var whiteMinors = 0
        var blackMinors = 0
        var bishopSquares = mutableListOf<Int>()
        for (square in 0 until 64) {
            val piece = position.pieceAt(square)
            if (piece == ' ') continue
            when (piece.lowercaseChar()) {
                'p', 'r', 'q' -> return false
                'b' -> {
                    bishopSquares.add(square)
                    if (piece.isUpperCase()) whiteMinors += 1 else blackMinors += 1
                }
                else -> if (piece.isUpperCase()) whiteMinors += 1 else blackMinors += 1
            }
        }
        if (whiteMinors + blackMinors <= 1) return true
        if (whiteMinors == 1 && blackMinors == 1 && bishopSquares.size == 2) {
            return position.isLightSquare(bishopSquares[0]) == position.isLightSquare(bishopSquares[1])
        }
        return false
    }

    /** Whether a capture is available, and the ruleset is one that makes it compulsory. */
    fun captureIsCompulsory(position: ChessPosition, mode: ChessMode): Boolean =
        captureIsCompulsory(position, legalMoves(position, mode), mode)

    /**
     * The same question, asked of a move list the caller already has.
     *
     * The screen generates the legal moves for the board on every frame; asking this of that list rather than of a
     * second generation is the difference between one enumeration per frame and two, on a phone.
     */
    fun captureIsCompulsory(position: ChessPosition, moves: List<Move>, mode: ChessMode): Boolean {
        if (!mode.capturesAreCompulsory) return false
        return moves.isNotEmpty() && moves.all { isCapture(position, it) }
    }
}
