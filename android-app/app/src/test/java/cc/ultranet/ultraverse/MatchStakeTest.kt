package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.matchStakeBody
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.MatchStake
import cc.ultranet.ultraverse.wallet.MatchStakeRequest
import cc.ultranet.ultraverse.wallet.SignedTransfer
import cc.ultranet.ultraverse.wallet.minimumTransferFee
import cc.ultranet.ultraverse.wallet.requiredTransferGas
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The stake a phone signs, compared against the node rather than trusted.
 *
 * The three pinned values below are the ones `src/games/matches.rs` asserts in
 * `the_canonical_stake_and_envelope_bytes_are_pinned_for_the_clients`, and the ones
 * `website/src/lib/match-stake.test.ts` asserts on the Web side:
 *
 * - the envelope's JSON text, whose SHA3-256 is `aa9a5035…`;
 * - the preimage, 247 bytes;
 * - the digest over it, `d5d9c6c3…`.
 *
 * The transfer's fee is 10 — ten times the node's floor of `max(1, amount / 100)` — on purpose: any fee at or above
 * that floor is legal, and these vectors fix bytes rather than describe a node. The device fakes, which do stand in
 * for the node, use 1.
 *
 * All three are computed by an independent implementation and asserted here through [Sha3Reference], because a JVM
 * unit test cannot load `libdilithium`. So the phone, the server and the website agree on the bytes, and a change
 * to any of the three encodings fails on the side that changed.
 */
class MatchStakeTest {

    private val payer = "1".repeat(64)
    private val payee = "2".repeat(64)
    private val match = "abcdef0123456789"
    private val nonce = "abcdef0123456789"
    private val expiresAt = 1_800_000_000L

    private fun transfer(): SignedTransfer = SignedTransfer(
        sender = payer,
        senderPublicKey = byteArrayOf(17, 17, 17),
        recipient = payee,
        amount = 100,
        fee = 10,
        nonce = 7,
        timestamp = 1_800_000_000,
        nullifier = byteArrayOf(34, 34),
        gasLimit = 100_000,
        gasPrice = 1,
        signature = byteArrayOf(51, 51, 51, 51),
    )

    /** The envelope as the server writes it: same fields, same order, no whitespace. */
    @Test
    fun theEnvelopeIsTheSameJsonTextTheServerAndTheWebsiteWrite() {
        val json = MatchStake.envelopeJson(transfer())
        assertEquals(PINNED_ENVELOPE, json)
        assertEquals(
            PINNED_ENVELOPE_HASH,
            GameEventSigner.toHex(Sha3Reference.sha3_256(json.toByteArray(Charsets.UTF_8))),
        )
    }

    @Test
    fun theStakePreimageIsTheNodesBytes() {
        val preimage = GameEventSigner.stakePreimage(
            matchId = match,
            payer = payer,
            payee = payee,
            amountUnits = GameEventSigner.STAKE_UNITS,
            nonce = nonce,
            expiresAt = expiresAt,
            envelopeHash = hex(PINNED_ENVELOPE_HASH),
        )
        assertEquals(247, preimage.size)
        assertEquals(PINNED_PREIMAGE_HEX, GameEventSigner.toHex(preimage))
    }

    @Test
    fun theStakeDigestIsTheOneTheServiceVerifies() {
        val digest = GameEventSigner.stakeDigest(
            matchId = match,
            payer = payer,
            payee = payee,
            amountUnits = GameEventSigner.STAKE_UNITS,
            nonce = nonce,
            expiresAt = expiresAt,
            envelopeHash = hex(PINNED_ENVELOPE_HASH),
            hash = Sha3Reference::sha3_256,
        )
        assertEquals(PINNED_STAKE_DIGEST, GameEventSigner.toHex(digest))
    }

