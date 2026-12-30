package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.AdminGamesApi
import cc.ultranet.ultraverse.data.AppChainAnchorRecord
import cc.ultranet.ultraverse.data.AppChainGateway
import cc.ultranet.ultraverse.data.AppChainLedger
import cc.ultranet.ultraverse.data.AppChainLedgerChain
import cc.ultranet.ultraverse.data.AppChainSubmission
import cc.ultranet.ultraverse.data.AppChainTerms
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.OwnedGame
import cc.ultranet.ultraverse.data.PoolSnapshot
import cc.ultranet.ultraverse.ui.games.AdminOutcome
import cc.ultranet.ultraverse.ui.games.AdminSigner
import cc.ultranet.ultraverse.ui.games.GamesAdmin
import cc.ultranet.ultraverse.wallet.GameIdentityProof
import cc.ultranet.ultraverse.wallet.GameIdentityRequest
import cc.ultranet.ultraverse.wallet.PoolFundingProof
import cc.ultranet.ultraverse.wallet.PoolFundingRequest
import cc.ultranet.ultraverse.wallet.SignedAppChainTransaction
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The decisions, not the bytes: what the administration layer signs, what it refuses to sign, and what it reports
 * when the network rather than the service answers.
 *
 * The service imposes the order this file pins — `pools::require_game` resolves a pool through the identity link, so
 * a listing's deposit before its link is judged under the listing, which is `record_only`. And a request that never
 * arrives is not a refusal: it is an outcome nobody knows, which for a funding claim is the difference between
 * "re-read the pool" and "sign again".
 */
class GamesAdminLogicTest {

    private val owner = "aa".repeat(32)
    private val hash = "ab".repeat(32)

    private val chess = OwnedGame(
        gameId = GamesAdmin.CHESS_LISTING_ID,
        chainId = 3,
        name = "Ultra Chess",
        createdBy = owner,
        status = "active",
    )

    private val pool = PoolSnapshot(
        gameId = GamesAdmin.CHESS_RUNTIME_ID,
        funded = 0,
        reserved = 0,
        paid = 0,
        withdrawn = 0,
        feesReserved = 0,
        feesPaid = 0,
        available = 0,
    )

    private val funded = pool.copy(funded = 300_000, available = 300_000)

    private fun admin(
        signer: FakeSigner = FakeSigner().apply { this.pool = poolProof() },
        api: FakeGamesApi = FakeGamesApi(GamesResult.Ok(listOf(chess))),
        gateway: FakeGateway = FakeGateway(listOf(chain())),
        chainId: Int = 3,
        poolGameId: String = GamesAdmin.CHESS_RUNTIME_ID,
    ): GamesAdmin = GamesAdmin(signer, api, gateway).also { admin ->
        runBlocking { admin.load(chainId, poolGameId) }
    }

    @Test
    fun theDepositIsRefusedUntilTheLinkIsConfirmed() = runBlocking {
        val signer = FakeSigner().apply { pool = poolProof() }
        val admin = admin(signer)

        val outcome = admin.claim(chess, hash)

        // Not a service refusal and not a network problem: this app knows the order and says so before signing.
        assertTrue(outcome is AdminOutcome.Unsigned)
        assertTrue((outcome as AdminOutcome.Unsigned).message.contains("Link this listing"))
        assertEquals("nothing was signed", 0, signer.poolCalls)
    }

    @Test
    fun aConfirmedLinkLetsTheDepositReachTheRuntimeId() = runBlocking {
        val signer = FakeSigner().apply { pool = poolProof(); identity = identityProof() }
        val api = FakeGamesApi(
            catalog = GamesResult.Ok(listOf(chess)),
            claimAnswer = GamesResult.Ok(funded),
        )
        val admin = admin(signer, api)

        assertTrue(admin.link() is AdminOutcome.Done)
        val outcome = admin.claim(chess, hash)

        // The claim is signed over, and posted to, the runtime id — never the listing id the row carries.
        assertEquals(GamesAdmin.CHESS_RUNTIME_ID, signer.lastPoolRequest?.gameId)
        assertEquals(GamesAdmin.CHESS_RUNTIME_ID, api.claimedGameId)
        assertEquals(300_000L, (outcome as AdminOutcome.Done).pool?.funded)
        // And the numbers on screen come from the answer, not from adding the claim to what was shown before.
        assertEquals(300_000L, admin.roles.pool?.funded)
    }

