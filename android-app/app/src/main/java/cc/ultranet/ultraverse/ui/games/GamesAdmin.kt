package cc.ultranet.ultraverse.ui.games

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import cc.ultranet.ultraverse.data.AdminGamesApi
import cc.ultranet.ultraverse.data.AppChainGateway
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.OwnedGame
import cc.ultranet.ultraverse.data.PoolSnapshot
import cc.ultranet.ultraverse.wallet.GameIdentityProof
import cc.ultranet.ultraverse.wallet.GameIdentityRequest
import cc.ultranet.ultraverse.wallet.PoolFundingProof
import cc.ultranet.ultraverse.wallet.PoolFundingRequest
import cc.ultranet.ultraverse.wallet.WalletController

/** What an owner action came to. */
internal sealed interface AdminOutcome {
    /** The service accepted it, and [pool] is what it now holds. */
    data class Done(val note: String, val pool: PoolSnapshot? = null) : AdminOutcome

    /** The service refused a proof it was able to read; [code] is its own word for why. */
    data class Refused(val message: String, val code: String? = null) : AdminOutcome

    /**
     * Signed, but not delivered: the request timed out or the network dropped, so the outcome is unknown.
     *
     * Deliberately not a [Refused]. A refusal means the service read the proof and said no; this means the service
     * may never have heard of it — and for a funding claim that difference is the entire message, because the claim
     * may already have landed. The safe next step is to re-read the pool, not to sign again.
     */
    data class Unsent(val message: String) : AdminOutcome

    /**
     * Nothing was signed. A locked wallet, an owner mismatch, an unreadable catalog — the distinction matters to the
     * operator: a refusal means a proof exists and was rejected, this means no key was used at all.
     */
    data class Unsigned(val message: String) : AdminOutcome
}

/** Everything the administration screen needs before it offers a signature. */
internal data class AdminRoles(
    val chainOwner: String? = null,
    val games: List<OwnedGame> = emptyList(),
    val pool: PoolSnapshot? = null,
    /** Set when a read failed, so the screen says why rather than showing an empty catalog as "no games". */
    val problem: String? = null,
    /**
     * Why the catalog could not be read, or null when it was.
     *
     * Beside [games] rather than folded into [problem], because it decides what the screen may assert: an unread
     * catalog says nothing about whether a listing exists, so "your catalog holds no Chess listing" is only true
     * when this is null.
     */
    val catalogProblem: String? = null,
    /** The catalog was refused because this phone has no session: the owner view of it is not public. */
    val catalogNeedsSignIn: Boolean = false,
    /** Why the pool could not be read, or null when it was. `/pools/{id}` needs no session, so it usually was. */
    val poolProblem: String? = null,
    val loading: Boolean = false,
)

/**
 * A read's failure message, or null when it answered.
 *
 * The three reads behind this screen fail for different reasons — a missing session, an unreachable node, a timeout —
 * and each has to be reportable on its own, so none of them is allowed to be swallowed by the one before it.
 */
private fun GamesResult<*>.messageOrNull(): String? = when (this) {
    is GamesResult.Ok -> null
    is GamesResult.Refused -> message
    is GamesResult.Unavailable -> message
}

/**
 * The service's own word for a refusal, or null when it was not one.
 *
 * `auth_required` is the code this screen turns on: it is the service saying it does not know who is asking, which is
 * not the same as saying there is nothing to find.
 */
private fun GamesResult<*>.refusalCode(): String? = (this as? GamesResult.Refused)?.code

/**
 * The two proofs the owner's actions need, and the wallet's own reason when it declined to make one — as an
 * interface so [GamesAdmin]'s decisions can be tested without a keystore.
 *
 * [ControllerAdminSigner] is the only implementation in the app: the wallet stays the only place a key is used, and
 * nothing here can read a seed.
 */
internal interface AdminSigner {
    suspend fun signPoolFunding(request: PoolFundingRequest, chainOwner: String): PoolFundingProof?

    suspend fun signIdentity(
        request: GameIdentityRequest,
        chainOwner: String,
        listingOwner: String,
    ): GameIdentityProof?

    /** Set by the wallet when it signed nothing: locked, or a role it could not prove. */
    val lastError: String?
}