    /**
     * The whole point of the envelope hash: a transfer signed over one fee cannot be exchanged for another. The
     * terms are untouched, so only the hash of the bytes can explain a different digest.
     */
    @Test
    fun aSwappedEnvelopeIsADifferentStake() {
        val cheaper = transfer()
        val costlier = transfer().copy(fee = 9_999)
        val one = GameEventSigner.stakeDigest(
            match, payer, payee, 100, nonce, expiresAt,
            MatchStake.envelopeBytes(cheaper).let(Sha3Reference::sha3_256),
            Sha3Reference::sha3_256,
        )
        val other = GameEventSigner.stakeDigest(
            match, payer, payee, 100, nonce, expiresAt,
            MatchStake.envelopeBytes(costlier).let(Sha3Reference::sha3_256),
            Sha3Reference::sha3_256,
        )
        assertTrue("a different transfer is a different stake", !one.contentEquals(other))
    }

    @Test
    fun aStakeTheServiceWouldRefuseIsRefusedBeforeSigning() {
        val now = 1_700_000_000L
        val base = request().copy(expiresAt = now + 3_600)
        assertNull(base.problem(nowSeconds = now))
        assertEquals(
            "A PvP stake is exactly 100 base units.",
            base.copy(amountUnits = 50).problem(nowSeconds = now),
        )
        assertEquals(
            "A wallet cannot stake against itself.",
            base.copy(payee = payer).problem(nowSeconds = now),
        )
        assertEquals(
            "A machine has no wallet to charge.",
            base.copy(payee = GameEventSigner.NO_WALLET).problem(nowSeconds = now),
        )
        assertEquals(
            "That deadline has passed, so the transfer could never be used.",
            base.copy(expiresAt = now).problem(nowSeconds = now),
        )
        assertEquals(
            "A stake may not outlive the next 24 hours.",
            base.copy(expiresAt = now + GameEventSigner.STAKE_MAX_LIFETIME_SECONDS + 1)
                .problem(nowSeconds = now),
        )
        assertEquals(
            "A stake nonce is 16 to 64 lowercase hexadecimal characters.",
            base.copy(nonce = "xyz").problem(nowSeconds = now),
        )
        // The ledger's two rules. Both fields travel inside the signature, so a stake that fails them would be
        // stored, played out and settled before the node refused the transfer.
        assertEquals(
            "The node would refuse this transfer: it needs a gas limit of at least 81475, and these terms say " +
                "21000. Nothing was signed.",
            base.copy(gasLimit = 21_000).problem(nowSeconds = now),
        )
        assertEquals(
            "The node would refuse this transfer: the fee for 100 base units is at least 1, and these terms say " +
                "0. Nothing was signed.",
            base.copy(fee = 0).problem(nowSeconds = now),
        )
    }

    /**
     * The floor is the node's own arithmetic, pinned here so a change in the ledger's gas model fails in a unit test
     * rather than in a collected charge:
     *
     * `21 000` base + `50 000` for the Groth16 proof the node attaches to every transfer + `10 000` nullifier +
     * `(64 + 64 + 4 627) / 10` for the two addresses and the Dilithium-5 signature.
     */
    @Test
    fun theLedgerFloorForAStakeIsPinned() {
        assertEquals(81_475L, requiredTransferGas())
        assertEquals(1L, minimumTransferFee(100))
        assertEquals(1L, minimumTransferFee(0))
        assertEquals(100L, minimumTransferFee(10_000))
    }

