package cc.ultranet.ultraverse.wallet

import java.io.ByteArrayOutputStream
import java.nio.charset.StandardCharsets
import java.security.SecureRandom

/** The two fields a `pool-fund` claim signs, plus the chain they are about. */
internal data class PoolFundingRequest(
    val chainId: Int,
    /** The **runtime** game id, never the catalog listing id: a pool is keyed by the row the reward path uses. */
    val gameId: String,
    val txHash: String,
)

/** The two identities a chess link joins. */
internal data class GameIdentityRequest(
    val chainId: Int,
    val listingId: String,
    val runtimeId: String,
)

/**
 * A signed claim, carrying every field that was signed.
 *
 * The request body is assembled from this object rather than from the screen, so the fields the service re-digests
 * are the fields that were signed. Two values travelling separately is how a proof ends up authorising a different
 * game than the one the operator was looking at.
 */
internal data class PoolFundingProof(
    val chainId: Int,
    val gameId: String,
    val txHash: String,
    val nonce: String,
    val timestamp: Long,
    val publicKeyHex: String,
    val signatureHex: String,
)

/** A signed identity link, carrying every field that was signed. */
internal data class GameIdentityProof(
    val chainId: Int,
    val listingId: String,
    val runtimeId: String,
    val nonce: String,
    val timestamp: Long,
    val publicKeyHex: String,
    val signatureHex: String,
)

/**
 * The owner-signed proofs behind the two game-administration actions this app can perform: recording the transfer
 * that funded a game's reward pool, and linking the chess listing to its built-in runtime.
 *
 * This is the client half of two service functions that deliberately **do not share a layout**:
 *
 * ```text
 * pool-fund       "UltraNet/game-admin/v1"                 (catalog::admin_digest)
 *                   || u32le(len) || "pool-fund"
 *                   || u32le(chain_id)                     the chain, straight after the action
 *                   || u32le(len) || game_id
 *                   || u32le(len) || tx_hash               the v1 "name" field
 *                   || u32le(len) || ""                    description
 *                   || u32le(len) || ""                    status
 *                   || u32le(len) || nonce
 *                   || u64le(timestamp)
 *
 * game-identity   "UltraNet/game-identity/v1"              (identity::identity_digest)
 *                   || u32le(len) || listing_id
 *                   || u32le(len) || runtime_id
 *                   || u32le(len) || nonce
 *                   || u32le(chain_id)                     after the three strings, not before them
 *                   || u64le(timestamp)
 * ```
 *
 * The chain id moves between the two, and identity carries no action word. A writer shared by both would place it
 * in one spot for both shapes and produce a digest the service rejects as `ProofInvalid` — the same code it returns
 * for a bad signature — so the mistake would look like a wrong key. Hence one function per layout, each carrying
 * its own diagram and its own `require`.
 *
 * [poolFundingPreimage] and [gameIdentityPreimage] are pure and a JVM test can compare them without the native
 * library; only [digest] needs it.
 */
internal object AdminProofSigner {

    const val ADMIN_DOMAIN = "UltraNet/game-admin/v1"
    const val IDENTITY_DOMAIN = "UltraNet/game-identity/v1"
    const val ACTION_POOL_FUND = "pool-fund"

    /** A registry game id, and also a catalog listing id: 32 lowercase hex characters. */
    private val REGISTRY_ID = Regex("^[0-9a-f]{32}$")

    private val TX_HASH = Regex("^[0-9a-f]{64}$")

    /**
     * 16 to 64 lowercase hex characters, the shape `catalog::check_nonce` accepts. The app generates 32 — sixteen
     * random bytes — but a stricter rule here than the service's would refuse a nonce the service would take.
     */
    private val NONCE = Regex("^[0-9a-f]{16,64}$")

    /** An address: 64 lowercase hex characters, the shape every owner field on the wire takes. */
    private val ADDRESS = Regex("^[0-9a-f]{64}$")

    private val random = SecureRandom()

