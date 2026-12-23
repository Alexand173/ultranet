package cc.ultranet.ultraverse.ui.chess

import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.SignedGameMessage

/**
 * Ultra Chess on its AppChain: the registry game id and the chain its days are anchored to.
 *
 * The game id is `SHA3-256("UltraNet/registry-game-id/v1" ‖ "chess")`'s first sixteen bytes — the same
 * constant the node's `identity.rs` pins, not a display name. The chain is Ultra Chess's own AppChain; the
 * service refuses an event naming any other, so this is a fact about the game rather than a setting.
 */
internal const val CHESS_REGISTRY_ID = "530bc94d06453de7d659cf0c5ca53487"
internal const val CHESS_CHAIN_ID = 3

/** One match declaration on its way to the service. */
internal data class MatchDeclaration(
    val action: String,
    val gameId: String,
    val chainId: Int,
    val matchId: String,
    val white: String,
    val black: String,
    val nonce: String,
    val timestamp: Long,
    val publicKeyHex: String,
    val signatureHex: String,
)

/** One signed event on its way to the service. Kept separate from the declaration: they are two messages. */
internal data class EventSubmission(
    val gameId: String,
    val chainId: Int,
    val matchId: String,
    val kind: String,
    val side: Int,
    val payloadHex: String,
    val stateCommitmentHex: String,
    val white: String,
    val black: String,
    val nonce: String,
    val timestamp: Long,
    val proofs: List<Pair<String, String>>,
)

/**
 * Resigning a game, end to end: describe the position, declare the match, sign the resignation with the
 * wallet's own key, submit it, and report only what the service actually answered.
 *
 * Every effect is injected — the signer, the two submissions and the clock — so the *bytes* can be tested on
 * the JVM with no device, no network and no wallet: what that test pins is the part a mistake is silent in.
 *
 * Two rules are structural here rather than remembered:
 *
 * * **nothing is shown as a result unless the service said so.** Only [GamesResult.Ok] with
 *   `authenticated = true` becomes [ChessResignOutcome.Recorded]; a refusal and an outage are reported as
 *   themselves.
 * * **the human signs their own resignation.** The side in the event is the snapshot's side, and the address
 *   named for it is the one derived from the key that signed. There is no way to name the opponent.
 */
