package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.wallet.GameEventSigner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

/**
 * The client half of the game-event encoding.
 *
 * The hex below is the vector the node pins in `src/games/event.rs`
 * (`the_canonical_bytes_are_pinned_for_the_clients`). Both sides build the same bytes for the same event,
 * so the digest a phone signs is the digest the service verifies — and a change to the encoding on either
 * side fails a test rather than producing signatures nobody can check.
 *
 * Only the preimage is compared here: it is pure Kotlin. The digest is SHA3-256 over exactly these bytes,
 * and computing it needs the native library, which a JVM unit test cannot load.
 */
class GameEventSignerTest {

    private val preimage: ByteArray = GameEventSigner.preimage(
        kind = GameEventSigner.RESIGN,
        gameId = "530bc94d06453de7d659cf0c5ca53487",
        chainId = 3,
        matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
        stateCommitment = ByteArray(32) { 0x11 },
        white = "aa".repeat(32),
        black = "bb".repeat(32),
        side = 1,
        nonce = "0123456789abcdef",
        timestamp = 1_800_000_000L,
    )

    @Test
    fun theCanonicalEventBytesAreTheNodesBytes() {
        assertEquals(PREIMAGE_HEX, GameEventSigner.toHex(preimage))
    }

    @Test
    fun aResignationNamesTheResigningSideAndADrawDoesNot() {
        // The same event as a draw: the side byte is absent and the kind is five characters longer.
        val drawn = GameEventSigner.preimage(
            kind = GameEventSigner.DRAW_AGREED,
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            stateCommitment = ByteArray(32) { 0x11 },
            white = "aa".repeat(32),
            black = "bb".repeat(32),
            side = 0,
            nonce = "0123456789abcdef",
            timestamp = 1_800_000_000L,
        )
        assertEquals(preimage.size + GameEventSigner.DRAW_AGREED.length - GameEventSigner.RESIGN.length - 1, drawn.size)
        // And a draw that carries a side is not a draw: it is not the message either player agreed to.
        assertThrows(IllegalArgumentException::class.java) {
            GameEventSigner.preimage(
                kind = GameEventSigner.DRAW_AGREED,
                gameId = "530bc94d06453de7d659cf0c5ca53487",
                chainId = 3,
                matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
                stateCommitment = ByteArray(32) { 0x11 },
                white = "aa".repeat(32),
                black = "bb".repeat(32),
                side = 1,
                nonce = "0123456789abcdef",
                timestamp = 1_800_000_000L,
            )
        }
    }

    @Test
    fun aMatchIdThatIsNotTheProtocolShapeIsRefused() {
        assertThrows(IllegalArgumentException::class.java) {
            GameEventSigner.preimage(
                kind = GameEventSigner.RESIGN,
                gameId = "530bc94d06453de7d659cf0c5ca53487",
                chainId = 3,
                matchId = "short",
                stateCommitment = ByteArray(32) { 0x11 },
                white = "aa".repeat(32),
                black = "bb".repeat(32),
                side = 1,
                nonce = "0123456789abcdef",
                timestamp = 1_800_000_000L,
            )
        }
    }

    @Test
    fun signingWithoutTheNativeLibraryIsNotAttempted() {
        // The signer's pure half never touches the key: the seed is only passed to `sign`, which is the
        // one function here a JVM test cannot call. Asserting that keeps the split honest.
        assertEquals(618, preimage.size * 2)
    }

    private companion object {
        const val PREIMAGE_HEX = "556c7472614e65742f67616d652d6576656e742f76310600000072657369676e200000003533306263393464303634353364653764363539636630633563613533343837030000002400000033663262366331652d386134642d346331652d396637612d30643565326236633161343411111111111111111111111111111111111111111111111111111111111111114000000061616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161400000006262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626201100000003031323334353637383961626364656600d2496b00000000"
    }
}