    /**
     * The bytes a `pool-fund` claim signs.
     *
     * Every refusal names its own field. The service answers `ProofInvalid` for a malformed nonce, a stale
     * timestamp and a bad signature alike, so this is the only place the operator can be told which one it was.
     */
    fun poolFundingPreimage(request: PoolFundingRequest, nonce: String, timestamp: Long): ByteArray {
        require(REGISTRY_ID.matches(request.gameId)) {
            "The pool's game id must be 32 lowercase hexadecimal characters (the runtime id, not the listing)."
        }
        require(TX_HASH.matches(request.txHash)) {
            "The transaction hash must be 64 lowercase hexadecimal characters."
        }
        require(request.chainId > 0) { "The chain id must be an AppChain, not the L1." }
        require(NONCE.matches(nonce)) { "The nonce must be 16 to 64 lowercase hexadecimal characters." }
        require(timestamp >= 0) { "The timestamp must not be negative." }

        val out = ByteArrayOutputStream(200)
        out.write(ADMIN_DOMAIN.toByteArray(StandardCharsets.UTF_8))
        writeLp(out, ACTION_POOL_FUND)
        out.write(u32(request.chainId))
        writeLp(out, request.gameId)
        writeLp(out, request.txHash)
        // The v1 digest has five string slots and this action uses three: name is the transaction hash, and the
        // description and status are present and empty. Omitting them would shorten the preimage, not save space.
        writeLp(out, "")
        writeLp(out, "")
        writeLp(out, nonce)
        out.write(u64(timestamp))
        return out.toByteArray()
    }

    /** The bytes an identity link signs. The chain id follows the three strings here, unlike [poolFundingPreimage]. */
    fun gameIdentityPreimage(request: GameIdentityRequest, nonce: String, timestamp: Long): ByteArray {
        require(REGISTRY_ID.matches(request.listingId)) {
            "The listing id must be 32 lowercase hexadecimal characters."
        }
        require(REGISTRY_ID.matches(request.runtimeId)) {
            "The runtime id must be 32 lowercase hexadecimal characters."
        }
        require(request.chainId > 0) { "The chain id must be an AppChain, not the L1." }
        require(NONCE.matches(nonce)) { "The nonce must be 16 to 64 lowercase hexadecimal characters." }
        require(timestamp >= 0) { "The timestamp must not be negative." }

        val out = ByteArrayOutputStream(160)
        out.write(IDENTITY_DOMAIN.toByteArray(StandardCharsets.UTF_8))
        for (part in listOf(request.listingId, request.runtimeId, nonce)) {
            writeLp(out, part)
        }
        out.write(u32(request.chainId))
        out.write(u64(timestamp))
        return out.toByteArray()
    }

    /** The digest either proof is made over. Needs the native library; [poolFundingPreimage] and its twin do not. */
    fun digest(preimage: ByteArray): ByteArray = NativeDilithium.sha3_256(preimage)

    /** A fresh 32-character nonce. Sixteen random bytes, because 16 is the shortest length the service accepts. */
    fun freshNonce(): String {
        val bytes = ByteArray(16)
        random.nextBytes(bytes)
        return try {
            GameEventSigner.toHex(bytes)
        } finally {
            bytes.fill(0)
        }
    }

    /**
     * The service's two owner rules, checked against the address a proof will carry, in the order the service
     * applies them.
     *
     * `authorize_digest` compares the signing address with the ledger's *current* chain owner, and
     * `link_chess_identity` then compares it a second time with the address that registered the listing. Both must
     * hold, and they are one wallet today — but they stop being one the moment chain #3 changes hands, which is why
     * the refusal names which of the two this wallet is not.
     *
     * The values come from JSON reads, so they are normalised first: a `0x` prefix or uppercase hex is the same
     * address, and refusing it would blame the operator for a formatting detail.
     */
    fun requireOwnerRoles(
        address: String,
        chainOwner: String,
        listingOwner: String?,
        chainLabel: String,
        subject: String,
    ) {
        val owner = normalise(chainOwner)
        require(ADDRESS.matches(owner)) {
            "The chain owner this app read is not an address. Reload the chain and try again."
        }
        check(owner == address) {
            "Only the current owner of $chainLabel may $subject. This wallet is $address."
        }
        if (listingOwner != null) {
            val registrant = normalise(listingOwner)
            require(ADDRESS.matches(registrant)) {
                "The listing's registrant this app read is not an address. Reload the listing and try again."
            }
            check(registrant == address) {
                "Only the address that registered this listing may $subject. This wallet is $address."
            }
        }
    }

    private fun normalise(value: String): String =
        value.trim().removePrefix("0x").removePrefix("0X").lowercase()

    private fun writeLp(out: ByteArrayOutputStream, part: String) {
        val bytes = part.toByteArray(StandardCharsets.UTF_8)
        out.write(u32(bytes.size))
        out.write(bytes)
    }

    private fun u32(value: Int): ByteArray = ByteArray(4) { index -> ((value ushr (8 * index)) and 0xFF).toByte() }

    private fun u64(value: Long): ByteArray = ByteArray(8) { index -> ((value ushr (8 * index)) and 0xFF).toByte() }
}
