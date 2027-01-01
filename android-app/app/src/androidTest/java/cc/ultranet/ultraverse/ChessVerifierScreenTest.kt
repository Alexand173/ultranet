package cc.ultranet.ultraverse

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.ui.games.CHESS_CHAIN_OWNER
import cc.ultranet.ultraverse.ui.games.ChessVerifierBody
import cc.ultranet.ultraverse.ui.games.RefereePackage
import cc.ultranet.ultraverse.ui.games.RefereeSubmission
import cc.ultranet.ultraverse.ui.games.RefereeVector
import cc.ultranet.ultraverse.ui.games.SignOutcome
import cc.ultranet.ultraverse.ui.games.SubmitOutcome
import cc.ultranet.ultraverse.ui.games.VerifierRequest
import cc.ultranet.ultraverse.ui.theme.UltraVerseTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What the screen says, in the states that decide whether a key is used.
 *
 * Four of them matter and none is cosmetic: a package that does not hold together must offer no button; a wallet that
 * is not the chain's owner must say so instead of signing; the digest, nonce and time must be readable before the
 * signature exists; and a signature that exists must not be filable by the same tap that made it.
 */
@RunWith(AndroidJUnit4::class)
class ChessVerifierScreenTest {

    @get:Rule
    val compose = createComposeRule()

    private val digest = "ab".repeat(32)
    private val nonce = "00112233445566778899aabbccddeeff"
    private val timestamp = 1_767_290_400L

    private val submission = RefereeSubmission(
        gameId = "530bc94d06453de7d659cf0c5ca53487",
        chainId = 3,
        version = 2,
        moduleHashHex = "3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c",
        abiVersion = 1,
        verifierClass = "replay",
        inputSchema = "result/v2",
        outputSchema = "judgement/v1",
        fuel = 5_000_000L,
        memoryPages = 16,
        maxInputBytes = 4096,
        maxRunMs = 2_000L,
        vectors = listOf(
            RefereeVector(
                name = "castling/kingside",
                inputHashHex = "11".repeat(32),
                expectedOutputHashHex = "22".repeat(32),
                inputHex = "00",
                expectedOutputHex = "33".repeat(38),
            ),
        ),
        testVectorsHash = ByteArray(32),
    )

    private val prepared = VerifierRequest(submission = submission, nonce = nonce, timestamp = timestamp, digestHex = digest)

    private fun render(
        packageState: RefereePackage? = RefereePackage.Loaded(submission),
        attempt: VerifierRequest? = prepared,
        signed: SignOutcome.Signed? = null,
        outcome: SubmitOutcome? = null,
        note: String? = null,
        walletAddress: String? = CHESS_CHAIN_OWNER,
        walletUnlocked: Boolean = true,
        secondsLeft: Long? = 240L,
        expired: Boolean = false,
    ) {
        compose.setContent {
            UltraVerseTheme(darkTheme = true) {
                ChessVerifierBody(
                    packageState = packageState,
                    prepared = attempt,
                    signed = signed,
                    outcome = outcome,
                    note = note,
                    walletAddress = walletAddress,
                    walletUnlocked = walletUnlocked,
                    busy = false,
                    secondsLeft = secondsLeft,
                    expired = expired,
                    onSign = {},
                    onSubmit = {},
                    onRefresh = {},
                    onOpenWallet = {},
                    onBack = {},
                )
            }
        }
    }

    @Test
    fun theRefereeAndItsVectorCountAreShownBeforeAnySignature() {
        render()

        compose.onNodeWithTag("verifier-referee").assertIsDisplayed()
        compose.onNodeWithText("result/v2").assertIsDisplayed()
        compose.onNodeWithTag("verifier-vectors-pill").assertIsDisplayed()
    }

