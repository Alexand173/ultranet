package cc.ultranet.ultraverse.ui.games

import cc.ultranet.ultraverse.ui.chess.ChessOutcome
import cc.ultranet.ultraverse.ui.chess.ChessPosition
import cc.ultranet.ultraverse.ui.chess.Side

/**
 * The three "may this control do anything" questions the play screens ask, as pure functions.
 *
 * They live outside the composables for the same reason `ChessAi.shouldReply` does: a gate that can only be checked
 * by tapping a phone is a gate that is checked rarely. Each one is a defect that was found in an audit and would come
 * back silently if it were only a condition inside a `when`.
 */
internal object PlayGates {

    /**
     * Whether the board takes a move.
     *
     * `resigning` is the fix: a resignation is a signed statement about a specific position, and the board used to
     * stay live while that statement was in flight. Any ply made during the round trip was in the snapshot the player
     * was looking at but not in the one that was signed, so the two disagreed the moment the resign landed.
     */
    fun chessBoardEnabled(
        outcome: ChessOutcome,
        thinking: Boolean,
        sideToMove: Side,
        resigning: Boolean,
    ): Boolean = outcome == ChessOutcome.Ongoing && !thinking && !resigning && sideToMove == Side.White

    /**
     * Whether "New game" may start another one.
     *
     * A Random start is a request, and two of them in flight can arrive in either order — the second would overwrite
     * the board the first had just reset to.
     */
    fun newGameEnabled(requestingStart: Boolean): Boolean = !requestingStart

    /**
     * The key a Grid day is re-loaded on: the wallet it belongs to.
     *
     * Keyed on the address rather than on `Unit`, because an address that arrives after the screen opened (a wallet
     * unlocked from the bar above) is a different set of boards — the practice set the screen started with is not the
     * player's day, and showing it as if it were is the mistake this prevents.
     */
    fun gridReloadKey(walletAddress: String?): String = walletAddress?.trim()?.lowercase().orEmpty()

    /**
     * The board a transcript may be drawn from, or null.
     *
     * A PvP transcript the service has not verified is not a game state — `GamesApi` says a refused transcript must
     * be treated as no state at all. Drawing it anyway offers moves against a position nobody has agreed to, and the
     * player would be told they are mated on a board the referee never accepted.
     */
    fun boardFromTranscript(verified: Boolean, position: ChessPosition?): ChessPosition? =
        if (verified) position else null
}