internal class ChessResignationFlow(
    /** The wallet's own address, or null when it is locked — the only thing needed to name the player. */
    private val address: () -> String?,
    private val sign: suspend (preimage: ByteArray) -> SignedGameMessage?,
    private val declare: suspend (MatchDeclaration) -> GamesResult<UltraNetGamesApi.MatchReport>,
    private val submit: suspend (EventSubmission) -> GamesResult<UltraNetGamesApi.EventReport>,
    /**
     * SHA3-256 over the commitment preimage. Injected because it is the one step that needs the native
     * library: a JVM test can then exercise the flow and check every byte it sends, with the commitment being
     * the only thing it does not compute for itself.
     */
    private val stateCommitment: (gameId: String, chainId: Int, matchId: String, payload: ByteArray) -> ByteArray =
        { game, chain, match, payload -> GameEventSigner.stateCommitment(game, chain, match, payload) },
    private val nowMillis: () -> Long = { System.currentTimeMillis() },
    private val newNonce: () -> String = { defaultNonce() },
    private val gameId: String = CHESS_REGISTRY_ID,
    private val chainId: Int = CHESS_CHAIN_ID,
) {

    /** Resign [snapshot]: one match declaration (idempotent), then one signed event. */
    suspend fun resign(snapshot: ChessGameSnapshot): ChessResignOutcome {
        val player = address() ?: return ChessResignOutcome.WalletLocked
        val payload = try {
            ChessPayload.encode(
                chainId = chainId,
                day = ChessPayload.dayOf(nowMillis()),
                side = snapshot.side,
                startFen = snapshot.startFen,
                moves = snapshot.moves,
                // The game's ruleset travels with the resignation. Without it an anti game would be written as
                // result/v1 and judged by standard rules — the quiet wrong answer this payload exists to avoid.
                variant = snapshot.mode.payloadVariant,
            )
        } catch (problem: IllegalArgumentException) {
            return ChessResignOutcome.Refused("invalid_game", problem.message ?: "The game cannot be described.")
        }

        // The declaration first: an event is only accepted for a match its players registered, and a match
        // against the computer is one signature. `match_exists` on a retry is not a failure — the declaration
        // already happened, and the event that follows is the part that matters.
        declareMatch(snapshot, player)?.let { return it }

        val commitment = stateCommitment(gameId, chainId, snapshot.matchId, payload)
        val (white, black) = players(snapshot, player)
        val nonce = newNonce()
        val timestamp = nowMillis() / 1_000L
        val preimage = GameEventSigner.preimage(
            kind = GameEventSigner.RESIGN,
            gameId = gameId,
            chainId = chainId,
            matchId = snapshot.matchId,
            stateCommitment = commitment,
            white = white,
            black = black,
            side = if (snapshot.side == Side.White) 0 else 1,
            nonce = nonce,
            timestamp = timestamp,
        )
        val proof = sign(preimage) ?: return ChessResignOutcome.WalletLocked
        if (proof.address != player) {
            return ChessResignOutcome.Refused(
                "signer_changed",
                "The wallet changed between signing steps; nothing was submitted.",
            )
        }
        val report = submit(
            EventSubmission(
                gameId = gameId,
                chainId = chainId,
                matchId = snapshot.matchId,
                kind = GameEventSigner.RESIGN,
                side = if (snapshot.side == Side.White) 0 else 1,
                payloadHex = GameEventSigner.toHex(payload),
                stateCommitmentHex = GameEventSigner.toHex(commitment),
                white = white,
                black = black,
                nonce = nonce,
                timestamp = timestamp,
                proofs = listOf(proof.publicKeyHex to proof.signatureHex),
            ),
        )
        return when (report) {
            is GamesResult.Ok ->
                if (report.value.authenticated) {
                    ChessResignOutcome.Recorded(report.value.outcome, report.value.digest)
                } else {
                    // A 200 that does not claim verification is not a result to show.
                    ChessResignOutcome.Unavailable("The service answered without confirming the event.")
                }
            is GamesResult.Refused -> ChessResignOutcome.Refused(report.code, report.message)
            is GamesResult.Unavailable -> ChessResignOutcome.Unavailable(report.message)
        }
    }

    /**
     * Declare the match, and answer only when the declaration stops the resignation.
     *
     * `Ok` with an active match means carry on; `Refused("match_exists")` means it was already declared with
     * these players, which is the retry case; anything else is reported as itself.
     */
    private suspend fun declareMatch(
        snapshot: ChessGameSnapshot,
        player: String,
    ): ChessResignOutcome? {
        val (white, black) = players(snapshot, player)
        val nonce = newNonce()
        val timestamp = nowMillis() / 1_000L
        val preimage = GameEventSigner.matchPreimage(gameId, chainId, snapshot.matchId, white, black, nonce, timestamp)
        val proof = sign(preimage) ?: return ChessResignOutcome.WalletLocked
        if (proof.address != player) {
            return ChessResignOutcome.Refused(
                "signer_changed",
                "The wallet changed between signing steps; nothing was submitted.",
            )
        }
        val result = declare(
            MatchDeclaration(
                action = "create",
                gameId = gameId,
                chainId = chainId,
                matchId = snapshot.matchId,
                white = white,
                black = black,
                nonce = nonce,
                timestamp = timestamp,
                publicKeyHex = proof.publicKeyHex,
                signatureHex = proof.signatureHex,
            ),
        )
        return when (result) {
            is GamesResult.Ok ->
                if (result.value.state == "active") null
                else ChessResignOutcome.Refused(
                    "match_not_active",
                    "This match is waiting for its opponent to accept it.",
                )
            is GamesResult.Refused ->
                if (result.code == "match_exists") null
                else ChessResignOutcome.Refused(result.code, result.message)
            is GamesResult.Unavailable -> ChessResignOutcome.Unavailable(result.message)
        }
    }

    /** Who is playing: the signer on their own side, and no wallet at all on the other. */
    private fun players(snapshot: ChessGameSnapshot, address: String): Pair<String, String> =
        if (snapshot.side == Side.White) address to GameEventSigner.NO_WALLET
        else GameEventSigner.NO_WALLET to address

    private companion object {
        /** 16 lowercase hex characters, the shape the service requires of a nonce. */
        fun defaultNonce(): String {
            val bytes = ByteArray(16)
            java.security.SecureRandom().nextBytes(bytes)
            return GameEventSigner.toHex(bytes)
        }
    }
}
