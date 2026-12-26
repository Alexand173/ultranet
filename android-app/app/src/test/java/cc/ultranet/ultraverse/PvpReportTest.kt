package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.ChessPayload
import cc.ultranet.ultraverse.ui.chess.PvpBoardTarget
import cc.ultranet.ultraverse.ui.chess.pvpReportOffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * When the board may offer to report a finished game, and what it claims when it does.
 *
 * This is the decision that is invisible until it is wrong: a button that appears before the referee has finished
 * reports a game that is still running, and a button that never appears leaves a decided match unsettled and a stake
 * reserved. Everything here is a fact the service sends, so the tests are about the reading of those facts.
 */
class PvpReportTest {

    private val white = "1".repeat(64)
    private val black = "2".repeat(64)

    private fun report(
        outcome: String? = "white_wins",
        verified: Boolean = true,
        matchState: String = "playing",
        plies: Int = 7,
    ) = UltraNetGamesApi.MovesReport(
        matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
        plies = plies,
        matchState = matchState,
        moves = List(plies) { "e2e4" },
        verified = verified,
        outcome = outcome,
    )

    @Test
    fun the_winner_is_offered_a_win() {
        val offer = pvpReportOffer(report(), "white")
        assertNotNull("a finished, verified, unsettled game is reportable", offer)
        assertEquals("Report: you won", offer!!.label)
        assertEquals(ChessPayload.CLAIM_WIN, offer.claim)
    }

    @Test
    fun the_loser_is_offered_a_loss_rather_than_refused_a_button() {
        // The loser can report too: the referee decides the outcome, and claiming a loss is the truthful claim.
        val offer = pvpReportOffer(report(), "black")
        assertNotNull("a loser with a finished game still has a match to settle", offer)
        assertEquals("Report: you lost", offer!!.label)
        assertEquals(ChessPayload.CLAIM_LOSS, offer.claim)
    }

    @Test
    fun a_draw_is_offered_to_both_sides_as_a_draw() {
        assertEquals(ChessPayload.CLAIM_DRAW, pvpReportOffer(report(outcome = "draw"), "white")!!.claim)
        assertEquals(ChessPayload.CLAIM_DRAW, pvpReportOffer(report(outcome = "draw"), "black")!!.claim)
        assertEquals("Report: draw", pvpReportOffer(report(outcome = "draw"), "black")!!.label)
    }

    @Test
    fun a_game_that_is_still_running_is_not_reportable() {
        assertNull(
            "no outcome, nothing to report",
            pvpReportOffer(report(outcome = "ongoing"), "white"),
        )
        assertNull(pvpReportOffer(report(outcome = null), "white"))
    }

    @Test
    fun an_unverified_transcript_has_no_outcome_to_report() {
        // `verified: false` means the referee has not confirmed the game; its outcome is not a fact to report.
        assertNull(pvpReportOffer(report(verified = false), "white"))
        assertNull(pvpReportOffer(report(verified = false, outcome = null), "white"))
    }

    @Test
    fun a_match_somebody_already_reported_is_not_offered_again() {
        assertNull(pvpReportOffer(report(matchState = "settled"), "white"))
        // An expired match is not a game to report either: the service has already dealt with it.
        assertNull(pvpReportOffer(report(matchState = "expired"), "white"))
    }

    @Test
    fun nothing_is_offered_before_the_first_read() {
        assertNull(pvpReportOffer(null, "white"))
    }

    @Test
    fun the_board_target_names_the_opponent_from_the_match_row() {
        val match = UltraNetGamesApi.MatchReport(
            matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            state = "playing",
            digest = "0".repeat(64),
            signer = white,
            white = white,
            black = black,
        )
        assertEquals(PvpBoardTarget(match.matchId, "white", black), PvpBoardTarget.of(match, white))
        assertEquals(PvpBoardTarget(match.matchId, "black", white), PvpBoardTarget.of(match, black))
        assertNull("a stranger is not a player", PvpBoardTarget.of(match, "3".repeat(64)))
        assertNull("a locked wallet has no colour", PvpBoardTarget.of(match, null))
    }

    @Test
    fun a_match_whose_players_cannot_be_read_is_not_opened() {
        // An answer from a service that does not record the players: there is no opponent an event could name.
        val blind = UltraNetGamesApi.MatchReport(
            matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            state = "playing",
            digest = "0".repeat(64),
            signer = white,
        )
        assertNull(PvpBoardTarget.of(blind, blind.signer))
    }
}