    @Test
    fun theDigestNonceAndTimeAreShownBeforeTheKeyIsUsed() {
        render()

        compose.onNodeWithTag("verifier-digest-value").assertIsDisplayed()
        compose.onNodeWithTag("verifier-digest").assertIsDisplayed()
        // The nonce is a fact, not a caption: it is what the service checks the attempt against.
        compose.onNodeWithText(nonce).assertIsDisplayed()
        compose.onNodeWithTag("verifier-window").assertIsDisplayed()
    }

    @Test
    fun theOwnerMaySignOnceTheWalletIsUnlocked() {
        render()

        compose.onNodeWithTag("verifier-owner-pill").assertIsDisplayed()
        compose.onNodeWithTag("verifier-sign").assertIsEnabled()
    }

    @Test
    fun aLockedWalletIsAskedForItsPasswordRatherThanOfferedASignature() {
        render(walletUnlocked = false)

        compose.onNodeWithTag("verifier-sign").assertIsNotEnabled()
        compose.onNodeWithText("Unlock the wallet: the signature is made with its key.")
            .performScrollTo().assertIsDisplayed()
    }

    @Test
    fun aWalletThatIsNotTheOwnerIsToldSoAndOfferedTheWalletInstead() {
        render(walletAddress = "22".repeat(32))

        compose.onNodeWithTag("verifier-sign").assertIsNotEnabled()
        compose.onNodeWithTag("verifier-open-wallet").assertIsDisplayed()
        compose.onNodeWithText("not the owner").assertIsDisplayed()
    }

    @Test
    fun aPackageThatDoesNotHoldTogetherOffersNothingToSign() {
        render(
            packageState = RefereePackage.Broken("Vector x's input does not hash to the value the package claims."),
            attempt = null,
        )

        compose.onNodeWithTag("verifier-broken").assertIsDisplayed()
        compose.onNodeWithTag("verifier-sign").assertDoesNotExist()
    }

    @Test
    fun aSignatureIsShownWithItsOwnFilingActionAndNoSignatureButton() {
        render(signed = SignOutcome.Signed(prepared, publicKeyHex = "ab".repeat(2592), signatureHex = "cd".repeat(4627)))

        compose.onNodeWithTag("verifier-signature").performScrollTo().assertIsDisplayed()
        compose.onNodeWithTag("verifier-submit").assertIsEnabled()
        // The button that made the signature is gone: filing is a second decision, taken after reading it.
        compose.onNodeWithTag("verifier-sign").assertDoesNotExist()
        compose.onNodeWithText("SIGNED, NOT SENT").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun anAcceptedSubmissionSaysFilingIsNotApproval() {
        render(
            signed = SignOutcome.Signed(prepared, publicKeyHex = "ab".repeat(2592), signatureHex = "cd".repeat(4627)),
            outcome = SubmitOutcome.Accepted(verifierId = "ef".repeat(16), status = "submitted"),
        )

        compose.onNodeWithTag("verifier-outcome").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Filed as submitted").performScrollTo().assertIsDisplayed()
        // The sentence that keeps a 201 from reading as "chess now pays".
        compose.onNodeWithText("it did not approve it", substring = true).performScrollTo().assertIsDisplayed()
    }

    @Test
    fun aRefusedSubmissionKeepsTheServicesOwnWords() {
        render(
            signed = SignOutcome.Signed(prepared, publicKeyHex = "ab".repeat(2592), signatureHex = "cd".repeat(4627)),
            outcome = SubmitOutcome.Refused(code = "proof_invalid", message = "the owner proof did not verify"),
        )

        compose.onNodeWithText("the owner proof did not verify (proof_invalid)")
            .performScrollTo().assertIsDisplayed()
    }

    @Test
    fun anExpiredAttemptAsksForAFreshSignatureRatherThanFiling() {
        render(secondsLeft = -1L, expired = true)

        compose.onNodeWithTag("verifier-sign").assertIsNotEnabled()
        compose.onNodeWithText("Sign a fresh request").assertIsDisplayed()
    }
}
