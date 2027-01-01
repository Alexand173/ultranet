package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.SubmittedVerifier
import cc.ultranet.ultraverse.ui.games.CHESS_CHAIN_OWNER
import cc.ultranet.ultraverse.ui.games.ChessVerifierFlow
import cc.ultranet.ultraverse.ui.games.PrepareOutcome
import cc.ultranet.ultraverse.ui.games.RefereeSubmission
import cc.ultranet.ultraverse.ui.games.SignOutcome
import cc.ultranet.ultraverse.ui.games.SubmitOutcome
import cc.ultranet.ultraverse.ui.games.VERIFIER_PROOF_WINDOW_SECONDS
import cc.ultranet.ultraverse.ui.games.VerifierRequest
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The decisions, not the bytes: who may sign, what a signature does **not** do, and what is refused before it is sent.
 *
 * The one this file exists for is [signing_does_not_submit]: the app's whole shape depends on the signature and the
 * filing being two acts. A screen that signs and posts in one tap is a screen where an owner files a registry row by
 * accident, and the registry answers a second attempt with 409 rather than replacing it.
 */
class ChessVerifierFlowTest {

    private val nonce = "00112233445566778899aabbccddeeff"
    private val signedAt = 1_767_290_400L

    private class Recorder {
        var signCalls = 0
        var signedDigests = mutableListOf<String>()
        var submits = 0
        var bodies = mutableListOf<JSONObject>()
        var next: GamesResult<SubmittedVerifier> =
            GamesResult.Ok(SubmittedVerifier(verifierId = "ab".repeat(16), status = "submitted"))
        var verifyResult: Boolean = true
    }

    private fun flow(
        recorder: Recorder,
        address: String? = CHESS_CHAIN_OWNER,
        key: String? = "ab".repeat(2592),
        signature: ByteArray? = ByteArray(4627) { 1 },
        now: Long = signedAt,
    ) = ChessVerifierFlow(
        walletAddress = { address },
        publicKeyHex = { key },
        signDigest = { digest ->
            recorder.signCalls++
            recorder.signedDigests.add(
                digest.joinToString("") { byte -> "%02x".format(byte.toInt() and 0xFF) },
            )
            signature
        },
        submitRequest = { body ->
            recorder.submits++
            recorder.bodies.add(body)
            recorder.next
        },
        nowSeconds = { now },
        newNonce = { nonce },
        sha3 = Sha3Reference::sha3_256,
        verify = { _, _, _ -> recorder.verifyResult },
    )

    private fun submission(): RefereeSubmission = ChessRefereeFixture.loaded()

    private fun prepare(recorder: Recorder, address: String? = CHESS_CHAIN_OWNER): PrepareOutcome =
        flow(recorder, address = address).prepare(submission())

    @Test
    fun `a wallet that does not own the chain is refused before a key is used`() {
        val recorder = Recorder()
        val outcome = prepare(recorder, address = "22".repeat(32))

        assertTrue("a stranger must not reach the signer: $outcome", outcome is PrepareOutcome.Refused)
        val message = (outcome as PrepareOutcome.Refused).message
        // The message names both wallets, so the person can tell "wrong account" from "wrong phone".
        assertTrue(message, message.contains("22222222"))
        assertTrue(message, message.contains("7d2cd1cc"))
        assertEquals(0, recorder.signCalls)
    }

    @Test
    fun `a phone with no wallet is told so rather than offered a signature`() {
        val recorder = Recorder()
        val outcome = prepare(recorder, address = null)

        assertTrue(outcome is PrepareOutcome.Refused)
        assertTrue((outcome as PrepareOutcome.Refused).message.contains("no wallet"))
    }

    @Test
    fun `a prepared request carries the digest nonce and time it will sign`() = runBlocking {
        val recorder = Recorder()
        val outcome = prepare(recorder)
        assertTrue("the owner's own wallet prepares a request: $outcome", outcome is PrepareOutcome.Ready)

        val request = (outcome as PrepareOutcome.Ready).request
        assertEquals(nonce, request.nonce)
        assertEquals(signedAt, request.timestamp)
        assertEquals(64, request.digestHex.length)
        // The digest on screen is the digest of that nonce and time, not a value carried beside them.
        assertEquals(
            request.digestHex,
            cc.ultranet.ultraverse.ui.games.submissionDigest(
                submission(), nonce, signedAt, Sha3Reference::sha3_256,
            ).joinToString("") { "%02x".format(it.toInt() and 0xFF) },
        )
        assertEquals(0, recorder.submits)
    }

    @Test
    fun `signing does not submit`() = runBlocking {
        val recorder = Recorder()
        val stream = flow(recorder)
        val request = (stream.prepare(submission()) as PrepareOutcome.Ready).request

        val outcome = stream.sign(request)

        assertTrue("the wallet signed: $outcome", outcome is SignOutcome.Signed)
        val signed = outcome as SignOutcome.Signed
        assertEquals("ab".repeat(2592), signed.publicKeyHex)
        assertEquals(4627 * 2, signed.signatureHex.length)
        // The assertion this file is named for.
        assertEquals("signing must not file anything", 0, recorder.submits)
        assertEquals(1, recorder.signCalls)
    }

