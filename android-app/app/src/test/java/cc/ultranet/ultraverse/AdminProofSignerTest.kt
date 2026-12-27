package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.wallet.AdminProofSigner
import cc.ultranet.ultraverse.wallet.GameIdentityRequest
import cc.ultranet.ultraverse.wallet.PoolFundingRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.charset.StandardCharsets

/**
 * The client half of the two game-administration encodings.
 *
 * The expected bytes are written out in the chunks the service writes them, so this also documents the layout:
 * where the chain id sits, which string is the v1 "name", and that the identity form has no action word. The
 * fixtures are the website's own (`games-admin-signing.test.ts` signs `5f93b595…`, `chess-identity-link.test.mjs`
 * signs `97ba7d28…`), so all three clients are pinned to one vector per proof.
 *
 * Only the preimage is compared here: it is pure Kotlin. The digest is SHA3-256 over exactly these bytes and
 * computing it needs the native library, which a JVM unit test cannot load — `AdminProofDigestTest` pins that half.
 */
class AdminProofSignerTest {

    private val claim = PoolFundingRequest(
        chainId = 7,
        gameId = GAME,
        txHash = TX,
    )

    private val link = GameIdentityRequest(
        chainId = CHAIN,
        listingId = LISTING,
        runtimeId = RUNTIME,
    )

    @Test
    fun thePoolFundingBytesAreTheOnesTheWebsiteSigns() {
        assertEquals(
            // "UltraNet/game-admin/v1"
            DOMAIN_ADMIN +
                // u32le(9) || "pool-fund"
                "09000000" + "706f6f6c2d66756e64" +
                // u32le(7) — the chain, straight after the action
                "07000000" +
                // u32le(32) || game id
                "20000000" + ascii(GAME) +
                // u32le(64) || transaction hash
                "40000000" + ascii(TX) +
                // u32le(0) || "" and u32le(0) || "" — description and status, present and empty
                "00000000" + "00000000" +
                // u32le(32) || nonce
                "20000000" + ascii(NONCE) +
                // u64le(1764000000)
                "0081246900000000",
            hex(AdminProofSigner.poolFundingPreimage(claim, NONCE, WHEN)),
        )
    }

    @Test
    fun theIdentityBytesAreTheOnesTheWebsiteSigns() {
        assertEquals(
            // "UltraNet/game-identity/v1"
            DOMAIN_IDENTITY +
                // u32le(32) || listing id
                "20000000" + ascii(LISTING) +
                // u32le(32) || runtime id
                "20000000" + ascii(RUNTIME) +
                // u32le(32) || nonce
                "20000000" + ascii(LINK_NONCE) +
                // u32le(3) — the chain comes after the three strings here, not after the action
                "03000000" +
                // u64le(1797800000)
                "4040286b00000000",
            hex(AdminProofSigner.gameIdentityPreimage(link, LINK_NONCE, WHEN_LINK)),
        )
    }

    @Test
    fun theChainIdSitsAfterTheActionInOneLayoutAndAfterTheStringsInTheOther() {
        // The same field values through both encoders. They must not agree: a shared writer would put the chain in
        // one place for both shapes, and the digest that produced would be refused as `ProofInvalid` — the same
        // answer a bad signature gets, so the mistake would look like a wrong key.
        val asClaim = AdminProofSigner.poolFundingPreimage(
            PoolFundingRequest(chainId = CHAIN, gameId = LISTING, txHash = TX),
            LINK_NONCE,
            WHEN_LINK,
        )
        val asLink = AdminProofSigner.gameIdentityPreimage(
            GameIdentityRequest(chainId = CHAIN, listingId = LISTING, runtimeId = RUNTIME),
            LINK_NONCE,
            WHEN_LINK,
        )
        assertNotEquals(hex(asClaim), hex(asLink))

        // And the position, not just the total: in the v1 form the chain follows the action — the 22-byte domain,
        // then u32le(9) and "pool-fund", so byte 35 — while in the identity form it is the four bytes before the
        // timestamp's eight.
        assertEquals("03000000", hex(asClaim.copyOfRange(35, 39)))
        assertEquals("030000004040286b00000000", hex(asLink.copyOfRange(asLink.size - 12, asLink.size)))
    }

