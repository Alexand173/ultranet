package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi.MatchReport
import cc.ultranet.ultraverse.ui.chess.CHESS_CHAIN_ID
import cc.ultranet.ultraverse.ui.chess.CHESS_REGISTRY_ID
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.PvpLobbyFlow
import cc.ultranet.ultraverse.ui.chess.PvpLobbyOutcome
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.SignedGameMessage
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The declaration half of PvP: what each side signs, and what is refused instead of assumed.
 *
 * Signing is stubbed here — the native library is not loadable in a JVM test — but every byte the flow would sign is
 * the preimage this test recomputes, and every byte it would send is the declaration it captures.
 */
class PvpLobbyFlowTest {

    private val me = "1".repeat(64)
    private val host = "2".repeat(64)
    private val code = "a1b2c3d4e5f60718"
    private val nonce = "0123456789abcdef"
    private val declaredAt = 1_798_000_000L

    private class Recorder {
        var declaration: MatchDeclaration? = null
        var answer: GamesResult<MatchReport> = GamesResult.Ok(report())
        var read: GamesResult<MatchReport> = GamesResult.Ok(report())
        var preimages = mutableListOf<String>()
    }

    private fun flow(
        recorder: Recorder,
        wallet: String? = me,
        report: () -> MatchReport = { report(state = "pending", white = me, black = host) },
    ): PvpLobbyFlow = PvpLobbyFlow(
        address = { wallet },
        sign = { preimage ->
            recorder.preimages += GameEventSigner.toHex(preimage)
            SignedGameMessage(
                address = wallet ?: me,
                publicKeyHex = "ab".repeat(16),
                signatureHex = "cd".repeat(16),
            )
        },
        declare = { declaration ->
            recorder.declaration = declaration
            recorder.answer
        },
        read = { _, _ -> recorder.read.also { recorder.read = GamesResult.Ok(report()) } },
        newMatchId = { code },
        newNonce = { nonce },
        nowMillis = { declaredAt * 1_000L },
    )