    /**
     * A retry is the same bytes. The nonce and the deadline are fixed before anything is signed, so building the
     * payload twice cannot produce a second authority over the same wallet — which is what the one-stake-per-match
     * rule would refuse anyway, but a phone must not ask the service to.
     */
    @Test
    fun aPayloadBuiltTwiceIsTheSameBytes() {
        val request = request()
        val first = MatchStake.payload(request, transfer(), "ab".repeat(16), "cd".repeat(16), Sha3Reference::sha3_256)
        val second = MatchStake.payload(request, transfer(), "ab".repeat(16), "cd".repeat(16), Sha3Reference::sha3_256)
        assertEquals(first, second)
        assertEquals(PINNED_ENVELOPE_HASH, first.envelopeHashHex)
        assertEquals(nonce, first.nonce)
        assertEquals(expiresAt, first.expiresAt)
        assertEquals(100, first.amountUnits)
        // And the body a retry sends is the same body, key for key.
        val body = bodyOf(first)
        assertEquals(8, body.length())
        assertEquals(
            setOf("payer", "payee", "amount_units", "nonce", "expires_at", "envelope_hash", "envelope", "proof"),
            body.keys().asSequence().toSet(),
        )
        assertEquals(payer, body.getString("payer"))
        assertEquals(payee, body.getString("payee"))
        assertEquals(100L, body.getLong("amount_units"))
        assertEquals(nonce, body.getString("nonce"))
        assertEquals(expiresAt, body.getLong("expires_at"))
        assertEquals(first.envelopeHashHex, body.getString("envelope_hash"))
        assertEquals(first.envelopeHex, body.getString("envelope"))
        assertEquals(PINNED_ENVELOPE, hexToString(first.envelopeHex))
        assertEquals("ab".repeat(16), body.getJSONObject("proof").getString("public_key"))
        assertEquals("cd".repeat(16), body.getJSONObject("proof").getString("signature"))
    }

    private fun request() = MatchStakeRequest(
        matchId = match,
        payer = payer,
        payee = payee,
        transferNonce = 7,
        transferTimestamp = 1_800_000_000,
        fee = 10,
        gasLimit = 100_000,
        gasPrice = 1,
        nonce = nonce,
        expiresAt = expiresAt,
    )

    private fun bodyOf(payload: cc.ultranet.ultraverse.wallet.MatchStakePayload) = matchStakeBody(
        payer = payload.payer,
        payee = payload.payee,
        amountUnits = payload.amountUnits,
        nonce = payload.nonce,
        expiresAt = payload.expiresAt,
        envelopeHex = payload.envelopeHex,
        envelopeHashHex = payload.envelopeHashHex,
        publicKeyHex = payload.publicKeyHex,
        signatureHex = payload.signatureHex,
    )

    private fun hex(value: String): ByteArray {
        require(value.length % 2 == 0)
        return ByteArray(value.length / 2) { index ->
            value.substring(index * 2, index * 2 + 2).toInt(16).toByte()
        }
    }

    private fun hexToString(value: String): String = String(hex(value), Charsets.UTF_8)

    private companion object {
        const val PINNED_ENVELOPE =
            "{\"sender\":\"1111111111111111111111111111111111111111111111111111111111111111\",\"sender_public_key\":[17,17,17],\"recipient\":\"2222222222222222222222222222222222222222222222222222222222222222\",\"amount\":100,\"fee\":10,\"nonce\":7,\"timestamp\":1800000000,\"nullifier\":[34,34],\"gas_limit\":100000,\"gas_price\":1,\"signature\":[51,51,51,51],\"chain_id\":0,\"version\":1}"
        const val PINNED_ENVELOPE_HASH =
            "aa9a50356d35e58947e230d77468e5cdc1435a57015a270a3e7797cadd80a4ce"
        const val PINNED_STAKE_DIGEST =
            "d5d9c6c397ebddf5d28f55ead675a40d5a673225a3da914a36abede9a4597638"
        const val PINNED_PREIMAGE_HEX =
            "556c7472614e65742f6d617463682d7374616b652f7631100000006162636465663031323334353637383940" +
            "0000003131313131313131313131313131313131313131313131313131313131313131313131313131313131" +
            "3131313131313131313131313131313131313131313131400000003232323232323232323232323232323232" +
            "3232323232323232323232323232323232323232323232323232323232323232323232323232323232323232" +
            "3232326400000000000000100000006162636465663031323334353637383900d2496b00000000aa9a50356d" +
            "35e58947e230d77468e5cdc1435a57015a270a3e7797cadd80a4ce"
    }
}