    @Test
    fun theSignerIsGivenBothRolesTheServiceWillCheck() = runBlocking {
        val signer = FakeSigner().apply { identity = identityProof() }
        admin(signer).link()

        // The chain owner from the ledger and the registrant from the catalog, both compared against this wallet
        // inside the wallet's own boundary before a signature exists.
        assertEquals(owner to owner, signer.lastIdentityRoles)
    }

    @Test
    fun anUnknownRegistrantSignsNothing() = runBlocking {
        val signer = FakeSigner().apply { identity = identityProof() }
        val api = FakeGamesApi(catalog = GamesResult.Ok(listOf(chess.copy(createdBy = null))))
        val admin = admin(signer, api)

        val outcome = admin.link()

        assertTrue(outcome is AdminOutcome.Unsigned)
        assertTrue((outcome as AdminOutcome.Unsigned).message.contains("who registered this listing"))
        assertEquals("no key was used", 0, signer.identityCalls)
    }

    @Test
    fun aCatalogWithNoChessListingCannotLink() = runBlocking {
        val signer = FakeSigner().apply { identity = identityProof() }
        val grid = chess.copy(gameId = "b32ac38661adf4ef7ed5c39213a03af1", name = "UltraGrid")
        val admin = admin(signer, FakeGamesApi(catalog = GamesResult.Ok(listOf(grid))))

        val outcome = admin.link()

        assertTrue((outcome as AdminOutcome.Unsigned).message.contains("no Chess listing"))
        assertEquals(0, signer.identityCalls)
    }

    @Test
    fun anOutageIsReportedAsAnUnknownOutcomeNotARefusal() = runBlocking {
        val signer = FakeSigner().apply { pool = poolProof(); identity = identityProof() }
        val api = FakeGamesApi(
            catalog = GamesResult.Ok(listOf(chess)),
            claimAnswer = GamesResult.Unavailable("The games service did not answer (timed out)."),
            linkAnswer = GamesResult.Unavailable("The games service did not answer (timed out)."),
        )
        val admin = admin(signer, api)

        // The service never answered the link either, so it stays unlinked — but that is an unknown, not a no.
        assertTrue(admin.link() is AdminOutcome.Unsent)

        // A confirmed link, then a claim that times out: the claim may have landed, so it cannot be called refused.
        val api2 = FakeGamesApi(
            catalog = GamesResult.Ok(listOf(chess)),
            claimAnswer = GamesResult.Unavailable("The games service did not answer (timed out)."),
        )
        val admin2 = GamesAdmin(signer, api2, FakeGateway(listOf(chain())))
        admin2.load(3, GamesAdmin.CHESS_RUNTIME_ID)
        admin2.link()
        val outcome = admin2.claim(chess, hash)

        assertTrue(outcome is AdminOutcome.Unsent)
        assertTrue((outcome as AdminOutcome.Unsent).message.contains("timed out"))
    }

    @Test
    fun aServiceRefusalStaysARefusalAndKeepsItsCode() = runBlocking {
        val signer = FakeSigner().apply { pool = poolProof(); identity = identityProof() }
        val api = FakeGamesApi(
            catalog = GamesResult.Ok(listOf(chess)),
            // Named, because `Refused` takes the code first: positional arguments here read as message-then-code
            // and silently swap the two, which is exactly what the first run of this test did.
            claimAnswer = GamesResult.Refused(
                code = "forbidden",
                message = "Only the current owner of AppChain #3 may do that",
            ),
        )
        val admin = admin(signer, api)
        admin.link()

        val outcome = admin.claim(chess, hash)

        assertEquals("forbidden", (outcome as AdminOutcome.Refused).code)
    }

    @Test
    fun aWalletThatSignsNothingReportsItsOwnReason() = runBlocking {
        val signer = FakeSigner().apply {
            pool = null
            error = "The wallet is locked."
            identity = identityProof()
        }
        val admin = admin(signer)
        admin.link()

        val outcome = admin.claim(chess, hash)

        assertEquals("The wallet is locked.", (outcome as AdminOutcome.Unsigned).message)
        assertEquals(1, signer.poolCalls)
    }

