package cc.ultranet.ultraverse.ui.chess

import androidx.annotation.DrawableRes
import cc.ultranet.ultraverse.R

/**
 * The twelve pieces, as artwork.
 *
 * The board used to draw a Unicode chess glyph — `♞`, `♜`. A glyph is a font, so its weight, its curves and its side
 * bearings belong to whichever font the device resolved: the same position looked different on every phone, at a
 * different size, and never matched the interface around it. A piece is a shape, and a shape should not depend on the
 * reader's font settings.
 *
 * These are Colin M.L. Burnett's standard Staunton set — the same twelve silhouettes the website draws
 * (`website/src/components/games/play/ChessPieces.tsx`), converted from the upstream SVG by
 * `scripts/chess-pieces-to-vectordrawable.py`, with the licence recorded in `CHESS-PIECES-NOTICE.md`.
 *
 * Colour is the side and nothing else: each drawable is painted in the website's four tokens — `#FFFDF7` and
 * `#09121A` for a white piece, `#050B11` and `#F2F3F4` for a black one — so a piece is bone or ink on any square,
 * exactly as it is in the browser. Those values are written into the file rather than referenced as `@color/…`
 * because this module's `minSdk` is 23 and Gradle rasterises vectors that use `fillType="evenOdd"` for older
 * platforms, which cannot resolve a resource reference. `ChessPieceArtTest` is what keeps the four honest.
 *
 * The plate's two tones are `UltraVerseColors.boardLight` / `boardDark`. They are the website's plate for a reason:
 * the one piece upstream gives no contour — the dark pawn — is invisible against a board darker than its own ink.
 */

/**
 * How much of a square a piece covers.
 *
 * The website scales its `<svg>` to 94% inside a centred square; the same figure here keeps the two boards at the
 * same proportion, which is what makes the pieces the same size relative to the plate on a phone and on a laptop.
 */
internal const val PIECE_INSET = 0.94f

/**
 * A quiet destination's disc and a capture's ring, as fractions of a square.
 *
 * Shared with the website's marks: the disc is 22% and the ring 88% of a square there, and a ring drawn wider than
 * this would peek out from behind a piece's silhouette in a way the web board's does not.
 */
internal const val DESTINATION_DISC = 0.22f
internal const val CAPTURE_RING = 0.88f

/**
 * The artwork for a piece, by the character the rules module uses: uppercase is white, lowercase is black.
 *
 * `null` for anything that is not a piece — a caller that has an empty square to draw should not be drawing at all,
 * and an invented fallback would put a white pawn on a square that holds nothing.
 */
@DrawableRes
internal fun pieceArt(piece: Char): Int? = when (piece) {
    'K' -> R.drawable.chess_piece_lk
    'Q' -> R.drawable.chess_piece_lq
    'R' -> R.drawable.chess_piece_lr
    'B' -> R.drawable.chess_piece_lb
    'N' -> R.drawable.chess_piece_ln
    'P' -> R.drawable.chess_piece_lp
    'k' -> R.drawable.chess_piece_dk
    'q' -> R.drawable.chess_piece_dq
    'r' -> R.drawable.chess_piece_dr
    'b' -> R.drawable.chess_piece_db
    'n' -> R.drawable.chess_piece_dn
    'p' -> R.drawable.chess_piece_dp
    else -> null
}