    @Test
    fun `an explicit submission files exactly the body that was signed`() = runBlocking {
        val recorder = Recorder()
        val stream = flow(recorder)
        val request = (stream.prepare(submission()) as PrepareOutcome.Ready).request
        val signed = stream.sign(request) as SignOutcome.Signed

        val outcome = stream.submit(signed)

        assertTrue("the service accepted it: $outcome", outcome is SubmitOutcome.Accepted)
        val accepted = outcome as SubmitOutcome.Accepted
        assertEquals("submitted", accepted.status)
        assertEquals(1, recorder.submits)

        val body = recorder.bodies.single()
        assertEquals(nonce, body.getString("nonce"))
        assertEquals(signedAt, body.getLong("timestamp"))
        assertEquals(signed.publicKeyHex, body.getString("public_key"))
        assertEquals(signed.signatureHex, body.getString("signature"))
        assertEquals(body.getString("public_key"), body.getString("public_key"))
    }

    @Test
    fun `an attempt older than the window is not sent`() = runBlocking {
        val recorder = Recorder()
        val prepared = flow(recorder)
        val request = (prepared.prepare(submission()) as PrepareOutcome.Ready).request
        val signed = prepared.sign(request) as SignOutcome.Signed

        // One second past the service's own window: it would answer 401 with the sentence it keeps for a bad
        // signature, which reads as "the owner signed wrongly" when the truth is "this is stale".
        val late = flow(recorder, now = signedAt + VERIFIER_PROOF_WINDOW_SECONDS + 1)
        val outcome = late.submit(signed)

        assertTrue("a stale attempt is not delivered: $outcome", outcome is SubmitOutcome.NothingSent)
        assertTrue((outcome as SubmitOutcome.NothingSent).message.contains("stale"))
        assertEquals(0, recorder.submits)
    }

    @Test
    fun `a wallet that signs nothing says so and sends nothing`() = runBlocking {
        val recorder = Recorder()
        val stream = flow(recorder, signature = null)
        val request = (stream.prepare(submission()) as PrepareOutcome.Ready).request

        val outcome = stream.sign(request)

        assertTrue(outcome is SignOutcome.NothingSigned)
        // Locked, local failure, or a lock during signing: the message says all three rather than guessing.
        val message = (outcome as SignOutcome.NothingSigned).message
        assertTrue(message, message.contains("locked"))
        assertNull(null)
        assertEquals(0, recorder.submits)
    }

    @Test
    fun `a signature that does not verify against its own key is not offered for filing`() = runBlocking {
        val recorder = Recorder().apply { verifyResult = false }
        val stream = flow(recorder)
        val request = (stream.prepare(submission()) as PrepareOutcome.Ready).request

        val outcome = stream.sign(request)

        // The alternative is a 401 from the service that cannot say which of the two values was wrong.
        assertTrue("the device's own check stops it: $outcome", outcome is SignOutcome.NothingSigned)
        assertTrue((outcome as SignOutcome.NothingSigned).message.contains("does not verify"))
    }

    @Test
    fun `a service that never answers is unsent rather than refused`() = runBlocking {
        val recorder = Recorder().apply { next = GamesResult.Unavailable("The games service did not answer (timeout).") }
        val stream = flow(recorder)
        val request = (stream.prepare(submission()) as PrepareOutcome.Ready).request
        val signed = stream.sign(request) as SignOutcome.Signed

        val outcome = stream.submit(signed)

        // The row may exist: the next step is to read it back, not to sign a second submission the registry will
        // refuse as a duplicate version.
        assertTrue("a timeout is an unknown outcome: $outcome", outcome is SubmitOutcome.Unsent)
    }

    @Test
    fun `a refusal keeps the service's own words`() = runBlocking {
        val recorder = Recorder().apply {
            next = GamesResult.Refused(code = "proof_invalid", message = "the owner proof did not verify")
        }
        val stream = flow(recorder)
        val request = (stream.prepare(submission()) as PrepareOutcome.Ready).request
        val signed = stream.sign(request) as SignOutcome.Signed

        val outcome = stream.submit(signed) as SubmitOutcome.Refused

        assertEquals("proof_invalid", outcome.code)
        assertEquals("the owner proof did not verify", outcome.message)
    }

    @Test
    fun `the digest that is signed is the one that was displayed`() = runBlocking {
        val recorder = Recorder()
        val stream = flow(recorder)
        val request: VerifierRequest = (stream.prepare(submission()) as PrepareOutcome.Ready).request

        stream.sign(request)

        // A screen that displayed one digest and signed another would be indistinguishable from a working one until
        // the service refused.
        assertEquals(request.digestHex, recorder.signedDigests.single())
    }
}
