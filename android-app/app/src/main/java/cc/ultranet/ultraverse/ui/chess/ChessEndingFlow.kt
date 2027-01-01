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
    /** The ruleset this declaration names, or null for Classic — which the `v1` message already says. */
    val mode: String? = null,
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
 * Ending a game, end to end: describe the position, declare the match when it is not declared yet, sign the event
 * with the wallet's own key, submit it, and report only what the service actually answered.
 *
 * # Two ways to end a game, one code path
 *
 * A resignation gives up a game that is still running. A result reports one the referee has already finished, and its
 * payload carries the plies the game was played with — which is what the service checks against the transcript it
 * holds (`service.rs`, §3.3). The bytes differ in two places: the event's kind, and the claim inside the payload.
 * Everything else — the declaration, the commitment, the signer, the answer — is the same, so it lives here once.
 *
 * # Whose match this is
 *
 * A game against the computer declares itself: one signature, `NO_WALLET` on the other side. A PvP match was declared
 * by the lobby, and both players signed it; there is nothing left to declare, and a declaration naming a machine on
 * the other side would describe a different match with the same id. So [ChessGameSnapshot.opponent] and
 * [ChessGameSnapshot.declared] say which case this is, and the flow does not guess.
 *
 * Every effect is injected — the signer, the two submissions and the clock — so the *bytes* can be tested on
 * the JVM with no device, no network and no wallet: what that test pins is the part a mistake is silent in.
 *
 * Two rules are structural here rather than remembered:
 *
 * * **nothing is shown as a result unless the service said so.** Only [GamesResult.Ok] with
 *   `authenticated = true` becomes [ChessResignOutcome.Recorded]; a refusal and an outage are reported as
 *   themselves.
 * * **the player signs their own ending.** The side in the event is the snapshot's side, and the address named
 *   for it is the one derived from the key that signed. There is no way to sign as the opponent.
 */
internal class ChessEndingFlow(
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

    /** Resign [snapshot]: the game is given up at the point it reached, with no claim about the result. */
    suspend fun resign(snapshot: ChessGameSnapshot): ChessResignOutcome =
        ending(snapshot, GameEventSigner.RESIGN, ChessPayload.CLAIM_NONE)

    /**
     * Report a game the referee has finished, claiming [claim] from this side.
     *
     * [claim] is an argument rather than a decision made here: the board knows the verdict and which colour it plays,
     * and a flow that guessed would be writing a claim nobody checked. The referee replays the payload regardless, so
     * the claim states what this side believes and never decides who won.
     */
    suspend fun report(snapshot: ChessGameSnapshot, claim: Int): ChessResignOutcome =
        ending(snapshot, GameEventSigner.RESULT, claim)

    /** One match declaration when it is needed, then one signed event. */
    suspend fun ending(snapshot: ChessGameSnapshot, kind: String, claim: Int): ChessResignOutcome {
        val player = address() ?: return ChessResignOutcome.WalletLocked
        val payload = try {
            // The payload builder is the game's description: the ruleset travels with it (an anti game written as
            // result/v1 would be judged by standard rules), and the claim is this side's honest word.
            ChessPayload.forReport(
                mode = snapshot.mode,
                side = snapshot.side,
                claim = claim,
                chainId = chainId,
                day = ChessPayload.dayOf(nowMillis()),
                startFen = snapshot.startFen,
                moves = snapshot.moves,
            )
        } catch (problem: IllegalArgumentException) {
            return ChessResignOutcome.Refused("invalid_game", problem.message ?: "The game cannot be described.")
        }

        // The declaration first: an event is only accepted for a match its players registered. A PvP match was
        // declared by the lobby and both players signed it, so there is nothing to declare — and declaring
        // `(me, NO_WALLET)` over it would describe another match under the same id.
        if (!snapshot.declared) {
            declareMatch(snapshot, player)?.let { return it }
        }

        val commitment = stateCommitment(gameId, chainId, snapshot.matchId, payload)
        val (white, black) = players(snapshot, player)
        val nonce = newNonce()
        val timestamp = nowMillis() / 1_000L
        val preimage = GameEventSigner.preimage(
            kind = kind,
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
                kind = kind,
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
                    ChessResignOutcome.Recorded(
                        report.value.outcome,
                        report.value.digest,
                        report.value.transcriptDigest,
                    )
                } else {
                    // A 200 that does not claim verification is not a result to show.
                    ChessResignOutcome.Unavailable("The service answered without confirming the event.")
                }
            is GamesResult.Refused -> ChessResignOutcome.Refused(report.code, report.message)
            is GamesResult.Unavailable -> ChessResignOutcome.Unavailable(report.message)
        }
    }

    /**
     * Declare the match, and answer only when the declaration stops the ending.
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
        val preimage = GameEventSigner.matchPreimage(
            gameId,
            chainId,
            snapshot.matchId,
            white,
            black,
            nonce,
            timestamp,
            snapshot.mode.declared,
        )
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
                // A game against the computer is declared under its own ruleset too: an Anti-Chess resignation has to be
                // a v2 event, and the match it settles has to say anti.
                mode = snapshot.mode.declared,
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

    /**
     * Who is playing: the signer on their own side, and the opponent on the other — or no wallet at all when the
     * opponent is the computer, which is a fact about the game rather than a guess the flow makes.
     */
    private fun players(snapshot: ChessGameSnapshot, address: String): Pair<String, String> {
        val other = snapshot.opponent ?: GameEventSigner.NO_WALLET
        return if (snapshot.side == Side.White) address to other else other to address
    }

    private companion object {
        /** 16 lowercase hex characters, the shape the service requires of a nonce. */
        fun defaultNonce(): String {
            val bytes = ByteArray(16)
            java.security.SecureRandom().nextBytes(bytes)
            return GameEventSigner.toHex(bytes)
        }
    }
}
