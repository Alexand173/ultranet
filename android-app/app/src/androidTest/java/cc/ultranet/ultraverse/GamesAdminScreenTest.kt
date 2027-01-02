package cc.ultranet.ultraverse

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.data.OwnedGame
import cc.ultranet.ultraverse.data.PoolSnapshot
import cc.ultranet.ultraverse.ui.games.AdminOutcome
import cc.ultranet.ultraverse.ui.games.AdminRoles
import cc.ultranet.ultraverse.ui.games.GamesAdmin
import cc.ultranet.ultraverse.ui.games.GamesAdminBody
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The owner's screen in each state it can honestly be in.
 *
 * The body is composed directly rather than through the navigation: what these tests are about is the gating the
 * service imposes — the link before the deposit, and no signature without a registrant — not the route that opens it.
 */
@RunWith(AndroidJUnit4::class)
class GamesAdminScreenTest {

    @get:Rule
    val compose = createComposeRule()

    private val chess = OwnedGame(
        gameId = GamesAdmin.CHESS_LISTING_ID,
        chainId = 3,
        name = "Ultra Chess",
        createdBy = "aa".repeat(32),
        status = "active",
    )

    private val grid = OwnedGame(
        gameId = "b32ac38661adf4ef7ed5c39213a03af1",
        chainId = 3,
        name = "UltraGrid",
        createdBy = "aa".repeat(32),
        status = "active",
    )

    private val pool = PoolSnapshot(
        gameId = GamesAdmin.CHESS_RUNTIME_ID,
        funded = 3_000_000,
        reserved = 0,
        paid = 0,
        withdrawn = 0,
        feesReserved = 1_200,
        feesPaid = 800,
        available = 2_998_000,
    )

