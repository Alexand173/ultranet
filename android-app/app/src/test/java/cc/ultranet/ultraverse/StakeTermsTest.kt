package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.wallet.AccountSnapshot
import cc.ultranet.ultraverse.wallet.FeeEstimate
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.stakeTermsOf
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * The terms a stake is signed over, and the one rule that matters about them: the clock is the server's.
 *
 * A phone that computed `expires_at` from its own clock would sign a transfer the node may already consider stale,
 * and the player would be told their stake was refused for a reason they cannot see or fix. These tests pin that
 * the base time comes from the node's answer, that a node which does not answer leaves nothing signed, and that a
 * fee quoted for a different transfer is not reused.
 */
class StakeTermsTest {

    private val serverNow = 1_798_000_000L

    private fun snapshot(nonce: Long = 7) = AccountSnapshot(
        address = "1".repeat(64),
        balanceBaseUnits = 5_000,
        nonce = nonce,
        decimals = 6,
        updatedAt = serverNow,
    )

    private fun estimate(amount: Long = GameEventSigner.STAKE_UNITS, fee: Long = 10) = FeeEstimate(
        recipient = "2".repeat(64),
        amountBaseUnits = amount,
        feeBaseUnits = fee,
        gasLimit = 21_000,
        gasPrice = 1,
        totalBaseUnits = amount + fee,
    )

    @Test
    fun theTermsAreTheNodesNumbersAndTheNodesClock() {
        val terms = stakeTermsOf(snapshot(), estimate(), serverNow, lifetimeSeconds = 3_600)

        assertEquals(7L, terms?.accountNonce)
        assertEquals(10L, terms?.fee)
        assertEquals(21_000L, terms?.gasLimit)
        assertEquals(1L, terms?.gasPrice)
        assertEquals("the server's clock, not the phone's", serverNow, terms?.serverNowSeconds)
        assertEquals(3_600L, terms?.lifetimeSeconds)
    }

    @Test
    fun aNodeThatDoesNotSayTheTimeLeavesNothingToSign() {
        // No fallback to `System.currentTimeMillis()`: a timestamp nobody authoritative agreed to is not a term.
        assertNull(stakeTermsOf(snapshot(), estimate(), serverNowSeconds = null, lifetimeSeconds = 3_600))
        assertNull(stakeTermsOf(snapshot(), estimate(), serverNowSeconds = 0L, lifetimeSeconds = 3_600))
        assertNull(stakeTermsOf(snapshot(), estimate(), serverNowSeconds = -1L, lifetimeSeconds = 3_600))
    }

    @Test
    fun aFeeQuotedForAnotherTransferIsNotReused() {
        // The estimate is per amount: the fee on a 100-unit stake is not the fee on anything else.
        assertNull(stakeTermsOf(snapshot(), estimate(amount = 5_000), serverNow, lifetimeSeconds = 3_600))
    }

    @Test
    fun unusableNumbersAreRefusedRatherThanSigned() {
        assertNull("a negative nonce", stakeTermsOf(snapshot(nonce = -1), estimate(), serverNow, 3_600))
        assertNull("a negative fee", stakeTermsOf(snapshot(), estimate(fee = -1), serverNow, 3_600))
        assertNull("no gas limit", stakeTermsOf(snapshot(), estimate().copy(gasLimit = 0), serverNow, 3_600))
        assertNull("no gas price", stakeTermsOf(snapshot(), estimate().copy(gasPrice = 0), serverNow, 3_600))
        assertNull("a deadline with no time left", stakeTermsOf(snapshot(), estimate(), serverNow, 0))
    }

    @Test
    fun aChangedNonceMakesDifferentTermsSoTheStakeIsSignedAgain() {
        // The node increments the nonce once the transfer lands. Terms that differ must not be reused, which is
        // what makes a second attempt after a *completed* transfer a new signature and not the same one.
        val first = stakeTermsOf(snapshot(nonce = 7), estimate(), serverNow, 3_600)
        val second = stakeTermsOf(snapshot(nonce = 8), estimate(), serverNow, 3_600)

        assertEquals(7L, first?.accountNonce)
        assertEquals(8L, second?.accountNonce)
        assertEquals(true, first != second)
    }
}
