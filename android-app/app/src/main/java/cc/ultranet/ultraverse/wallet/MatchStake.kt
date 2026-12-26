package cc.ultranet.ultraverse.wallet

import java.nio.charset.StandardCharsets

/**
 * A PvP stake, as the phone holds it: the transfer the wallet signed in advance, and the proving terms.
 *
 * This is the client half of `src/games/matches.rs` and of `website/src/lib/match-stake.ts`. A PvP win is not
 * paid from a pool — the money moves from the loser's wallet to the winner's, by a transfer the payer signed
 * before the game — so the service holds no key, only these bytes. Two things follow, and both are structural
 * here rather than promised:
 *
 * 1. **The envelope is written once, in one order.** Its SHA3-256 is what the stake commits to, so the text has to
 *    be reproducible: [envelopeJson] is hand-written in the field order `serde_json` produces, because `JSONObject`
 *    on this runtime orders its keys by hash map while the AOSP one orders them by insertion. Two clients hashing
 *    "the same" transfer must not disagree about what its bytes are.
 * 2. **Nothing is regenerated on a retry.** [MatchStakePayload] carries every byte it will send, and the nonce and
 *    the deadline are fixed before the transfer is signed. A second signature over a fresh nonce would be a
 *    second authority over the same wallet, which is exactly what the one-stake-per-match rule forbids.
 *
 * Nothing here touches a key. The transfer is signed by `WalletController`, the digest by `GameEventSigner`.
 */
/**
 * `Transaction::calculate_gas()` for the transfer a stake is, from the parts this app owns.
 *
 * The node makes a Groth16 proof for every L1 transfer it accepts (`api.rs`, `add_transaction`), so 50 000 of gas
 * are charged even though the phone never sends a proof. The rest is 21 000 base, 10 000 for the nullifier, and the
 * signer, recipient and Dilithium-5 signature divided by ten. For a 64-character address and a 4 627-byte signature
 * that is 81 475 — the number the node demanded when an envelope signed with 21 000 was first sent for real.
 */
internal const val TRANSFER_BASE_GAS = 21_000L
internal const val TRANSFER_ZK_GAS = 50_000L
internal const val TRANSFER_NULLIFIER_GAS = 10_000L

/** The smallest gas limit the node will mine for this transfer. Below it the envelope is dead on arrival. */
internal fun requiredTransferGas(
    signatureBytes: Int = DILITHIUM_SIGNATURE_BYTES,
    addressBytes: Int = 64,
): Long = TRANSFER_BASE_GAS + TRANSFER_ZK_GAS + TRANSFER_NULLIFIER_GAS +
    (2 * addressBytes + signatureBytes) / 10

/** `UltraBlockchain::minimum_transfer_fee`, for the amount this stake moves. */
internal fun minimumTransferFee(amountUnits: Long): Long = maxOf(1L, amountUnits / 100)

internal data class MatchStakeRequest(
    val matchId: String,
    val payer: String,
    val payee: String,
    /** The wallet's own account nonce for the transfer inside the envelope. */
    val transferNonce: Long,
    val transferTimestamp: Long,
    val fee: Long,
    val gasLimit: Long,
    val gasPrice: Long,
    /** Fixed before signing, by the caller, and never chosen twice for one stake. */
    val nonce: String,
    val expiresAt: Long,
    val amountUnits: Long = GameEventSigner.STAKE_UNITS,
) {
    /** The rules the service and the ledger apply, so a phone is told which one it hit before it signs. */
    fun problem(nowSeconds: Long = System.currentTimeMillis() / 1_000L): String? = when {
        amountUnits != GameEventSigner.STAKE_UNITS ->
            "A PvP stake is exactly ${GameEventSigner.STAKE_UNITS} base units."
        payer == payee -> "A wallet cannot stake against itself."
        payee == GameEventSigner.NO_WALLET -> "A machine has no wallet to charge."
        !Regex("^[0-9a-f]{16,64}$").matches(nonce) ->
            "A stake nonce is 16 to 64 lowercase hexadecimal characters."
        // The two rules below are the ledger's, not the service's, and the service cannot repair them afterwards:
        // both fields travel inside the signed envelope, so a stake that fails them is stored, played, settled and
        // then refused by the node — with the stake marked used and the money still in the payer's wallet.
        gasLimit < requiredTransferGas() ->
            "The node would refuse this transfer: it needs a gas limit of at least ${requiredTransferGas()}, and " +
                "these terms say $gasLimit. Nothing was signed."
        fee < minimumTransferFee(amountUnits) ->
            "The node would refuse this transfer: the fee for $amountUnits base units is at least " +
                "${minimumTransferFee(amountUnits)}, and these terms say $fee. Nothing was signed."
        expiresAt <= nowSeconds -> "That deadline has passed, so the transfer could never be used."
        expiresAt > nowSeconds + GameEventSigner.STAKE_MAX_LIFETIME_SECONDS ->
            "A stake may not outlive the next 24 hours."
        else -> null
    }
}

