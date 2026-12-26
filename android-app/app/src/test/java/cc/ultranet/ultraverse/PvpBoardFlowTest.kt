package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.PvpBoardFlow
import cc.ultranet.ultraverse.ui.chess.pvpWallet
import cc.ultranet.ultraverse.ui.chess.PvpBoardOutcome
import cc.ultranet.ultraverse.ui.chess.PvpPlyOutcome
import cc.ultranet.ultraverse.ui.chess.PvpTranscriptOutcome
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.SignedGameMessage
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The board's half of a PvP match: what it sends, what it refuses before a key is touched, and what it does with an
 * answer that never arrived.
 *
 * The native library cannot load here, so `sign` is a stub — but the *preimage* it is handed is the whole of what a
 * signature would cover, and that is asserted against `GameEventSigner` itself. The point of every test is one of
 * three things: a turn that is not this wallet's costs no signature, a lost answer resends the same bytes, and an
 * unverified transcript is never treated as a board.
 */
class PvpBoardFlowTest {

    private val me = "1".repeat(64)
    private val opponent = "2".repeat(64)
    private val code = "a1b2c3d4e5f60718"
    private val now = 1_798_000_000L

    private class Recorder {
        var match: UltraNetGamesApi.MatchReport = match(state = "playing")
        var moves: UltraNetGamesApi.MovesReport = verified(plies = 0, moves = emptyList(), turn = "white")
        var startAnswer: GamesResult<UltraNetGamesApi.MatchReport>? = null
        var moveAnswer: GamesResult<UltraNetGamesApi.MoveReport>? = null
        var preimages = mutableListOf<ByteArray>()
        var starts = mutableListOf<List<Any>>()
        var movesSent = mutableListOf<List<Any>>()

        companion object {
            fun match(state: String) = UltraNetGamesApi.MatchReport(
                matchId = "a1b2c3d4e5f60718",
                state = state,
                digest = "dd".repeat(32),
                signer = "1".repeat(64),
                white = "1".repeat(64),
                black = "2".repeat(64),
                whiteStake = "held",
                blackStake = "held",
            )

            fun verified(plies: Int, moves: List<String>, turn: String) = UltraNetGamesApi.MovesReport(
                matchId = "a1b2c3d4e5f60718",
                plies = plies,
                matchState = "playing",
                moves = moves,
                verified = true,
                turn = turn,
                outcome = "ongoing",
                transcriptDigest = "ee".repeat(32),
            )
        }
    }

    private fun flow(recorder: Recorder, wallet: String? = me, signable: Boolean = true): PvpBoardFlow =
        PvpBoardFlow(
            read = { _, _ -> GamesResult.Ok(recorder.moves) },
            startRequest = { _, _, _, nonce, timestamp, publicKey, signature ->
                recorder.starts += listOf(nonce, timestamp, publicKey, signature)
                recorder.startAnswer ?: GamesResult.Ok(recorder.match)
            },
            moveRequest = { _, _, _, ply, move, nonce, timestamp, publicKey, signature ->
                recorder.movesSent += listOf(ply, move, nonce, timestamp, publicKey, signature)
                recorder.moveAnswer
                    ?: GamesResult.Ok(
                        UltraNetGamesApi.MoveReport(code, ply, "1".repeat(64), ply),
                    )
            },
            wallet = pvpWallet { preimage ->
                // A locked wallet produces nothing: no proof, and none of the bytes that were meant for it. The
                // address inside the proof is the one this fake key hashes to, never a string beside it.
                val signer = wallet
                if (signable && signer != null) {
                    recorder.preimages += preimage
                    SignedGameMessage(signer, "ab".repeat(16), "cd".repeat(16))
                } else {
                    null
                }
            },
            newNonce = { "f${recorder.preimages.size}0".padEnd(16, '0') },
            now = { now },
        )

    // --- beginning the match ------------------------------------------------------------------------

