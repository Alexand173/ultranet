package cc.ultranet.ultraverse

import androidx.test.ext.junit.runners.AndroidJUnit4
import cc.ultranet.ultraverse.wallet.AdminProofSigner
import cc.ultranet.ultraverse.wallet.GameIdentityRequest
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.PoolFundingRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Pins the two digests, which need the native library and so cannot live in a JVM test.
 *
 * The expected values are the vectors the website signs: `games-admin-signing.test.ts` asserts `5f93b595…` for a
 * `pool-fund` claim on the same fixture, and `chess-identity-link.test.mjs` asserts `97ba7d28…` for the link. The
 * service re-derives both from the request body, so a regression in either encoder fails here rather than at the
 * point where an operator's proof is refused with `ProofInvalid`.
 *
 * The signature is checked by verifying it, not by pinning its bytes: a hardcoded signature is a blob nobody can
 * regenerate, and it would fail on any change to the fixture key rather than on a change to the encoding.
 */
@RunWith(AndroidJUnit4::class)
class AdminProofDigestTest {

    private val claim = PoolFundingRequest(
        chainId = 7,
        gameId = "0123456789abcdef0123456789abcdef",
        txHash = "ab".repeat(32),
    )

    private val link = GameIdentityRequest(
        chainId = 3,
        listingId = "3ad5f0381149fa50cf608fa87c4e5b48",
        runtimeId = "530bc94d06453de7d659cf0c5ca53487",
    )

    @Test
    fun thePoolFundingDigestIsTheServicesDigest() {
        val digest = AdminProofSigner.digest(
            AdminProofSigner.poolFundingPreimage(claim, "0123456789abcdef0123456789abcdef", 1_764_000_000L),
        )
        assertEquals("5f93b5958ae7eb8d4e8580b82379a1e7ba4d8dbd20e3cb8a523f55f6a9444022", hex(digest))
    }

    @Test
    fun theIdentityDigestIsTheServicesDigest() {
        val digest = AdminProofSigner.digest(
            AdminProofSigner.gameIdentityPreimage(link, "00112233445566778899aabbccddeeff", 1_797_800_000L),
        )
        assertEquals("97ba7d28641782e7aa1a9b6f3627ee12dd61dbb04a8b38c04f8d538699c0fbf4", hex(digest))
    }

    @Test
    fun aSignatureOverOneProofDoesNotVerifyAgainstTheOther() {
        val seed = ByteArray(32) { it.toByte() }
        val publicKey = NativeDilithium.publicKey(seed)
        val claimDigest = AdminProofSigner.digest(
            AdminProofSigner.poolFundingPreimage(claim, "0123456789abcdef0123456789abcdef", 1_764_000_000L),
        )
        val linkDigest = AdminProofSigner.digest(
            AdminProofSigner.gameIdentityPreimage(link, "00112233445566778899aabbccddeeff", 1_797_800_000L),
        )

        val signature = NativeDilithium.sign(seed, claimDigest)
        assertTrue("the signature must verify over the digest it was made on", NativeDilithium.verify(publicKey, claimDigest, signature))
        // One digest cannot be swapped for another: this is what stops a claim being replayed as a link.
        assertFalse(NativeDilithium.verify(publicKey, linkDigest, signature))

        // And the two layouts really do produce different 32 bytes from overlapping fixtures, which is the whole
        // reason the encoders are separate functions.
        assertFalse(hex(claimDigest) == hex(linkDigest))
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
