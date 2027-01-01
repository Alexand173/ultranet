package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.ui.games.CHESS_VERIFIER_CHAIN_ID
import cc.ultranet.ultraverse.ui.games.CHESS_VERIFIER_GAME_ID
import cc.ultranet.ultraverse.ui.games.RefereePackage
import cc.ultranet.ultraverse.ui.games.parseRefereePackage
import cc.ultranet.ultraverse.ui.games.submissionDigest
import cc.ultranet.ultraverse.ui.games.toHex
import cc.ultranet.ultraverse.ui.games.verifierSubmitBody
import cc.ultranet.ultraverse.ui.games.vectorsHash
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The bytes, pinned against the generator.
 *
 * The owner's signature is over one 32-byte digest, and the service recomputes it from the posted body. If this app's
 * layout differs anywhere — a length prefix that is not there, a `u32` where the service writes a `u64`, a vector in
 * a different order — the signature verifies over the wrong bytes and the service answers 401 with the same sentence
 * it uses for a forged proof. Nothing about that failure would say "your encoding is off", so it is pinned here
 * instead, against the value `scripts/p32-chess-package.py --digest` printed for the same package.
 */
class ChessVerifierRequestTest {

    private val nonce = "00112233445566778899aabbccddeeff"
    private val timestamp = 1_767_290_400L

    /** The generator's answer for that nonce and timestamp, taken from `p32-chess-package.py --digest`. */
    private val golden =
        "070b0120131c93b9a5ef60cb1ddfe8e2b069ecc931143c24b1291c5af3fc882d"

    @Test
    fun `the shipped package is the module this build runs`() {
        val submission = ChessRefereeFixture.loaded()

        assertEquals(CHESS_VERIFIER_GAME_ID, submission.gameId)
        assertEquals(CHESS_VERIFIER_CHAIN_ID, submission.chainId)
        // A second judge for a game the registry holds v1 for: the version is part of the digest, so a typo here is a
        // signature over a row the service will refuse as a duplicate.
        assertEquals(2, submission.version)
        assertEquals("3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c", submission.moduleHashHex)
        assertEquals("replay", submission.verifierClass)
        // This referee can name a ruleset; v1 could not, which is what makes Anti-Chess reportable at all.
        assertEquals("result/v2", submission.inputSchema)
        assertEquals("judgement/v1", submission.outputSchema)
        assertEquals(24, submission.vectors.size)
        assertEquals(32, submission.testVectorsHash.size)
    }

    @Test
    fun `the digest is the one the generator produced`() {
        val submission = ChessRefereeFixture.loaded()

        val digest = submissionDigest(submission, nonce, timestamp, Sha3Reference::sha3_256)

        assertEquals(32, digest.size)
        assertEquals(golden, toHex(digest))
    }

    @Test
    fun `the digest changes with the nonce and with the timestamp`() {
        val submission = ChessRefereeFixture.loaded()
        val base = toHex(submissionDigest(submission, nonce, timestamp, Sha3Reference::sha3_256))

        // Both fields are inside the hash: a replay of a signed attempt with a fresh timestamp is a different digest,
        // which is what makes the window meaningful rather than a header someone could re-stamp.
        val otherNonce = toHex(submissionDigest(submission, nonce.reversed(), timestamp, Sha3Reference::sha3_256))
        val otherTime = toHex(submissionDigest(submission, nonce, timestamp + 1, Sha3Reference::sha3_256))
        assertTrue(base != otherNonce)
        assertTrue(base != otherTime)
        assertTrue(otherNonce != otherTime)
    }

    @Test
    fun `the body carries exactly the fields the service accepts`() {
        val submission = ChessRefereeFixture.loaded()
        val key = "ab".repeat(2592)
        val signature = "cd".repeat(4627)

        val body = verifierSubmitBody(submission, nonce, timestamp, key, signature)

        // `deny_unknown_fields` on the service's struct: one extra key is a 400 and one missing key is a 400, and a
        // body that is a byte-perfect digest but a superset of the DTO never lands.
        val expected = setOf(
            "game_id", "chain_id", "version", "module_hash", "abi_version", "verifier_class", "input_schema",
            "output_schema", "fuel", "memory_pages", "max_input_bytes", "max_run_ms", "test_vectors", "nonce",
            "timestamp", "public_key", "signature",
        )
        assertEquals(expected, body.keys().asSequence().toSet())

        assertEquals(nonce, body.getString("nonce"))
        assertEquals(timestamp, body.getLong("timestamp"))
        assertEquals(key, body.getString("public_key"))
        assertEquals(signature, body.getString("signature"))
        // The limits are inside the digest, so the approval runs the module under the numbers that were signed.
        assertEquals(5_000_000L, body.getLong("fuel"))
        assertEquals(16, body.getInt("memory_pages"))
        assertEquals(4096, body.getInt("max_input_bytes"))
        assertEquals(2000L, body.getLong("max_run_ms"))

        val vectors = body.getJSONArray("test_vectors")
        assertEquals(24, vectors.length())
        val first = vectors.getJSONObject(0)
        assertEquals(
            setOf("name", "input_hash", "expected_output_hash", "input", "expected_output"),
            first.keys().asSequence().toSet(),
        )
        // The vectors travel in the order they were committed, which is the order the commitment covers.
        assertEquals(submission.vectors.first().name, first.getString("name"))
    }