    @Test
    fun creatingNamesBothWalletsAndSignsTheDeclarationTheServiceWillCheck() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder).create(host)

        assertTrue("$outcome", outcome is PvpLobbyOutcome.Created)
        val created = outcome as PvpLobbyOutcome.Created
        assertEquals("a1b2 c3d4 e5f6 0718", cc.ultranet.ultraverse.data.MatchCode.format(created.code))

        val declaration = recorder.declaration
        assertNotNull("nothing was sent", declaration)
        declaration!!
        assertEquals("create", declaration.action)
        assertEquals(CHESS_REGISTRY_ID, declaration.gameId)
        assertEquals(CHESS_CHAIN_ID, declaration.chainId)
        assertEquals(code, declaration.matchId)
        assertEquals("this wallet is white", me, declaration.white)
        assertEquals("the host is black", host, declaration.black)
        assertEquals(nonce, declaration.nonce)
        assertEquals(declaredAt, declaration.timestamp)

        // The signature is over the match declaration and nothing else: the same bytes the service rebuilds.
        val expected = GameEventSigner.matchPreimage(
            gameId = CHESS_REGISTRY_ID,
            chainId = CHESS_CHAIN_ID,
            matchId = code,
            white = me,
            black = host,
            nonce = nonce,
            timestamp = declaredAt,
        )
        assertEquals(GameEventSigner.toHex(expected), recorder.preimages.single())
    }

    @Test
    fun joiningSignsTheTermsTheCreatorSignedAndNotFreshOnes() = runBlocking {
        val recorder = Recorder()
        // The service's answer, not this phone's memory: the creator's nonce and timestamp.
        recorder.read = GamesResult.Ok(
            report(
                state = "pending",
                white = host,
                black = me,
                nonce = "aaaabbbbccccdddd",
                timestamp = 1_797_000_123L,
            ),
        )
        val outcome = flow(recorder).join("A1B2-C3D4-E5F6-0718")

        assertTrue("$outcome", outcome is PvpLobbyOutcome.Joined)
        val declaration = recorder.declaration!!
        assertEquals("join", declaration.action)
        assertEquals("aaaabbbbccccdddd", declaration.nonce)
        assertEquals(1_797_000_123L, declaration.timestamp)
        assertEquals(host, declaration.white)
        assertEquals(me, declaration.black)
        assertNull("a Classic acceptance names no ruleset", declaration.mode)
        assertEquals(
            GameEventSigner.toHex(
                GameEventSigner.matchPreimage(
                    gameId = CHESS_REGISTRY_ID,
                    chainId = CHESS_CHAIN_ID,
                    matchId = code,
                    white = host,
                    black = me,
                    nonce = "aaaabbbbccccdddd",
                    timestamp = 1_797_000_123L,
                ),
            ),
            recorder.preimages.single(),
        )
    }

    /**
     * Accepting an Anti-Chess match: the signature and the body have to be the same statement.
     *
     * The service rebuilds the message from the row and the request, so a `v2` signature in a body that named no
     * ruleset is a signature over one statement attached to another — refused, and with a sentence about the ruleset
     * that the player did not cause. This test pins both halves: the body names `anti` and the bytes are `v2`.
     */
    @Test
    fun acceptingAnAntiMatchNamesTheRulesetInTheBodyAndInTheBytes() = runBlocking {
        val recorder = Recorder()
        recorder.read = GamesResult.Ok(
            report(
                state = "pending",
                white = host,
                black = me,
                nonce = "aaaabbbbccccdddd",
                timestamp = 1_797_000_123L,
                mode = "anti",
            ),
        )
        val outcome = flow(recorder).join("A1B2-C3D4-E5F6-0718")

        assertTrue("$outcome", outcome is PvpLobbyOutcome.Joined)
        val declaration = recorder.declaration!!
        assertEquals("join", declaration.action)
        assertEquals("the body names the ruleset the row does", "anti", declaration.mode)

        // And the signature is over the second domain, with the ruleset between the players and the nonce.
        val signed = recorder.preimages.single()
        assertTrue(
            "the acceptance is a v2 declaration: $signed",
            signed.startsWith("556c7472614e65742f67616d652d6d617463682f7632"),
        )
        assertEquals(
            GameEventSigner.toHex(
                GameEventSigner.matchPreimage(
                    gameId = CHESS_REGISTRY_ID,
                    chainId = CHESS_CHAIN_ID,
                    matchId = code,
                    white = host,
                    black = me,
                    nonce = "aaaabbbbccccdddd",
                    timestamp = 1_797_000_123L,
                    mode = "anti",
                ),
            ),
            signed,
        )
        // The two acceptances are different statements, not one with a spare field.
        assertNotEquals(
            GameEventSigner.toHex(
                GameEventSigner.matchPreimage(
                    gameId = CHESS_REGISTRY_ID,
                    chainId = CHESS_CHAIN_ID,
                    matchId = code,
                    white = host,
                    black = me,
                    nonce = "aaaabbbbccccdddd",
                    timestamp = 1_797_000_123L,
                ),
            ),
            signed,
        )
    }

    @Test
    fun aMatchThisWalletCreatedIsNotAcceptedOnItsOwnBehalf() = runBlocking {
        val recorder = Recorder()
        recorder.read = GamesResult.Ok(report(state = "pending", white = me, black = host))
        val outcome = flow(recorder).join(code)
        assertTrue("$outcome", outcome is PvpLobbyOutcome.Refused)
        assertEquals("you_declared_it", (outcome as PvpLobbyOutcome.Refused).code)
        assertNull("nothing may be signed for it", recorder.declaration)
    }

    @Test
    fun aSecondJoinOnAnActiveMatchIsRetryNotFailure() = runBlocking {
        val recorder = Recorder()
        recorder.read = GamesResult.Ok(report(state = "active", white = host, black = me))
        val outcome = flow(recorder).join(code)
        assertTrue("$outcome", outcome is PvpLobbyOutcome.Waiting)
        assertNull("an active match needs no second signature", recorder.declaration)
    }

    @Test
    fun aCodeThatIsNotSixteenHexCharactersNeverReachesTheService() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder).join("a1b2 c3d4 e5f6")
        assertTrue("$outcome", outcome is PvpLobbyOutcome.Refused)
        assertEquals("invalid_code", (outcome as PvpLobbyOutcome.Refused).code)
        assertNull(recorder.declaration)
    }

    @Test
    fun aMatchBetweenTwoOtherWalletsIsRefusedBeforeSigning() = runBlocking {
        val recorder = Recorder()
        recorder.read = GamesResult.Ok(report(state = "pending", white = "3".repeat(64), black = host))
        val outcome = flow(recorder).join(code)
        assertEquals("not_your_match", (outcome as PvpLobbyOutcome.Refused).code)
        assertNull(recorder.declaration)
    }

    @Test
    fun aMatchThatPredatesTheRecordedTermsIsRefusedRatherThanGuessed() = runBlocking {
        val recorder = Recorder()
        recorder.read = GamesResult.Ok(
            report(state = "pending", white = host, black = me, nonce = null, timestamp = null),
        )
        val outcome = flow(recorder).join(code)
        assertEquals("terms_missing", (outcome as PvpLobbyOutcome.Refused).code)
        assertNull("a digest guessed from a different nonce would be refused by the service", recorder.declaration)
    }

    @Test
    fun aLockedWalletSignsNothing() = runBlocking {
        val recorder = Recorder()
        val outcome = flow(recorder, wallet = null).create(host)
        assertEquals(PvpLobbyOutcome.WalletLocked, outcome)
        assertNull(recorder.declaration)
    }

    @Test
    fun aStakeOfSomebodyElsesAddressIsRefusedBeforeSigning() = runBlocking {
        val recorder = Recorder()
        assertEquals(
            "invalid_address",
            (flow(recorder).create("not-an-address") as PvpLobbyOutcome.Refused).code,
        )
        assertEquals("same_wallet", (flow(recorder).create(me) as PvpLobbyOutcome.Refused).code)
        assertNull(recorder.declaration)
    }

    private companion object {
        fun report(
            state: String = "pending",
            white: String = "1".repeat(64),
            black: String = "2".repeat(64),
            nonce: String? = "0123456789abcdef",
            timestamp: Long? = 1_798_000_000L,
            whiteStake: String? = null,
            blackStake: String? = null,
            mode: String = "classic",
        ) = MatchReport(
            matchId = "a1b2c3d4e5f60718",
            state = state,
            digest = "00".repeat(32),
            signer = white,
            nonce = nonce,
            timestamp = timestamp,
            whiteStake = whiteStake,
            blackStake = blackStake,
            mode = mode,
            white = white,
            black = black,
        )
    }
}
