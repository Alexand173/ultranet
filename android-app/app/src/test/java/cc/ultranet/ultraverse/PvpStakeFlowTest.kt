package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi.MatchReport
import cc.ultranet.ultraverse.data.UltraNetGamesApi.StakeReport
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.PvpStakeFlow
import cc.ultranet.ultraverse.ui.chess.PvpStakeOutcome
import cc.ultranet.ultraverse.ui.chess.stakeBody
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.MatchStakePayload
import cc.ultranet.ultraverse.wallet.MatchStakeRequest
import cc.ultranet.ultraverse.wallet.PvpStakeTerms
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The staking half of PvP: the terms this phone signs, and the rule that a retry resends bytes rather than
 * authority.
 *
 * The native library cannot load in a JVM test, so `sign` is a stub — but the request it is handed is the whole
 * of what a signature would cover, and the body this class sends is asserted field by field. Every test here is
 * about one of two things: what is refused *before* a key is touched, and what is not regenerated after an answer
 * was lost.
 */
class PvpStakeFlowTest {

    private val me = "1".repeat(64)
    private val opponent = "2".repeat(64)
    private val stranger = "3".repeat(64)
    private val code = "a1b2c3d4e5f60718"
    private val nonce = "0123456789abcdef"
    private val now = 1_798_000_000L
    private val schedule = PvpStakeTerms(
        accountNonce = 7,
        // The node's answer for 100 base units, `max(1, amount / 100)`. A fee above that floor is legal, but a
        // fake that invents one spends money a funded run did not mean to spend.
        fee = 1,
        // The terms the node actually supplies. 21 000 was here until a funded run showed the ledger refuses an
        // envelope signed with it, and that the field is inside the signature.
        gasLimit = cc.ultranet.ultraverse.wallet.ULTRA_GAS_LIMIT,
        gasPrice = 1,
        serverNowSeconds = now,
        lifetimeSeconds = 3_600,
    )

    private class Recorder {
        var match: MatchReport = report(state = "active", white = ME, black = OPPONENT)
        var refreshed: MatchReport? = null
        var answer: GamesResult<StakeReport> = GamesResult.Ok(stake())
        var requests = mutableListOf<MatchStakeRequest>()
        var bodies = mutableListOf<JSONObject>()
        var reads = 0
        /** The read *after* the stake landing is the one that can fail, and that is the case worth testing. */
        var failRefresh = false

        companion object {
            val ME = "1".repeat(64)
            val OPPONENT = "2".repeat(64)
        }
    }

    private fun flow(
        recorder: Recorder,
        wallet: String? = me,
        signable: Boolean = true,
        nodeAnswered: Boolean = true,
        terms: PvpStakeTerms? = null,
        phoneNow: Long = now,
    ): PvpStakeFlow = PvpStakeFlow(
        address = { wallet },
        read = { _, _ ->
            recorder.reads += 1
            // The first read is the match before staking; the second is the match after it landed.
            when {
                recorder.reads == 1 -> GamesResult.Ok(recorder.match)
                recorder.failRefresh -> GamesResult.Unavailable("the match did not answer")
                else -> GamesResult.Ok(recorder.refreshed ?: recorder.match)
            }
        },
        terms = { _, _ -> if (nodeAnswered) (terms ?: schedule) else null },
        sign = { request ->
            recorder.requests += request
            if (signable) {
                MatchStakePayload(
                    matchId = request.matchId,
                    payer = request.payer,
                    payee = request.payee,
                    amountUnits = request.amountUnits,
                    nonce = request.nonce,
                    expiresAt = request.expiresAt,
                    envelopeHex = "beef",
                    envelopeHashHex = "aa".repeat(32),
                    publicKeyHex = "ab".repeat(16),
                    signatureHex = "cd".repeat(16),
                )
            } else {
                null
            }
        },
        declare = { _, _, body ->
            recorder.bodies += body
            recorder.answer
        },
        phoneNowSeconds = { phoneNow },
        newNonce = {
            // A fresh nonce per call is the bug this flow must not have on a retry: every call returns a different
            // value, so a resent body with the same nonce proves the payload was reused and not rebuilt.
            "f${recorder.requests.size}0".padEnd(16, '0')
        },
    )

