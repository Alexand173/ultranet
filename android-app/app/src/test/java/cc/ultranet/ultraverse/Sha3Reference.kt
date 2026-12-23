package cc.ultranet.ultraverse

/**
 * SHA3-256, in Kotlin, for tests only.
 *
 * A JVM unit test cannot load `libdilithium`, so the one step of a stake that needs it — hashing the envelope and
 * the preimage — is done here instead of being left unasserted. That is only worth having if this implementation
 * is not trusted either: it is checked against three vectors computed elsewhere (the Rust `matches.rs` test, the
 * Web client's pinned values, and the envelope a node would parse), and a mistake in it fails those, not the
 * protocol.
 *
 * FIPS 202: rate 136 bytes, domain suffix 0x06, 32 bytes of output, Keccak-f[1600] with 24 rounds.
 */
internal object Sha3Reference {

    private const val RATE = 136
    private const val ROUNDS = 24

    private val ROUND_CONSTANTS = longArrayOf(
        0x0000000000000001uL.toLong(), 0x0000000000008082uL.toLong(), 0x800000000000808auL.toLong(), 0x8000000080008000uL.toLong(),
        0x000000000000808buL.toLong(), 0x0000000080000001uL.toLong(), 0x8000000080008081uL.toLong(), 0x8000000000008009uL.toLong(),
        0x000000000000008auL.toLong(), 0x0000000000000088uL.toLong(), 0x0000000080008009uL.toLong(), 0x000000008000000auL.toLong(),
        0x000000008000808buL.toLong(), 0x800000000000008buL.toLong(), 0x8000000000008089uL.toLong(), 0x8000000000008003uL.toLong(),
        0x8000000000008002uL.toLong(), 0x8000000000000080uL.toLong(), 0x000000000000800auL.toLong(), 0x800000008000000auL.toLong(),
        0x8000000080008081uL.toLong(), 0x8000000000008080uL.toLong(), 0x0000000080000001uL.toLong(), 0x8000000080008008uL.toLong(),
    )

    /** Rotation offsets for rho, by lane index `x + 5y`. */
    private val ROTATIONS = intArrayOf(
        0, 1, 62, 28, 27,
        36, 44, 6, 55, 20,
        3, 10, 43, 25, 39,
        41, 45, 15, 21, 8,
        18, 2, 61, 56, 14,
    )

    fun sha3_256(message: ByteArray): ByteArray {
        val state = LongArray(25)
        val padded = pad(message)
        var offset = 0
        while (offset < padded.size) {
            for (lane in 0 until RATE / 8) {
                var value = 0L
                for (byte in 0 until 8) {
                    value = value or ((padded[offset + lane * 8 + byte].toLong() and 0xFFL) shl (8 * byte))
                }
                state[lane] = state[lane] xor value
            }
            permute(state)
            offset += RATE
        }
        val digest = ByteArray(32)
        for (index in digest.indices) {
            digest[index] = (state[index / 8] ushr (8 * (index % 8))).toByte()
        }
        state.fill(0)
        padded.fill(0)
        return digest
    }

    private fun pad(message: ByteArray): ByteArray {
        val blocks = message.size / RATE + 1
        val padded = ByteArray(blocks * RATE)
        message.copyInto(padded)
        padded[message.size] = 0x06
        padded[padded.size - 1] = (padded[padded.size - 1].toInt() or 0x80).toByte()
        return padded
    }

    private fun permute(state: LongArray) {
        val c = LongArray(5)
        val b = LongArray(25)
        for (round in 0 until ROUNDS) {
            // theta
            for (x in 0 until 5) {
                c[x] = state[x] xor state[x + 5] xor state[x + 10] xor state[x + 15] xor state[x + 20]
            }
            for (x in 0 until 5) {
                val d = c[(x + 4) % 5] xor c[(x + 1) % 5].rotateLeft(1)
                for (y in 0 until 5) state[x + 5 * y] = state[x + 5 * y] xor d
            }
            // rho and pi
            for (x in 0 until 5) {
                for (y in 0 until 5) {
                    b[y + 5 * ((2 * x + 3 * y) % 5)] = state[x + 5 * y].rotateLeft(ROTATIONS[x + 5 * y])
                }
            }
            // chi
            for (y in 0 until 5) {
                for (x in 0 until 5) {
                    state[x + 5 * y] = b[x + 5 * y] xor (b[(x + 1) % 5 + 5 * y].inv() and b[(x + 2) % 5 + 5 * y])
                }
            }
            // iota
            state[0] = state[0] xor ROUND_CONSTANTS[round]
        }
        c.fill(0)
        b.fill(0)
    }

    private fun Long.rotateLeft(bits: Int): Long = (this shl bits) or (this ushr (64 - bits))
}