    @Test
    fun anUnreadableLedgerIsNotAnOwner() = runBlocking {
        val signer = FakeSigner().apply { pool = poolProof() }
        val admin = admin(signer, gateway = FakeGateway(emptyList(), throws = true))

        assertTrue(admin.roles.problem != null)
        assertEquals(null, admin.roles.chainOwner)
        // With no owner read there is nothing to compare, so nothing is signed.
        assertTrue(admin.claim(chess, hash) is AdminOutcome.Unsigned)
        assertEquals(0, signer.poolCalls)
    }

    private fun chain() = AppChainLedgerChain(
        id = 3,
        name = "Games",
        owner = owner,
        registeredTx = "cd".repeat(32),
        registeredBlock = 1,
        anchorCount = 0,
        latestStateRoot = null,
        latestAnchorBlock = null,
    )

    private fun poolProof() = PoolFundingProof(
        chainId = 3,
        gameId = GamesAdmin.CHESS_RUNTIME_ID,
        txHash = hash,
        nonce = "0123456789abcdef0123456789abcdef",
        timestamp = 1_764_000_000L,
        publicKeyHex = "cd".repeat(2_592),
        signatureHex = "ef".repeat(4_627),
    )

    private fun identityProof() = GameIdentityProof(
        chainId = 3,
        listingId = GamesAdmin.CHESS_LISTING_ID,
        runtimeId = GamesAdmin.CHESS_RUNTIME_ID,
        nonce = "00112233445566778899aabbccddeeff",
        timestamp = 1_797_800_000L,
        publicKeyHex = "cd".repeat(2_592),
        signatureHex = "ef".repeat(4_627),
    )

    private class FakeSigner : AdminSigner {
        var pool: PoolFundingProof? = null
        var identity: GameIdentityProof? = null
        var error: String? = null
        var poolCalls = 0
        var identityCalls = 0
        var lastPoolRequest: PoolFundingRequest? = null
        var lastIdentityRoles: Pair<String, String?>? = null

        override suspend fun signPoolFunding(request: PoolFundingRequest, chainOwner: String): PoolFundingProof? {
            poolCalls++
            lastPoolRequest = request
            return pool
        }

        override suspend fun signIdentity(
            request: GameIdentityRequest,
            chainOwner: String,
            listingOwner: String,
        ): GameIdentityProof? {
            identityCalls++
            lastIdentityRoles = chainOwner to listingOwner
            return identity
        }

        override val lastError: String? get() = error
    }

    private class FakeGamesApi(
        private val catalog: GamesResult<List<OwnedGame>>,
        private val poolAnswer: GamesResult<PoolSnapshot> = GamesResult.Ok(POOL),
        private val claimAnswer: GamesResult<PoolSnapshot> = GamesResult.Ok(POOL),
        private val linkAnswer: GamesResult<Boolean> = GamesResult.Ok(true),
    ) : AdminGamesApi {
        var claimedGameId: String? = null

        override suspend fun pool(gameId: String): GamesResult<PoolSnapshot> = poolAnswer

        override suspend fun ownedCatalog(): GamesResult<List<OwnedGame>> = catalog

        override suspend fun claimPoolFunding(
            gameId: String,
            proof: PoolFundingProof,
        ): GamesResult<PoolSnapshot> {
            claimedGameId = gameId
            return claimAnswer
        }

        override suspend fun linkGameIdentity(proof: GameIdentityProof): GamesResult<Boolean> = linkAnswer
    }

    private class FakeGateway(
        private val chains: List<AppChainLedgerChain>,
        private val throws: Boolean = false,
    ) : AppChainGateway {
        override suspend fun appChainLedger(): AppChainLedger {
            if (throws) throw IllegalStateException("node unreachable")
            return AppChainLedger(
                terms = AppChainTerms(5, "ee".repeat(32), 0, 0, null, 1),
                chains = chains,
            )
        }

        override suspend fun appChainAnchors(chainId: Int, limit: Int, from: Long): List<AppChainAnchorRecord> =
            emptyList()

        override suspend fun submitAppChain(tx: SignedAppChainTransaction): AppChainSubmission =
            throw UnsupportedOperationException("not part of the administration path")
    }

    private companion object {
        val POOL = PoolSnapshot(
            gameId = GamesAdmin.CHESS_RUNTIME_ID,
            funded = 0,
            reserved = 0,
            paid = 0,
            withdrawn = 0,
            feesReserved = 0,
            feesPaid = 0,
            available = 0,
        )
    }
}