    @Test
    fun stakingPutsThisWalletUpAgainstTheOpponentForExactlyOneStakeUnit() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder).stake(code)

        assertTrue("$outcome", outcome is PvpStakeOutcome.Held)
        val request = recorder.requests.single()
        assertEquals(code, request.matchId)
        assertEquals(me, request.payer)
        assertEquals(opponent, request.payee)
        assertEquals(GameEventSigner.STAKE_UNITS, request.amountUnits)
        assertEquals("the deadline is the server's clock plus the server's lifetime", now + 3_600, request.expiresAt)
        assertEquals("the transfer is stamped with the server's clock, not the phone's", now, request.transferTimestamp)
        assertEquals("the transfer nonce is the node's", 7, request.transferNonce)

        val body = recorder.bodies.single()
        assertEquals(me, body.getString("payer"))
        assertEquals(opponent, body.getString("payee"))
        assertEquals(GameEventSigner.STAKE_UNITS, body.getLong("amount_units"))
        assertEquals(now + 3_600, body.getLong("expires_at"))
        assertEquals("aa".repeat(32), body.getString("envelope_hash"))
        assertEquals("beef", body.getString("envelope"))
        assertEquals("ab".repeat(16), body.getJSONObject("proof").getString("public_key"))
        assertEquals("cd".repeat(16), body.getJSONObject("proof").getString("signature"))
    }

    @Test
    fun theAnswerCarriesTheMatchAsTheServiceReportsItNotAsThisPhoneRemembers() = runBlocking {
        val recorder = Recorder()
        recorder.refreshed = report(state = "active", white = me, black = opponent, whiteStake = "held")
        val outcome = flow(recorder).stake(code)

        val held = outcome as PvpStakeOutcome.Held
        assertEquals("held", held.stake.state)
        assertEquals("this side's stake, as the service reports it", "held", held.report.whiteStake)
        assertEquals("the opponent has not staked", "none", held.report.blackStake)
        assertTrue("one side held is not an agreement", !held.report.bothStakesHeld)
    }

    @Test
    fun aRetryAfterALostAnswerResendsTheSameBytesAndSignsOnce() = runBlocking {
        val recorder = Recorder()
        recorder.answer = GamesResult.Unavailable("the answer never arrived")
        val flow = flow(recorder)

        assertTrue(flow.stake(code) is PvpStakeOutcome.Unavailable)
        recorder.answer = GamesResult.Ok(stake())
        assertTrue(flow.stake(code) is PvpStakeOutcome.Held)

        assertEquals("one signature, not two", 1, recorder.requests.size)
        assertEquals("two sends", 2, recorder.bodies.size)
        // Same nonce, same deadline, same envelope, same signature: the second send is the first one.
        assertEquals(recorder.bodies[0].getString("nonce"), recorder.bodies[1].getString("nonce"))
        assertEquals(recorder.bodies[0].getLong("expires_at"), recorder.bodies[1].getLong("expires_at"))
        assertEquals(recorder.bodies[0].getString("envelope"), recorder.bodies[1].getString("envelope"))
        assertEquals(
            recorder.bodies[0].getJSONObject("proof").getString("signature"),
            recorder.bodies[1].getJSONObject("proof").getString("signature"),
        )
    }

    @Test
    fun aRefusalIsAboutTheTermsSoTheNextAttemptSignsAgain() = runBlocking {
        val recorder = Recorder()
        recorder.answer = GamesResult.Refused("stake_expired", "that stake has expired")
        val flow = flow(recorder)

        val refused = flow.stake(code)
        assertTrue("$refused", refused is PvpStakeOutcome.Refused)
        assertEquals("stake_expired", (refused as PvpStakeOutcome.Refused).code)

        recorder.answer = GamesResult.Ok(stake())
        assertTrue(flow.stake(code) is PvpStakeOutcome.Held)
        assertEquals("a refused stake is not resent", 2, recorder.requests.size)
        assertNotEquals(recorder.requests[0].nonce, recorder.requests[1].nonce)
    }

    @Test
    fun aWalletThatIsLockedSignsNothing() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder, wallet = null).stake(code)

        assertEquals(PvpStakeOutcome.WalletLocked, outcome)
        assertTrue(recorder.requests.isEmpty())
        assertTrue(recorder.bodies.isEmpty())
    }

    @Test
    fun aWalletThatCannotSignSendsNothing() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder, signable = false).stake(code)

        assertEquals(PvpStakeOutcome.WalletLocked, outcome)
        assertTrue(recorder.bodies.isEmpty())
    }

    @Test
    fun aNodeThatDoesNotAnswerTheNonceSignsNothingAndDoesNotConsumeTheAttempt() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder, nodeAnswered = false).stake(code)

        assertTrue("$outcome", outcome is PvpStakeOutcome.Unavailable)
        assertTrue("no signature over terms nobody supplied", recorder.requests.isEmpty())
        assertTrue(recorder.bodies.isEmpty())
    }

    @Test
    fun termsThisPhoneWillNotSignAreRefusedAsTermsAndNotAsALockedWallet() = runBlocking {
        val recorder = Recorder()
        // A deadline that is already past is a term this phone refuses to spend a signature on. The node said so,
        // and the phone only repeats it.
        val stale = schedule.copy(lifetimeSeconds = 0)
        val outcome = flow(recorder, terms = stale).stake(code)

        val refused = outcome as PvpStakeOutcome.Refused
        assertEquals("bad_terms", refused.code)
        assertTrue("the wallet is not the problem: ${refused.message}", refused.message.contains("deadline"))
    }

    /**
     * A gas limit the ledger would refuse is refused before a key is touched.
     *
     * This is the failure a funded run paid for: the limit is one of the signed fields, so an envelope built with a
     * small one is stored by the service, played to a settlement, and only then rejected by the node — with the
     * stake marked used and the money still in the payer's wallet. Refusing here costs a message instead.
     */
    @Test
    fun aGasLimitTheLedgerRefusesIsNeverSigned() = runBlocking {
        val recorder = Recorder()
        val refused = flow(recorder, terms = schedule.copy(gasLimit = 21_000)).stake(code)

        assertTrue("expected a refusal, got $refused", refused is PvpStakeOutcome.Refused)
        refused as PvpStakeOutcome.Refused
        assertEquals("bad_terms", refused.code)
        assertTrue("the message names the number: ${refused.message}", refused.message.contains("81475"))
        assertTrue("nothing may be signed", recorder.requests.isEmpty())
        assertTrue("nothing may be sent", recorder.bodies.isEmpty())
    }

    @Test
    fun aDeadlineBehindThePhoneClockIsRefusedBeforeASignatureIsSpent() = runBlocking {
        val recorder = Recorder()
        // The server's frame is self-consistent — the deadline is an hour after the clock the terms carry — but the
        // phone's clock says that moment is already past. The phone only names it; the service still decides.
        val behind = schedule.copy(serverNowSeconds = now - 7_200)
        val outcome = flow(recorder, terms = behind, phoneNow = now).stake(code)

        assertEquals("bad_terms", (outcome as PvpStakeOutcome.Refused).code)
        assertTrue("nothing may be signed over a dead term", recorder.requests.isEmpty())
    }

    @Test
    fun aServiceThatDoesNotSayHeldIsNotReportedAsStakedAndTheBytesAreKept() = runBlocking {
        val recorder = Recorder()
        recorder.answer = GamesResult.Ok(stakeWith(state = "pending"))
        val flow = flow(recorder)

        val first = flow.stake(code)
        assertTrue("$first", first is PvpStakeOutcome.Unavailable)

        recorder.answer = GamesResult.Ok(stake())
        assertTrue(flow.stake(code) is PvpStakeOutcome.Held)
        assertEquals("the third reader is the anomaly, so the next attempt is a resend", 1, recorder.requests.size)
        assertEquals(2, recorder.bodies.size)
        assertEquals(recorder.bodies[0].getString("nonce"), recorder.bodies[1].getString("nonce"))
    }

    /**
     * The narrow case that used to lie about money: the stake is stored, and then the match cannot be read back.
     * The old code answered `Held` with the report from *before* the stake, which the card draws as "not up yet"
     * beside a live Sign button. It now answers "unconfirmed", and the next read — which sees this side held —
     * answers `Waiting` without a second signature and without resending anything.
     */
    @Test
    fun aStakeThatLandedButWhoseMatchCouldNotBeReadIsUnconfirmedRatherThanUnstaked() = runBlocking {
        val recorder = Recorder()
        recorder.failRefresh = true
        val flow = flow(recorder)

        val first = flow.stake(code)
        assertTrue("a stake that landed is not reported as refused: $first", first is PvpStakeOutcome.Unavailable)
        assertEquals("one signature, one send", 1, recorder.requests.size)
        assertEquals(1, recorder.bodies.size)

        // The next attempt reads the match, which now says this side is held: nothing to sign, nothing to resend.
        recorder.failRefresh = false
        recorder.reads = 0
        recorder.match = report(state = "active", white = me, black = opponent, whiteStake = "held")
        val second = flow.stake(code)

        assertTrue("$second", second is PvpStakeOutcome.Waiting)
        assertEquals("held", (second as PvpStakeOutcome.Waiting).report.whiteStake)
        assertEquals("still one signature", 1, recorder.requests.size)
        assertEquals("still one send", 1, recorder.bodies.size)
    }

    @Test
    fun aMatchThatIsNotActiveIsRefusedBeforeSigning() = runBlocking {
        val recorder = Recorder()
        recorder.match = report(state = "pending", white = me, black = opponent)
        val outcome = flow(recorder).stake(code)

        val refused = outcome as PvpStakeOutcome.Refused
        assertEquals("match_not_active", refused.code)
        assertTrue(recorder.requests.isEmpty())
    }

    @Test
    fun aMachineOpponentCannotBeStakedAgainst() = runBlocking {
        val recorder = Recorder()
        recorder.match = report(state = "active", white = me, black = GameEventSigner.NO_WALLET)
        val outcome = flow(recorder).stake(code)

        assertEquals("machine_opponent", (outcome as PvpStakeOutcome.Refused).code)
        assertTrue(recorder.requests.isEmpty())
    }

    @Test
    fun aWalletThatIsNeitherPlayerIsRefused() = runBlocking {
        val recorder = Recorder()
        recorder.match = report(state = "active", white = me, black = opponent)
        val outcome = flow(recorder, wallet = stranger).stake(code)

        assertEquals("not_your_match", (outcome as PvpStakeOutcome.Refused).code)
        assertTrue(recorder.requests.isEmpty())
    }

    @Test
    fun aStakeThisSideAlreadyHeldIsNotSignedAgain() = runBlocking {
        val recorder = Recorder()
        recorder.match = report(state = "active", white = me, black = opponent, whiteStake = "held")
        val outcome = flow(recorder).stake(code)

        assertTrue("$outcome", outcome is PvpStakeOutcome.Waiting)
        assertEquals("held", (outcome as PvpStakeOutcome.Waiting).report.whiteStake)
        assertTrue("nothing to sign, nothing to send", recorder.requests.isEmpty())
        assertTrue(recorder.bodies.isEmpty())
    }

    @Test
    fun blackStakesAgainstWhiteToo() = runBlocking {
        val recorder = Recorder()
        recorder.match = report(state = "active", white = opponent, black = me)
        flow(recorder).stake(code)

        val request = recorder.requests.single()
        assertEquals("the payer is still this wallet", me, request.payer)
        assertEquals("and the payee is still the other one", opponent, request.payee)
    }

    @Test
    fun statusReadsTheMatchAndSignsNothing() = runBlocking {
        val recorder = Recorder()
        recorder.match = report(state = "active", white = me, black = opponent, whiteStake = "held")
        val outcome = flow(recorder).status(code)

        assertTrue("$outcome", outcome is PvpStakeOutcome.Waiting)
        assertTrue(recorder.requests.isEmpty())
        assertTrue(recorder.bodies.isEmpty())
    }

    @Test
    fun theBodyHasTheServicesFieldNamesAndNothingElse() {
        val body = stakeBody(
            MatchStakePayload(
                matchId = code,
                payer = me,
                payee = opponent,
                amountUnits = 100,
                nonce = nonce,
                expiresAt = now + 3_600,
                envelopeHex = "beef",
                envelopeHashHex = "aa".repeat(32),
                publicKeyHex = "ab".repeat(16),
                signatureHex = "cd".repeat(16),
            ),
        )
        val keys = keysOf(body)
        assertEquals(
            "StakeHoldRequest, exactly",
            setOf("payer", "payee", "amount_units", "nonce", "expires_at", "envelope_hash", "envelope", "proof"),
            keys,
        )
        val proof = body.getJSONObject("proof")
        assertEquals(setOf("public_key", "signature"), keysOf(proof))
        assertNull("the match id travels in the path, not the body", body.opt("match_id").takeIf { it != null })
        assertEquals(
            "the game id travels in the path too",
            null,
            body.opt("game_id").takeIf { it != null },
        )
        assertEquals(CHESS_REGISTRY_ID.length, 32)
    }
}

