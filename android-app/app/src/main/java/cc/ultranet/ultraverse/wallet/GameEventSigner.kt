package cc.ultranet.ultraverse.wallet

import java.io.ByteArrayOutputStream
import java.nio.charset.StandardCharsets

/**
 * The canonical bytes of a game event — a resignation, or a draw both players agree — and the signature
 * over them.
 *
 * This is the client half of `src/games/event.rs`. The node hashes these same bytes and verifies the
 * digest with the same Dilithium5 primitive; the two implementations are pinned against one hex vector on
 * each side (`GameEventSignerTest` here, `the_canonical_bytes_are_pinned_for_the_clients` there), so a
 * change to the encoding has to be made in both places, deliberately, before either client is believed.
 *
 * [preimage] and [stateCommitmentPreimage] are pure: they are the part that must match byte for byte, and a
 * JVM test can compare them without the native library. Only [digest], [stateCommitment] and [sign] need it.
 */
internal object GameEventSigner {

    const val DOMAIN = "UltraNet/game-event/v1"
    const val STATE_DOMAIN = "UltraNet/game-state/v1"
    const val MATCH_DOMAIN = "UltraNet/game-match/v1"
    /** The declaration that names the ruleset it is played under, `matches.rs`. */
    const val MATCH_DOMAIN_V2 = "UltraNet/game-match/v2"
    const val STAKE_DOMAIN = "UltraNet/match-stake/v1"
    const val START_DOMAIN = "UltraNet/game-start/v1"
    const val MOVE_DOMAIN = "UltraNet/game-move/v1"

    /** What a PvP win is worth: the same 100 base units every chess win is worth, in every mode. */
    const val STAKE_UNITS = 100L

    /** The longest a stake may stay claimable. An authority to take money that survives for a year is not one. */
    const val STAKE_MAX_LIFETIME_SECONDS = 24 * 3_600L

    /**
     * The event that ends a game at the point the board reached.
     *
     * A resignation gives up a game that is still running; a result reports one the referee already finished, and the
     * service refuses a result that was not played on the transcript it holds. One signature either way.
     */
    const val RESULT = "result"

    const val RESIGN = "resign"
    const val DRAW_AGREED = "draw_agreed"

    /** No wallet on that side. A computer opponent has none; a signature can never be produced for it. */
    const val NO_WALLET = "0000000000000000000000000000000000000000000000000000000000000000"

    private val ADDRESS = Regex("^[0-9a-f]{64}$")
    /** A registry game id is 32 hex characters — half an address, and a different pattern. */
    private val GAME_ID = Regex("^[0-9a-f]{32}$")
    private val NONCE = Regex("^[0-9a-f]{16,64}$")
    private val MATCH = Regex("^[a-z0-9_-]{16,64}$")
    /** A ply as the service reads it: two squares, and a promotion piece only when there is one. */
    private val UCI = Regex("^[a-h][1-8][a-h][1-8][qrbn]?$")

    /** One signature: the public key it belongs to, and the signature itself, both as the wire wants them. */
    data class SignedEvent(val publicKeyHex: String, val signatureHex: String)

    /**
     * The bytes both players sign, before hashing.
     *
     * ```text
     * "UltraNet/game-event/v1"
     *   || u32le(len) || kind        "resign" | "draw_agreed"
     *   || u32le(len) || gameId
     *   || u32le(chainId)
     *   || u32le(len) || matchId
     *   || stateCommitment           32 bytes
     *   || u32le(len) || white
     *   || u32le(len) || black
     *   || u8(side)                  "resign" only: 0 white, 1 black
     *   || u32le(len) || nonce
     *   || u64le(timestamp)
     * ```
     */
    fun preimage(
        kind: String,
        gameId: String,
        chainId: Int,
        matchId: String,
        stateCommitment: ByteArray,
        white: String,
        black: String,
        side: Int,
        nonce: String,
        timestamp: Long,
    ): ByteArray {
        require(kind == RESULT || kind == RESIGN || kind == DRAW_AGREED) {
            "That is not a game event this app can sign."
        }
        require(GAME_ID.matches(gameId)) { "The game id must be 32 lowercase hexadecimal characters." }
        require(chainId > 0) { "The chain id must be positive." }
        require(MATCH.matches(matchId)) { "The match id must be 16 to 64 of a-z, 0-9, - and _." }
        require(stateCommitment.size == 32) { "A state commitment is 32 bytes." }
        require(ADDRESS.matches(white) && ADDRESS.matches(black)) {
            "Both player addresses must be 64 lowercase hexadecimal characters."
        }
        require(white != black) { "The two players must be different addresses." }
        require(side == 0 || side == 1) { "The resigning side is white or black." }
        if (kind == DRAW_AGREED) require(side == 0) { "A draw agreement carries no side." }
        require(NONCE.matches(nonce)) { "The nonce must be 16 to 64 lowercase hexadecimal characters." }
        require(timestamp >= 0) { "The timestamp must not be negative." }

        val out = ByteArrayOutputStream(320)
        out.write(DOMAIN.toByteArray(StandardCharsets.UTF_8))
        for (part in listOf(kind, gameId)) {
            out.write(u32(part.length))
            out.write(part.toByteArray(StandardCharsets.UTF_8))
        }
        out.write(u32(chainId))
        out.write(u32(matchId.length))
        out.write(matchId.toByteArray(StandardCharsets.UTF_8))
        out.write(stateCommitment)
        for (part in listOf(white, black)) {
            out.write(u32(part.length))
            out.write(part.toByteArray(StandardCharsets.UTF_8))
        }
        // The side byte is in every message that names an acting side — a resignation and a result alike. It was
        // written for a resignation only, so a `result` message was one byte shorter than the service's and its
        // signature could never verify: the canonical pin missed it because its pin is a resignation.
        if (kind != DRAW_AGREED) out.write(side)
        out.write(u32(nonce.length))
        out.write(nonce.toByteArray(StandardCharsets.UTF_8))
        out.write(u64(timestamp))
        return out.toByteArray()
    }