    @Test
    fun beginningItSignsThePinnedStartMessage() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder).begin(code)

        assertTrue("$outcome", outcome is PvpBoardOutcome.Playing)
        // The bytes signed are the bytes of the message that was sent: same nonce, same timestamp, same everything.
        val sent = recorder.starts.single()
        assertEquals(
            "the bytes signed are the service's start message",
            GameEventSigner.startPreimage(CHESS_REGISTRY_ID, 3, code, sent[0] as String, sent[1] as Long).toList(),
            recorder.preimages.single().toList(),
        )
    }

    /**
     * Both phones press the same button, and the service answers `playing` to both. That is why there is no
     * "already begun" outcome: the client cannot tell the two apart, and pretending to would be inventing state.
     */
    @Test
    fun beginningTwiceIsTheSameAnswerAndCostsOneSignatureEach() = runBlocking {
        val recorder = Recorder()
        val flow = flow(recorder)
        assertTrue(flow.begin(code) is PvpBoardOutcome.Playing)
        assertTrue(flow.begin(code) is PvpBoardOutcome.Playing)
        assertEquals("two presses, two signatures, both accepted", 2, recorder.preimages.size)
    }

    @Test
    fun aMatchWhoseStakesAreNotBothHeldIsRefusedInThoseWords() = runBlocking {
        val recorder = Recorder()
        recorder.startAnswer = GamesResult.Ok(Recorder.match(state = "active"))
        val outcome = flow(recorder).begin(code)

        val refused = outcome as PvpBoardOutcome.Refused
        assertEquals("stakes_not_held", refused.code)
        assertTrue("the message is about staking: ${refused.message}", refused.message.contains("stake"))
    }

    @Test
    fun aLockedWalletSignsNothingAtAll() = runBlocking {
        val recorder = Recorder()
        assertEquals(PvpBoardOutcome.WalletLocked, flow(recorder, wallet = null).begin(code))
        assertTrue(recorder.preimages.isEmpty())
        assertTrue(recorder.starts.isEmpty())
    }

    // --- reading the transcript ----------------------------------------------------------------------

    @Test
    fun anUnverifiedTranscriptIsNotABoard() = runBlocking {
        val recorder = Recorder()
        recorder.moves = UltraNetGamesApi.MovesReport(
            matchId = code,
            plies = 3,
            matchState = "playing",
            moves = listOf("e2e4", "e7e5", "e2e4"),
            verified = false,
            reason = "the referee refused this transcript",
        )
        val outcome = flow(recorder).transcript(code)

        val unverified = outcome as PvpTranscriptOutcome.Unverified
        assertEquals("no turn may be read from an unverified transcript", null, unverified.report.turn)
        assertEquals("and no outcome either", null, unverified.report.outcome)
        assertEquals("the reason travels, so the screen can say it", "the referee refused this transcript", unverified.report.reason)
    }

    @Test
    fun aVerifiedTranscriptCarriesTheTurnAndTheName() = runBlocking {
        val recorder = Recorder()
        recorder.moves = Recorder.verified(plies = 2, moves = listOf("e2e4", "e7e5"), turn = "white")
        val verified = flow(recorder).transcript(code) as PvpTranscriptOutcome.Verified
        assertEquals("white", verified.report.turn)
        assertEquals("ongoing", verified.report.outcome)
        assertTrue(verified.report.transcriptDigest != null)
    }

    // --- sending a ply --------------------------------------------------------------------------------

    @Test
    fun aPlyThatIsNotThisWalletsMoveCostsNoSignature() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder).send(code, ply = 2, move = "e7e5", myColour = "white")

        assertTrue("$outcome", outcome is PvpPlyOutcome.NotYourTurn)
        assertTrue("nothing to sign, nothing to send", recorder.preimages.isEmpty())
        assertTrue(recorder.movesSent.isEmpty())
    }

    @Test
    fun aSentPlySignsThePinnedMoveMessage() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder).send(code, ply = 1, move = "e2e4", myColour = "white")

        assertTrue("$outcome", outcome is PvpPlyOutcome.Sent)
        val sent = recorder.movesSent.single()
        assertEquals(1, sent[0])
        assertEquals("e2e4", sent[1])
        assertEquals(
            GameEventSigner.movePreimage(CHESS_REGISTRY_ID, 3, code, 1, "e2e4", sent[2] as String, sent[3] as Long).toList(),
            recorder.preimages.single().toList(),
        )
    }

    /** A lost answer is not a lost turn: the retry sends the same ply, the same bytes and the same signature. */
    @Test
    fun aLostAnswerResendsTheSameBytesAndSignsOnce() = runBlocking {
        val recorder = Recorder()
        recorder.moveAnswer = GamesResult.Unavailable("the answer never arrived")
        val flow = flow(recorder)

        assertTrue(flow.send(code, ply = 1, move = "e2e4", myColour = "white") is PvpPlyOutcome.Unavailable)
        recorder.moveAnswer = GamesResult.Ok(UltraNetGamesApi.MoveReport(code, 1, me, 1))
        assertTrue(flow.send(code, ply = 1, move = "e2e4", myColour = "white") is PvpPlyOutcome.Sent)

        assertEquals("one signature, not two", 1, recorder.preimages.size)
        assertEquals("two sends", 2, recorder.movesSent.size)
        assertEquals("the second send is the first one", recorder.movesSent[0], recorder.movesSent[1])
    }

    /** A refusal is about the move, so the next attempt signs again rather than resending the refused bytes. */
    @Test
    fun aRefusedPlyIsSignedAgain() = runBlocking {
        val recorder = Recorder()
        recorder.moveAnswer = GamesResult.Refused("move_refused", "that ply already has a different move")
        val flow = flow(recorder)

        val refused = flow.send(code, ply = 1, move = "e2e4", myColour = "white")
        assertTrue("$refused", refused is PvpPlyOutcome.Refused)

        recorder.moveAnswer = GamesResult.Ok(UltraNetGamesApi.MoveReport(code, 1, me, 1))
        assertTrue(flow.send(code, ply = 1, move = "e2e4", myColour = "white") is PvpPlyOutcome.Sent)
        assertEquals("a refused ply is not resent", 2, recorder.preimages.size)
        // A new signature: the nonce it was made over is not the one that was refused.
        assertNotEquals(recorder.movesSent[0][2] as String, recorder.movesSent[1][2] as String)
    }

    @Test
    fun theServiceSayingItIsNotYourTurnIsReportedAsSuch() = runBlocking {
        val recorder = Recorder()
        recorder.moveAnswer = GamesResult.Refused("wrong_ply", "this move is ply 3, and the transcript is waiting for ply 2")
        val outcome = flow(recorder).send(code, ply = 2, move = "e7e5", myColour = "black")
        assertTrue("$outcome", outcome is PvpPlyOutcome.NotYourTurn)
    }
}