private fun keysOf(json: JSONObject): Set<String> {
    val keys = mutableSetOf<String>()
    val iterator = json.keys()
    while (iterator.hasNext()) keys += iterator.next()
    return keys
}

private fun report(
    state: String,
    white: String,
    black: String,
    whiteStake: String? = "none",
    blackStake: String? = "none",
): MatchReport = MatchReport(
    matchId = "a1b2c3d4e5f60718",
    state = state,
    digest = "dd".repeat(32),
    signer = white,
    nonce = "0123456789abcdef",
    timestamp = 1_798_000_000L,
    whiteStake = whiteStake,
    blackStake = blackStake,
    white = white,
    black = black,
)

private fun stakeWith(state: String): StakeReport = StakeReport(
    matchId = "a1b2c3d4e5f60718",
    payer = "1".repeat(64),
    payee = "2".repeat(64),
    amountUnits = 100,
    envelopeHash = "aa".repeat(32),
    state = state,
    expiresAt = 1_798_003_600L,
    heldAt = 1_798_000_001L,
)

private fun stake(): StakeReport = StakeReport(
    matchId = "a1b2c3d4e5f60718",
    payer = "1".repeat(64),
    payee = "2".repeat(64),
    amountUnits = 100,
    envelopeHash = "aa".repeat(32),
    state = "held",
    expiresAt = 1_798_003_600L,
    heldAt = 1_798_000_001L,
)
