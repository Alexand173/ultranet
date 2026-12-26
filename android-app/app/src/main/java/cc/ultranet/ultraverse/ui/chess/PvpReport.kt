package cc.ultranet.ultraverse.ui.chess

import cc.ultranet.ultraverse.data.UltraNetGamesApi

/**
 * What the board offers when the referee has finished a game that nobody has settled.
 *
 * The decision is a pure function rather than three `if`s inside the composable, because it is the part that can be
 * wrong in a way nobody sees: a button that appears too early reports a game that is still running, and one that never
 * appears leaves a finished match unsettled and a stake stuck.
 *
 * Three facts decide it, and all three come from the service:
 *
 * * `verified` — a transcript the referee has not confirmed has no outcome to report;
 * * `finished` — a game still running has nothing to claim;
 * * `matchState == "playing"` — a game that has begun and is not settled. Anyone who already reported it moved the
 *   match on, and a report for any other state is a refusal waiting to happen.
 */
internal data class PvpReportOffer(
    /** What the button says, which is the outcome rather than the action: the outcome is not the player's choice. */
    val label: String,
    /** The `claimed` byte the report carries: this side's honest word about a game the referee decides. */
    val claim: Int,
    /** What reporting does, in one line, so the player knows a transfer is involved. */
    val detail: String,
)

/** The offer for [report] seen from [myColour], or null when there is nothing to report. */
internal fun pvpReportOffer(report: UltraNetGamesApi.MovesReport?, myColour: String): PvpReportOffer? {
    if (report == null || !report.verified || !report.finished) return null
    if (report.matchState != "playing") return null
    return when (ChessPayload.claimFor(report.winner, myColour)) {
        ChessPayload.CLAIM_WIN -> PvpReportOffer(
            label = "Report: you won",
            claim = ChessPayload.CLAIM_WIN,
            detail = "The game is over. Reporting it settles the match and charges the opponent's stake.",
        )
        ChessPayload.CLAIM_LOSS -> PvpReportOffer(
            label = "Report: you lost",
            claim = ChessPayload.CLAIM_LOSS,
            detail = "The game is over. Reporting it settles the match and charges your stake.",
        )
        ChessPayload.CLAIM_DRAW -> PvpReportOffer(
            label = "Report: draw",
            claim = ChessPayload.CLAIM_DRAW,
            // A draw charges nobody, and this line does not promise what happens to the reservations beyond that.
            detail = "The game is over. Reporting it settles the match for both players.",
        )
        // A finished game whose outcome is neither of the three: there is no claim this app can write, so it
        // offers nothing rather than a claim it cannot stand behind.
        else -> null
    }
}