    /**
     * The bytes a player signs to declare a match: the counterpart of `src/games/matches.rs`.
     *
     * ```text
     * "UltraNet/game-match/v1"
     *   || u32le(len) || gameId
     *   || u32le(chainId)
     *   || u32le(len) || matchId
     *   || u32le(len) || white
     *   || u32le(len) || black
     *   || u32le(len) || nonce
     *   || u64le(timestamp)
     * ```
     *
     * Both players sign this same shape — each with their own nonce and timestamp — and a match between two
     * wallets is only open once both have. Against a computer, one side is [NO_WALLET] and one signature is
     * enough, because nothing can sign for an address no key hashes to.
     *
     * **[mode] is the difference between the two domains.** Null is `UltraNet/game-match/v1`, which is Classic by
     * definition; a ruleset is `UltraNet/game-match/v2`, which carries it after the players:
     *
     * ```text
     * "UltraNet/game-match/v2"
     *   || u32le(len) || gameId
     *   || u32le(chainId)
     *   || u32le(len) || matchId
     *   || u32le(len) || white
     *   || u32le(len) || black
     *   || u32le(len) || mode        "classic" or "anti"
     *   || u32le(len) || nonce
     *   || u64le(timestamp)
     * ```
     *
     * Two domains rather than one message with an optional tail, so a signature a client already knows how to build
     * can never be read as agreeing to a ruleset it does not name.
     */
    fun matchPreimage(
        gameId: String,
        chainId: Int,
        matchId: String,
        white: String,
        black: String,
        nonce: String,
        timestamp: Long,
        mode: String? = null,
    ): ByteArray {
        require(GAME_ID.matches(gameId)) { "The game id must be 32 lowercase hexadecimal characters." }
        require(chainId > 0) { "The chain id must be positive." }
        require(MATCH.matches(matchId)) { "The match id must be 16 to 64 of a-z, 0-9, - and _." }
        require(ADDRESS.matches(white) && ADDRESS.matches(black)) {
            "Both player addresses must be 64 lowercase hexadecimal characters."
        }
        require(white != black) { "The two players must be different addresses." }
        require(NONCE.matches(nonce)) { "The nonce must be 16 to 64 lowercase hexadecimal characters." }
        require(timestamp >= 0) { "The timestamp must not be negative." }
        require(mode == null || mode == "classic" || mode == "anti") {
            "A networked match is played under classic or anti; $mode is not a ruleset one may be declared under."
        }

        val out = ByteArrayOutputStream(256)
        val domain = if (mode == null) MATCH_DOMAIN else MATCH_DOMAIN_V2
        out.write(domain.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(gameId.length))
        out.write(gameId.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(chainId))
        out.write(u32(matchId.length))
        out.write(matchId.toByteArray(StandardCharsets.UTF_8))
        for (part in listOfNotNull(white, black, mode, nonce)) {
            out.write(u32(part.length))
            out.write(part.toByteArray(StandardCharsets.UTF_8))
        }
        out.write(u64(timestamp))
        return out.toByteArray()
    }

    /** The digest a player signs to declare a match. */
    fun matchDigest(
        gameId: String,
        chainId: Int,
        matchId: String,
        white: String,
        black: String,
        nonce: String,
        timestamp: Long,
        mode: String? = null,
    ): ByteArray =
        NativeDilithium.sha3_256(matchPreimage(gameId, chainId, matchId, white, black, nonce, timestamp, mode))