/** [WalletController] as an [AdminSigner]. */
internal class ControllerAdminSigner(private val controller: WalletController) : AdminSigner {
    override suspend fun signPoolFunding(request: PoolFundingRequest, chainOwner: String): PoolFundingProof? =
        controller.signPoolFundingProof(request, chainOwner)

    override suspend fun signIdentity(
        request: GameIdentityRequest,
        chainOwner: String,
        listingOwner: String,
    ): GameIdentityProof? = controller.signGameIdentityProof(request, chainOwner, listingOwner)

    override val lastError: String? get() = controller.state.error
}

/**
 * The owner's side of the built-in games: the chain owner and listing registrant reads, the identity link, and a
 * pool funding claim that is only offered once the link is confirmed.
 *
 * Two rules from the service shape this class:
 *
 * * `link_chess_identity` requires the signing address to be **both** the ledger's current owner of chain 3 **and**
 *   the address that registered the listing. Both are read here and both are passed to the wallet, which refuses
 *   before a signature exists rather than after a refused round trip.
 * * `pools::require_game` resolves a pool's id **through** the identity link. A pool filed under the chess listing is
 *   judged under its runtime, and a listing that is not linked is `record_only`, so funding it first cannot work.
 *   Hence [linkedGame] gates [claim].
 *
 * The link state is not readable from any endpoint — the website does not read it either, it derives the runtime id
 * from constants. So the confirmation lives for this session: a link made elsewhere shows up as the service's own
 * refusal on the first claim, which is shown verbatim rather than guessed at.
 */