/**
 * Everything one stake will ever send. Built once; sending it twice sends the same bytes, which is what makes a
 * retry safe after an interrupted answer.
 */
internal data class MatchStakePayload(
    val matchId: String,
    val payer: String,
    val payee: String,
    val amountUnits: Long,
    val nonce: String,
    val expiresAt: Long,
    /** The signed transfer, hex — the exact bytes the service stores and later submits. */
    val envelopeHex: String,
    /** SHA3-256 of those bytes, hex. The stake is signed over this. */
    val envelopeHashHex: String,
    val publicKeyHex: String,
    val signatureHex: String,
)

internal object MatchStake {

    /**
     * The signed transfer as JSON, in the order `serde_json` writes `SignedTransferRequest` — the same string the
     * Web client builds, so the same transfer hashes to the same 32 bytes on either side.
     *
     * Hand-written rather than assembled from `JSONObject`: org.json on Android keeps insertion order and the JVM
     * copy keeps none, so a body built that way would be reproducible on the phone and not in a test. Every field
     * here is a validated address, a number, or a byte array, so there is nothing to escape.
     */
    fun envelopeJson(transfer: SignedTransfer): String = buildString(8_192) {
        append("{\"sender\":\"").append(transfer.sender).append('"')
        append(",\"sender_public_key\":")
        appendBytes(transfer.senderPublicKey)
        append(",\"recipient\":\"").append(transfer.recipient).append('"')
        append(",\"amount\":").append(transfer.amount)
        append(",\"fee\":").append(transfer.fee)
        append(",\"nonce\":").append(transfer.nonce)
        append(",\"timestamp\":").append(transfer.timestamp)
        append(",\"nullifier\":")
        appendBytes(transfer.nullifier)
        append(",\"gas_limit\":").append(transfer.gasLimit)
        append(",\"gas_price\":").append(transfer.gasPrice)
        append(",\"signature\":")
        appendBytes(transfer.signature)
        append(",\"chain_id\":").append(transfer.chainId)
        append(",\"version\":").append(transfer.version)
        append('}')
    }

    fun envelopeBytes(transfer: SignedTransfer): ByteArray =
        envelopeJson(transfer).toByteArray(StandardCharsets.UTF_8)

    fun envelopeHex(transfer: SignedTransfer): String = GameEventSigner.toHex(envelopeBytes(transfer))

    /**
     * The payload, from a transfer the wallet already signed and the hash of exactly those bytes.
     *
     * The hash is a parameter rather than computed here because the caller has to sign over it first: one
     * authority, made over one set of bytes. [envelopeHex] is derived from the same transfer, so the bytes hashed
     * and the bytes sent cannot be two different transfers.
     */
    fun payloadOf(
        request: MatchStakeRequest,
        transfer: SignedTransfer,
        envelopeHash: ByteArray,
        publicKeyHex: String,
        signatureHex: String,
    ): MatchStakePayload {
        require(envelopeHash.size == 32) { "A stake commits to a 32-byte envelope hash." }
        return MatchStakePayload(
            matchId = request.matchId,
            payer = request.payer,
            payee = request.payee,
            amountUnits = request.amountUnits,
            nonce = request.nonce,
            expiresAt = request.expiresAt,
            envelopeHex = envelopeHex(transfer),
            envelopeHashHex = GameEventSigner.toHex(envelopeHash),
            publicKeyHex = publicKeyHex,
            signatureHex = signatureHex,
        )
    }

    /** The same payload, hashing the transfer here — for a caller that has not hashed it yet. */
    fun payload(
        request: MatchStakeRequest,
        transfer: SignedTransfer,
        publicKeyHex: String,
        signatureHex: String,
        hash: (ByteArray) -> ByteArray = { NativeDilithium.sha3_256(it) },
    ): MatchStakePayload {
        val bytes = envelopeBytes(transfer)
        val envelopeHash = try {
            hash(bytes)
        } finally {
            bytes.fill(0)
        }
        return try {
            payloadOf(request, transfer, envelopeHash, publicKeyHex, signatureHex)
        } finally {
            envelopeHash.fill(0)
        }
    }

    private fun StringBuilder.appendBytes(bytes: ByteArray): StringBuilder {
        append('[')
        for (index in bytes.indices) {
            if (index > 0) append(',')
            append(bytes[index].toInt() and 0xFF)
        }
        return append(']')
    }
}