    /**
     * The bytes a payer signs to stake a match: the counterpart of `matches::stake_digest`.
     *
     * ```text
     * "UltraNet/match-stake/v1"
     *   || u32le(len) || matchId
     *   || u32le(len) || payer
     *   || u32le(len) || payee
     *   || u64le(amountUnits)        exactly [STAKE_UNITS]
     *   || u32le(len) || nonce
     *   || u64le(expiresAt)
     *   || envelopeHash              32 bytes: SHA3-256 of the transfer's own bytes
     * ```
     *
     * The transfer is signed first, by the same wallet; its bytes are what [envelopeHash] commits to. Writing
     * that hash into the digest is what stops a substitution: a service that swapped in a transfer with the same
     * recipient and amount but a larger fee would have nothing whose hash it could reproduce, so it could not
     * send it. The service cannot re-sign a player's money, so the stake is the only authority it has.
     */
    fun stakePreimage(
        matchId: String,
        payer: String,
        payee: String,
        amountUnits: Long,
        nonce: String,
        expiresAt: Long,
        envelopeHash: ByteArray,
    ): ByteArray {
        require(MATCH.matches(matchId)) { "The match id must be 16 to 64 of a-z, 0-9, - and _." }
        require(ADDRESS.matches(payer) && ADDRESS.matches(payee)) {
            "Both sides of a stake must be 64 lowercase hexadecimal addresses."
        }
        require(payer != payee) { "A wallet cannot stake against itself." }
        require(payee != NO_WALLET) { "A machine has no wallet to charge, so it cannot be staked against." }
        require(amountUnits == STAKE_UNITS) { "A PvP stake is exactly $STAKE_UNITS base units." }
        require(NONCE.matches(nonce)) { "The nonce must be 16 to 64 lowercase hexadecimal characters." }
        require(expiresAt > 0) { "A stake needs a deadline." }
        require(envelopeHash.size == 32) { "A stake commits to a 32-byte envelope hash." }

        val out = ByteArrayOutputStream(256)
        out.write(STAKE_DOMAIN.toByteArray(StandardCharsets.UTF_8))
        for (part in listOf(matchId, payer, payee)) {
            out.write(u32(part.length))
            out.write(part.toByteArray(StandardCharsets.UTF_8))
        }
        out.write(u64(amountUnits))
        out.write(u32(nonce.length))
        out.write(nonce.toByteArray(StandardCharsets.UTF_8))
        out.write(u64(expiresAt))
        out.write(envelopeHash)
        return out.toByteArray()
    }

    /**
     * The digest a payer signs over a stake.
     *
     * The hasher is a parameter so a JVM test can prove the pinned vector without the native library: SHA3-256
     * is the only step here that needs it, and the bytes above are the part that has to match the node.
     */
    fun stakeDigest(
        matchId: String,
        payer: String,
        payee: String,
        amountUnits: Long,
        nonce: String,
        expiresAt: Long,
        envelopeHash: ByteArray,
        hash: (ByteArray) -> ByteArray = { NativeDilithium.sha3_256(it) },
    ): ByteArray = hash(stakePreimage(matchId, payer, payee, amountUnits, nonce, expiresAt, envelopeHash))

    /** The bytes the commitment is taken over: the exact payload the referee will replay. */
    fun stateCommitmentPreimage(gameId: String, chainId: Int, matchId: String, payload: ByteArray): ByteArray {
        require(GAME_ID.matches(gameId)) { "The game id must be 32 lowercase hexadecimal characters." }
        require(MATCH.matches(matchId)) { "The match id must be 16 to 64 of a-z, 0-9, - and _." }
        val out = ByteArrayOutputStream(payload.size + 128)
        out.write(STATE_DOMAIN.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(gameId.length))
        out.write(gameId.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(chainId))
        out.write(u32(matchId.length))
        out.write(matchId.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(payload.size))
        out.write(payload)
        return out.toByteArray()
    }

    /**
     * The bytes a player signs to begin a staked game — `src/games/matches.rs`, `start_preimage`.
     *
     * ```text
     * "UltraNet/game-start/v1"
     *   || u32le(len) || gameId
     *   || u32le(chainId)
     *   || u32le(len) || matchId
     *   || u32le(len) || nonce
     *   || u64le(timestamp)
     * ```
     *
     * No players: which wallets may begin a match is a fact about the match the service holds, not something a
     * message can claim. Pure, so a JVM test pins the digest against the server's own vector.
     */
    fun startPreimage(gameId: String, chainId: Int, matchId: String, nonce: String, timestamp: Long): ByteArray {
        require(GAME_ID.matches(gameId)) { "a game id is 32 lowercase hex characters" }
        require(MATCH.matches(matchId)) { "a match id is 16..64 of [a-z0-9_-]" }
        require(NONCE.matches(nonce)) { "a nonce is 16..64 lowercase hex characters" }
        val out = ByteArrayOutputStream()
        out.write(START_DOMAIN.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(gameId.length))
        out.write(gameId.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(chainId))
        out.write(u32(matchId.length))
        out.write(matchId.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(nonce.length))
        out.write(nonce.toByteArray(StandardCharsets.UTF_8))
        out.write(u64(timestamp))
        return out.toByteArray()
    }