    /**
     * Edit the package's own text, and prove the edit landed.
     *
     * `JSONObject.getJSONObject` wraps an inner map, so `put` on what it returns can mutate a copy rather than the
     * document — a test that mutated in place would pass by doing nothing, which is the worst kind of green. Editing
     * the text is the document a phone would read, and [edit] failing to change it is a broken test rather than a
     * passing one.
     */
    private fun edited(from: String = ChessRefereeFixture.text, to: String): JSONObject {
        assertTrue("the fixture text was not edited, so nothing below is being tested", from != to)
        return JSONObject(to)
    }

    @Test
    fun `an edited vector is refused before it can be signed`() {
        val first = ChessRefereeFixture.json().getJSONArray("test_vectors").getJSONObject(0)
        val name = first.getString("name")
        // One hex digit flipped in the input, the claimed hash left alone: the package now promises something about
        // bytes it no longer carries, and the phone must refuse it rather than sign the promise. The digit is edited
        // in place so the length — and with it the "is this hex" check — is not what refuses it.
        val marker = "\"input\": \""
        val at = ChessRefereeFixture.text.indexOf(marker)
        assertTrue("the fixture has no vector input to edit", at >= 0)
        val digit = at + marker.length
        val flipped = if (ChessRefereeFixture.text[digit] == '0') '1' else '0'
        val text = ChessRefereeFixture.text.substring(0, digit) + flipped + ChessRefereeFixture.text.substring(digit + 1)

        val parsed = parseRefereePackage(edited(to = text), Sha3Reference::sha3_256)

        assertTrue("an edited vector must break the package: $parsed", parsed is RefereePackage.Broken)
        val reason = (parsed as RefereePackage.Broken).reason
        assertTrue("the reason names the vector: $reason", reason.contains(name))
        assertTrue("the reason says what failed: $reason", reason.contains("does not hash"))
    }

    @Test
    fun `a package filed under the listing id is refused`() {
        // The mistake the production registry still carries from version 1: a verifier filed against the catalog
        // listing, which `Verifier::authorises` can never match, so the game it appears to cover pays nothing.
        val text = ChessRefereeFixture.text.replaceFirst(
            CHESS_VERIFIER_GAME_ID,
            "3ad5f0381149fa50cf608fa87c4e5b48",
        )

        val parsed = parseRefereePackage(edited(to = text), Sha3Reference::sha3_256)

        assertTrue("a listing id is not a registry id: $parsed", parsed is RefereePackage.Broken)
        assertTrue((parsed as RefereePackage.Broken).reason.contains("registry id"))
    }

    @Test
    fun `a package whose vectors are out of order is refused`() {
        val vectors = ChessRefereeFixture.json().getJSONArray("test_vectors")
        val first = vectors.getJSONObject(0).getString("name")
        val second = vectors.getJSONObject(1).getString("name")
        // Swapping two vectors keeps every hash correct and changes the commitment, which is exactly the edit that
        // would otherwise pass every check and still file vectors the registry's ordering rule refuses.
        val text = ChessRefereeFixture.text
            .replaceFirst("\"name\": \"$first\"", "\"name\": \"@@swap\"")
            .replaceFirst("\"name\": \"$second\"", "\"name\": \"$first\"")
            .replaceFirst("\"name\": \"@@swap\"", "\"name\": \"$second\"")

        val parsed = parseRefereePackage(edited(to = text), Sha3Reference::sha3_256)

        assertTrue("out-of-order vectors are refused: $parsed", parsed is RefereePackage.Broken)
        assertTrue((parsed as RefereePackage.Broken).reason.contains("is not after"))
    }

    @Test
    fun `the vector commitment covers the vectors in order`() {
        val submission = ChessRefereeFixture.loaded()
        val reversedVectors = submission.vectors.reversed()

        val commitment = vectorsHash(submission.vectors, Sha3Reference::sha3_256)
        val other = vectorsHash(reversedVectors, Sha3Reference::sha3_256)

        assertEquals(32, commitment.size)
        // The registry re-runs this over its stored rows and refuses an approval whose vectors no longer hash to the
        // commitment the owner signed — so the order is part of what was agreed, not a detail of storage.
        assertTrue(toHex(commitment) != toHex(other))
        assertNotNull(submission.vectors.first().inputHashHex)
    }
}