    private fun render(
        roles: AdminRoles,
        linkedGame: String? = null,
        walletAddress: String? = "aa".repeat(32),
        walletUnlocked: Boolean = true,
        outcome: AdminOutcome? = null,
        txHash: String = "",
    ) {
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                GamesAdminBody(
                    roles = roles,
                    linkedGame = linkedGame,
                    walletAddress = walletAddress,
                    walletUnlocked = walletUnlocked,
                    busy = false,
                    outcome = outcome,
                    txHash = txHash,
                    onTxHashChange = {},
                    onBack = {},
                    onReload = {},
                    onLink = {},
                    onClaim = {},
                    onOpenVerifier = {},
                )
            }
        }
    }

    @Test
    fun aCatalogWithoutTheChessListingSaysSoAndCannotLink() {
        // Your decision 3: the action stays visible and disabled, because an operator has to know *why*.
        render(AdminRoles(chainOwner = "aa".repeat(32), games = listOf(grid), pool = null))

        compose.onNodeWithTag("admin-link").assertIsNotEnabled()
        compose.onNodeWithTag("admin-link-note").assertExists()
        compose.onNodeWithText("Your catalog holds no Chess listing", substring = true).assertExists()
    }

    @Test
    fun theDepositCannotBeSignedUntilTheLinkIsConfirmed() {
        render(AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool))

        // The link is offered first and is signable; the deposit is not, and says which step it waits for.
        compose.onNodeWithTag("admin-link").assertIsEnabled()
        compose.onNodeWithTag("admin-claim").assertIsNotEnabled()
        compose.onNodeWithText("Link the listing first", substring = true).assertExists()
    }

    @Test
    fun aConfirmedLinkStillNeedsAHashBeforeTheDepositCanBeSigned() {
        render(
            AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool),
            linkedGame = GamesAdmin.CHESS_LISTING_ID,
        )

        compose.onNodeWithTag("admin-claim").assertIsNotEnabled()
        compose.onNodeWithText("Paste the transfer's transaction hash", substring = true).assertExists()
    }

    @Test
    fun aLinkedGameWithACorrectHashCanBeClaimed() {
        render(
            AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool),
            linkedGame = GamesAdmin.CHESS_LISTING_ID,
            txHash = "ab".repeat(32),
        )

        compose.onNodeWithTag("admin-claim").assertIsEnabled()
        compose.onNodeWithTag("admin-link").assertIsNotEnabled()
        compose.onNodeWithText("Linked in this session", substring = true).assertExists()
    }

    @Test
    fun anUppercaseHashIsRefusedBeforeTheWalletIsAsked() {
        render(
            AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool),
            linkedGame = GamesAdmin.CHESS_LISTING_ID,
            txHash = "AB".repeat(32),
        )

        compose.onNodeWithTag("admin-claim").assertIsNotEnabled()
        compose.onNodeWithText("64 lowercase hexadecimal characters", substring = true).assertExists()
    }

    @Test
    fun aLockedWalletIsToldToUnlockRatherThanBeingOfferedASignature() {
        render(
            AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool),
            walletUnlocked = false,
        )

        compose.onNodeWithTag("admin-link").assertIsNotEnabled()
        compose.onNodeWithText("Unlock the wallet", substring = true).assertExists()
    }

    @Test
    fun noWalletExplainsWhyNothingCanBeSigned() {
        render(AdminRoles(), walletAddress = null)

        compose.onNodeWithText("No wallet", substring = true).assertExists()
        compose.onNodeWithTag("admin-actions").assertDoesNotExist()
    }

    @Test
    fun thePoolsNumbersAreTheServicesAndNotAZero() {
        render(AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool))

        // The funded total and what is available, as the service reports them, in its own units.
        compose.onNodeWithText("3000000", substring = true).assertExists()
        compose.onNodeWithText("2998000", substring = true).assertExists()
    }

    @Test
    fun aRefusedClaimShowsTheServicesOwnWordsAndItsCode() {
        render(
            AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool),
            linkedGame = GamesAdmin.CHESS_LISTING_ID,
            txHash = "ab".repeat(32),
            outcome = AdminOutcome.Refused("Only the current owner of AppChain #3 may record this deposit.", "forbidden"),
        )

        compose.onNodeWithText("The service refused it", substring = true).assertExists()
        compose.onNodeWithText("Only the current owner of AppChain #3", substring = true).assertExists()
        compose.onNodeWithText("forbidden", substring = true).assertExists()
    }

    @Test
    fun anUndeliveredClaimSaysTheOutcomeIsUnknownNotRefused() {
        render(
            AdminRoles(chainOwner = "aa".repeat(32), games = listOf(chess), pool = pool),
            linkedGame = GamesAdmin.CHESS_LISTING_ID,
            txHash = "ab".repeat(32),
            outcome = AdminOutcome.Unsent("The games service did not answer (timed out)."),
        )

        compose.onNodeWithText("Outcome unknown", substring = true).assertExists()
        // The one instruction that matters: the claim may have landed, so re-read before signing again.
        compose.onNodeWithText("Re-read the pool before signing again", substring = true).assertExists()
        // And the refusal title must not appear for a request the service may never have received.
        compose.onNodeWithText("The service refused it", substring = true).assertDoesNotExist()
    }

    /**
     * The state this screen was photographed in: a phone with no session.
     *
     * The catalog was never read, so nothing about it may be asserted — and the pool, which needs no session, is
     * shown from its own read instead of being reported as unreadable.
     */
    @Test
    fun aCatalogBehindASessionSaysSignInRatherThanNoListing() {
        render(
            AdminRoles(
                chainOwner = "aa".repeat(32),
                games = emptyList(),
                pool = pool,
                catalogProblem = "sign in with your wallet first",
                catalogNeedsSignIn = true,
                problem = "Sign in with your wallet: the owner view of the catalog is behind a session.",
            ),
        )

        compose.onNodeWithText("cannot tell whether the listing exists", substring = true).assertExists()
        compose.onNodeWithText("Your catalog holds no Chess listing", substring = true).assertDoesNotExist()
        // Unread, not unknown: a read that did not happen blames no listing.
        compose.onNodeWithText("Registrant unread", substring = true).assertExists()
        // The pool answered, so its numbers are on screen rather than a "could not be read".
        compose.onNodeWithTag("admin-pool-funded").assertExists()
    }

    @Test
    fun aFailedCatalogReadIsNotReportedAsNoListing() {
        render(
            AdminRoles(
                chainOwner = "aa".repeat(32),
                catalogProblem = "The games service is unavailable.",
                problem = "The catalog could not be read: The games service is unavailable.",
            ),
        )

        compose.onNodeWithText("cannot tell whether the listing exists", substring = true).assertExists()
        compose.onNodeWithText("Your catalog holds no Chess listing", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Registrant unread", substring = true).assertExists()
    }

    @Test
    fun aPoolThatCouldNotBeReadCarriesTheServicesReason() {
        render(
            AdminRoles(
                chainOwner = "aa".repeat(32),
                games = listOf(chess),
                pool = null,
                poolProblem = "The games service did not answer (timed out).",
            ),
        )

        compose.onNodeWithTag("admin-pool-note").assertExists()
        compose.onNodeWithText("Nothing here is a zero balance", substring = true).assertExists()
        compose.onNodeWithText("did not answer", substring = true).assertExists()
    }

    @Test
    fun anUnsignedOutcomeSaysNoKeyWasUsed() {
        render(
            AdminRoles(chainOwner = null, games = listOf(chess), pool = pool),
            outcome = AdminOutcome.Unsigned("The chain's owner is unknown, so this wallet cannot prove it may fund the pool."),
        )

        // Distinct from a refusal: a refusal means a proof existed and was rejected.
        compose.onNodeWithText("Nothing was signed", substring = true).assertExists()
        compose.onNodeWithText("cannot prove it may fund the pool", substring = true).assertExists()
    }
}