    /** The digest a wallet signs to begin a game: SHA3-256 over [startPreimage]. */
    fun startDigest(gameId: String, chainId: Int, matchId: String, nonce: String, timestamp: Long): ByteArray =
        NativeDilithium.sha3_256(startPreimage(gameId, chainId, matchId, nonce, timestamp))

    /**
     * The bytes a player signs for one ply — `src/games/transcript.rs`, `move_preimage`.
     *
     * ```text
     * "UltraNet/game-move/v1"
     *   || u32le(len) || gameId
     *   || u32le(chainId)
     *   || u32le(len) || matchId
     *   || u32le(ply)               white moves on the odd plies
     *   || u32le(len) || move       UCI: e2e4, or e7e8q
     *   || u32le(len) || nonce
     *   || u64le(timestamp)
     * ```
     *
     * The ply is inside the signature, so the same move at another ply is another signature and a recorded ply
     * cannot be re-pointed at a different moment in the game.
     */
    fun movePreimage(
        gameId: String,
        chainId: Int,
        matchId: String,
        ply: Int,
        move: String,
        nonce: String,
        timestamp: Long,
    ): ByteArray {
        require(GAME_ID.matches(gameId)) { "a game id is 32 lowercase hex characters" }
        require(MATCH.matches(matchId)) { "a match id is 16..64 of [a-z0-9_-]" }
        require(ply in 1..512) { "a ply is between 1 and 512" }
        require(UCI.matches(move)) { "a move is UCI: e2e4, or e7e8q" }
        require(NONCE.matches(nonce)) { "a nonce is 16..64 lowercase hex characters" }
        val out = ByteArrayOutputStream()
        out.write(MOVE_DOMAIN.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(gameId.length))
        out.write(gameId.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(chainId))
        out.write(u32(matchId.length))
        out.write(matchId.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(ply))
        out.write(u32(move.length))
        out.write(move.toByteArray(StandardCharsets.UTF_8))
        out.write(u32(nonce.length))
        out.write(nonce.toByteArray(StandardCharsets.UTF_8))
        out.write(u64(timestamp))
        return out.toByteArray()
    }

    /** The digest a wallet signs for one ply: SHA3-256 over [movePreimage]. */
    fun moveDigest(
        gameId: String,
        chainId: Int,
        matchId: String,
        ply: Int,
        move: String,
        nonce: String,
        timestamp: Long,
    ): ByteArray = NativeDilithium.sha3_256(movePreimage(gameId, chainId, matchId, ply, move, nonce, timestamp))

    /** The commitment the players sign: SHA3-256 over [stateCommitmentPreimage]. */
    fun stateCommitment(gameId: String, chainId: Int, matchId: String, payload: ByteArray): ByteArray =
        NativeDilithium.sha3_256(stateCommitmentPreimage(gameId, chainId, matchId, payload))

    /** The digest a wallet signs, which is what the service verifies. */
    fun digest(
        kind: String,
        gameId: String,
        chainId: Int,
        matchId: String,
        stateCommitment: ByteArray,
        white: String,
        black: String,
        side: Int,
        nonce: String,
        timestamp: Long,
    ): ByteArray = NativeDilithium.sha3_256(
        preimage(kind, gameId, chainId, matchId, stateCommitment, white, black, side, nonce, timestamp),
    )

    /**
     * Sign one event with the wallet's own key. The seed is the caller's to wipe: this never copies it out
     * of the caller's hands and never stores it.
     */
    fun sign(
        seed: ByteArray,
        kind: String,
        gameId: String,
        chainId: Int,
        matchId: String,
        stateCommitment: ByteArray,
        white: String,
        black: String,
        side: Int,
        nonce: String,
        timestamp: Long,
    ): SignedEvent {
        val digest = digest(kind, gameId, chainId, matchId, stateCommitment, white, black, side, nonce, timestamp)
        return try {
            SignedEvent(
                publicKeyHex = NativeDilithium.publicKey(seed).let { bytes ->
                    try {
                        toHex(bytes)
                    } finally {
                        bytes.fill(0)
                    }
                },
                signatureHex = NativeDilithium.sign(seed, digest).let { bytes ->
                    try {
                        toHex(bytes)
                    } finally {
                        bytes.fill(0)
                    }
                },
            )
        } finally {
            digest.fill(0)
        }
    }

    fun toHex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    private fun u32(value: Int): ByteArray = ByteArray(4) { index -> ((value ushr (8 * index)) and 0xFF).toByte() }

    private fun u64(value: Long): ByteArray = ByteArray(8) { index -> ((value ushr (8 * index)) and 0xFF).toByte() }
}