    @Test
    fun everyMalformedFieldIsRefusedBeforeAnyKeyIsTouched() {
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.poolFundingPreimage(claim.copy(txHash = "AB".repeat(32)), NONCE, WHEN)
        }
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.poolFundingPreimage(claim.copy(txHash = "ab".repeat(31)), NONCE, WHEN)
        }
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.poolFundingPreimage(claim.copy(txHash = "zz".repeat(32)), NONCE, WHEN)
        }
        // The 4-character internal id is not a registry id and must not be accepted as one.
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.poolFundingPreimage(claim.copy(gameId = "grid"), NONCE, WHEN)
        }
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.poolFundingPreimage(claim.copy(chainId = 0), NONCE, WHEN)
        }
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.poolFundingPreimage(claim, "0123456789abcde", WHEN)
        }
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.gameIdentityPreimage(link.copy(runtimeId = RUNTIME.take(31)), LINK_NONCE, WHEN_LINK)
        }
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.gameIdentityPreimage(link, LINK_NONCE, -1L)
        }
    }

    @Test
    fun aFreshNonceIsThirtyTwoLowercaseHexCharactersAndDoesNotRepeat() {
        val first = AdminProofSigner.freshNonce()
        val second = AdminProofSigner.freshNonce()

        assertEquals(32, first.length)
        assertTrue("the nonce must be lowercase hex: $first", first.all { it in "0123456789abcdef" })
        assertNotEquals(first, second)
        // The service's floor is 16 characters (`check_nonce`), so a generated one must be inside it.
        AdminProofSigner.poolFundingPreimage(claim, first, WHEN)
    }

    @Test
    fun theRolesAreTheOnesTheServiceChecksAndBothMustHold() {
        val wallet = "aa".repeat(32)

        // Chain owner and listing registrant: both pass, including a 0x prefix and uppercase on the wire.
        AdminProofSigner.requireOwnerRoles(
            address = wallet,
            chainOwner = "0x${wallet.uppercase()}",
            listingOwner = wallet.uppercase(),
            chainLabel = "AppChain #3",
            subject = "link this listing",
        )

        // Owning the chain is not enough when the wallet did not register the listing. `link_chess_identity`
        // compares the signing address with `listing.created_by` after `authorize_digest` has already agreed on
        // the owner, so both have to be this wallet.
        val notRegistrant = assertThrows(IllegalStateException::class.java) {
            AdminProofSigner.requireOwnerRoles(
                address = wallet,
                chainOwner = wallet,
                listingOwner = "bb".repeat(32),
                chainLabel = "AppChain #3",
                subject = "link this listing",
            )
        }
        assertTrue(
            "the refusal must name the listing, not the chain: ${notRegistrant.message}",
            notRegistrant.message!!.contains("registered this listing"),
        )

        val notOwner = assertThrows(IllegalStateException::class.java) {
            AdminProofSigner.requireOwnerRoles(
                address = wallet,
                chainOwner = "bb".repeat(32),
                listingOwner = wallet,
                chainLabel = "AppChain #3",
                subject = "record this deposit",
            )
        }
        assertTrue(
            "the refusal must name the chain owner: ${notOwner.message}",
            notOwner.message!!.contains("current owner of AppChain #3"),
        )

        // A value that is not an address is a failed read, not a wrong wallet, and says so.
        assertThrows(IllegalArgumentException::class.java) {
            AdminProofSigner.requireOwnerRoles(wallet, "not-an-address", null, "AppChain #3", "record this deposit")
        }
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    /** The bytes of an ASCII field, which is what the digest commits to. */
    private fun ascii(value: String): String = hex(value.toByteArray(StandardCharsets.UTF_8))

    private companion object {
        /** "UltraNet/game-admin/v1" and "UltraNet/game-identity/v1", as the digest sees them. */
        const val DOMAIN_ADMIN = "556c7472614e65742f67616d652d61646d696e2f7631"
        const val DOMAIN_IDENTITY = "556c7472614e65742f67616d652d6964656e746974792f7631"

        /** The website's fixtures: `GAME`, `NONCE`, `WHEN` from games-admin-signing.test.ts. */
        const val GAME = "0123456789abcdef0123456789abcdef"
        const val NONCE = "0123456789abcdef0123456789abcdef"
        /** Not `const`: a `repeat` call is not a constant expression. */
        val TX = "ab".repeat(32)
        const val WHEN = 1_764_000_000L

        /** The link's own fixtures, from chess-identity-link.test.mjs. */
        const val LISTING = "3ad5f0381149fa50cf608fa87c4e5b48"
        const val RUNTIME = "530bc94d06453de7d659cf0c5ca53487"
        const val LINK_NONCE = "00112233445566778899aabbccddeeff"
        const val WHEN_LINK = 1_797_800_000L
        const val CHAIN = 3
    }
}