internal class GamesAdmin(
    private val signer: AdminSigner,
    private val gamesApi: AdminGamesApi,
    private val appChainApi: AppChainGateway,
    /**
     * The wallet's key, for the one signature a read needs: the session that opens the owner view.
     *
     * A closure rather than a value because the wallet can be locked or replaced while this object lives — the key is
     * asked for at the moment a session is wanted, and null means this phone cannot make one. It is the same
     * [GamesSigner] the reward paths sign in with, so a phone that can submit a win can also list what it owns.
     */
    private val wallet: () -> GamesSigner? = { null },
) {
    var roles by mutableStateOf(AdminRoles())
        private set

    /** The listing whose link this session confirmed, if any. */
    var linkedGame by mutableStateOf<String?>(null)
        private set

    /**
     * Read the three things the screen needs: the games on chains this wallet owns, the chain's current owner, and
     * the pool. The owner read goes to the node, the games to the service, and neither is inferred from the other.
     *
     * **Three reads, three answers.** They are independent facts and the service treats them so — `/catalog` is the
     * only one of them behind a session. Reading them in sequence and returning at the first failure is what reduced a
     * single `401` to three separate absences: no listing, no owner, no pool, none of them ever asked for.
     *
     * [address] is the wallet's own, and it is what a session is filed against. Without it the catalog read is
     * anonymous, which the service refuses — the other two reads do not care.
     */
    suspend fun load(chainId: Int, poolGameId: String, address: String? = null) {
        roles = roles.copy(
            loading = true,
            problem = null,
            catalogProblem = null,
            catalogNeedsSignIn = false,
            poolProblem = null,
        )

        // A session before the catalog: the owner view is behind one, and asking without it is what makes a listing
        // look absent. A wallet that cannot sign is not an error here — the read simply goes out anonymous and the
        // screen says why.
        val sessionRefused = address?.let { owner ->
            wallet()?.let { key -> !gamesApi.ensureSession(owner, key.publicKeyHex, key.signDigest) }
        } ?: false

        // The owner view of the catalog is behind a session. `auth_required` means the service does not know who is
        // asking; it says nothing about whether a listing exists.
        val catalogAnswer = gamesApi.ownedCatalog()
        val games = (catalogAnswer as? GamesResult.Ok)?.value.orEmpty()
        val catalogProblem = catalogAnswer.messageOrNull()
        val catalogCode = catalogAnswer.refusalCode()
        val catalogNeedsSignIn = catalogCode == "auth_required" || catalogCode == "forbidden"

        // The ledger is the authority on ownership, so a failure to read it is a problem, not a zero. The node read
        // throws rather than answering a result: it is the same client the AppChain screen uses.
        val ledger = runCatching { appChainApi.appChainLedger() }.getOrNull()
        val owner = ledger?.chains?.firstOrNull { it.id == chainId }?.owner

        // The pool is public, so it is read whether or not the catalog was: a session this phone does not have
        // cannot make a funded total unknowable.
        val poolAnswer = gamesApi.pool(poolGameId)
        val pool = (poolAnswer as? GamesResult.Ok)?.value
        val poolProblem = poolAnswer.messageOrNull()

        roles = AdminRoles(
            chainOwner = owner,
            games = games,
            pool = pool,
            problem = listOfNotNull(
                // One sentence, at the wallet's level rather than the listing's: what failed is the session, and the
                // note under the button says what that means for the listing.
                when {
                    catalogNeedsSignIn && sessionRefused ->
                        "This wallet has no session with the games service: signing in was refused, so the games it " +
                            "owns could not be listed."
                    catalogNeedsSignIn ->
                        "This wallet has no session with the games service, so the games it owns could not be listed."
                    catalogProblem != null -> "The catalog could not be read: $catalogProblem"
                    else -> null
                },
                when {
                    ledger == null -> "The chain's owner could not be read from the node. Reload to try again."
                    owner == null -> "AppChain #$chainId is not registered on the ledger, so nobody may sign for its games."
                    else -> null
                },
                poolProblem?.let { "The pool could not be read: $it" },
            ).takeIf { it.isNotEmpty() }?.joinToString(" "),
            catalogProblem = catalogProblem,
            catalogNeedsSignIn = catalogNeedsSignIn,
            poolProblem = poolProblem,
            loading = false,
        )
    }

    /**
     * Link the chess listing to its built-in runtime.
     *
     * Shown in the UI as disabled when the catalog holds no chess row, so this refusal is a backstop rather than the
     * normal path — but a row whose `created_by` is missing is the case it exists for: an unknown registrant must not
     * be compared against an empty string and pass.
     */
    suspend fun link(): AdminOutcome {
        val chess = roles.games.firstOrNull { it.gameId == CHESS_LISTING_ID }
            ?: return AdminOutcome.Unsigned(
                when {
                    // An unread catalog is not an empty one, and that difference is the whole message.
                    roles.catalogNeedsSignIn ->
                        "The owner view of the catalog is behind a session, so the listing was never read. Sign in " +
                            "and reload before signing."
                    roles.catalogProblem != null ->
                        "The catalog could not be read, so this app cannot tell whether the listing exists. Reload " +
                            "before signing."
                    else -> "Your catalog holds no Chess listing, so there is nothing to link."
                },
            )
        val registrant = chess.createdBy
            ?: return AdminOutcome.Unsigned(
                "The catalog did not say who registered this listing. Reload before signing: an unknown registrant " +
                    "cannot be checked.",
            )
        val owner = roles.chainOwner
            ?: return AdminOutcome.Unsigned(
                "The chain's owner is unknown, so this wallet cannot prove it may link the listing. Reload to try again.",
            )
        val proof = signer.signIdentity(
            request = GameIdentityRequest(
                chainId = chess.chainId ?: CHESS_CHAIN_ID,
                listingId = chess.gameId,
                runtimeId = CHESS_RUNTIME_ID,
            ),
            chainOwner = owner,
            listingOwner = registrant,
        ) ?: return AdminOutcome.Unsigned(signer.lastError ?: "The wallet signed nothing.")

        return when (val answer = gamesApi.linkGameIdentity(proof)) {
            is GamesResult.Ok -> {
                // Either answer makes this pair one game: `false` is the service saying the identical link is already
                // there ("say so and write nothing, rather than failing a replayed request"), which is the answer the
                // request asked for. Only a *different* pair is refused, and that arrives as a refusal.
                linkedGame = chess.gameId
                if (answer.value) {
                    AdminOutcome.Done(
                        "Linked ${shortId(chess.gameId)} to its runtime ${shortId(CHESS_RUNTIME_ID)}. The pool is " +
                            "now judged under the runtime, so a deposit can be recorded.",
                    )
                } else {
                    AdminOutcome.Done(
                        "The service reports this pair is already linked: ${shortId(chess.gameId)} is judged under " +
                            "its runtime ${shortId(CHESS_RUNTIME_ID)}. Nothing was written, and a deposit can be " +
                            "recorded.",
                    )
                }
            }
            is GamesResult.Refused -> AdminOutcome.Refused(answer.message, answer.code)
            // A timeout is not a refusal: the service may have taken the request, so this is "unknown", not "no".
            is GamesResult.Unavailable -> AdminOutcome.Unsent(answer.message)
        }
    }

    /**
     * Claim one confirmed transfer for [game]'s pool.
     *
     * The proof is made over the **runtime** id and the claim is posted to that same id, because that is what the
     * service re-digests and what it resolves. A listing whose link this session has not confirmed is not funded:
     * the honest answer is "link it first", not a `NotFound` the operator has to interpret.
     */
    suspend fun claim(game: OwnedGame, txHash: String): AdminOutcome {
        if (needsLink(game) && linkedGame != game.gameId) {
            return AdminOutcome.Unsigned(
                "Link this listing to its runtime first. A pool filed under an unlinked listing is judged under the " +
                    "listing itself, and its rewards could not be reserved.",
            )
        }
        val owner = roles.chainOwner
            ?: return AdminOutcome.Unsigned(
                "The chain's owner is unknown, so this wallet cannot prove it may fund the pool. Reload to try again.",
            )
        val request = PoolFundingRequest(
            chainId = game.chainId ?: CHESS_CHAIN_ID,
            gameId = runtimeIdFor(game),
            txHash = txHash.trim(),
        )
        val proof = signer.signPoolFunding(request, owner)
            ?: return AdminOutcome.Unsigned(signer.lastError ?: "The wallet signed nothing.")

        return when (val answer = gamesApi.claimPoolFunding(request.gameId, proof)) {
            is GamesResult.Ok -> {
                roles = roles.copy(pool = answer.value)
                AdminOutcome.Done(
                    "Recorded. The service counts ${answer.value.funded} units in this pool and reports " +
                        "${answer.value.available} available. No payout was enabled by this claim.",
                    answer.value,
                )
            }
            is GamesResult.Refused -> AdminOutcome.Refused(answer.message, answer.code)
            // A timeout is not a refusal: the service may have taken the request, so this is "unknown", not "no".
            is GamesResult.Unavailable -> AdminOutcome.Unsent(answer.message)
        }
    }

    /** The id the pool and the signature use: the runtime for the chess listing, the game's own id otherwise. */
    fun runtimeIdFor(game: OwnedGame): String = runtimeIdFor(game.gameId)

    /** Whether this game is a listing that must be linked before its pool can be funded. */
    fun needsLink(game: OwnedGame): Boolean = needsLink(game.gameId)

    companion object {
        /**
         * The chess pair the service accepts, and the chain it must name. Constants rather than reads: no endpoint
         * publishes a link, and `link_chess_identity` accepts this pair and no other.
         */
        const val CHESS_LISTING_ID = "3ad5f0381149fa50cf608fa87c4e5b48"
        const val CHESS_RUNTIME_ID = "530bc94d06453de7d659cf0c5ca53487"
        const val CHESS_CHAIN_ID = 3

        fun shortId(id: String): String = if (id.length > 12) "${id.take(8)}…${id.takeLast(4)}" else id

        /**
         * The id a pool is filed under, and the id the signature covers.
         *
         * The chess listing's pool belongs to its runtime — that is the row carrying the verifier and the status a
         * reservation is judged against — while every other game is filed under its own id.
         */
        fun runtimeIdFor(gameId: String): String = if (gameId == CHESS_LISTING_ID) CHESS_RUNTIME_ID else gameId

        /** Only the chess listing has a runtime distinct from itself, so only it needs a link first. */
        fun needsLink(gameId: String): Boolean = gameId == CHESS_LISTING_ID

        private val TX_HASH = Regex("^[0-9a-f]{64}$")

        /**
         * Why a typed hash cannot be signed, or null when it can.
         *
         * Trimmed, not lowercased: an uppercase hash is a different string than the one the ledger holds, and
         * rewriting it here would hide the paste that produced it rather than telling the operator.
         */
        fun hashProblem(value: String): String? = when {
            value.isBlank() -> "Paste the transfer's transaction hash."
            !TX_HASH.matches(value.trim()) -> "64 lowercase hexadecimal characters, as the ledger prints it."
            else -> null
        }
    }
}
