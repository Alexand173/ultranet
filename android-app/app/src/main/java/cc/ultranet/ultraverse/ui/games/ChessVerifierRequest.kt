package cc.ultranet.ultraverse.ui.games

import android.content.res.AssetManager
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.nio.charset.StandardCharsets

/**
 * The chess referee submission, as the phone must reproduce it to sign it.
 *
 * The service (`src/games/verifier.rs`) signs one 32-byte digest over the whole submission: the game, the module,
 * its limits, a commitment over the test vectors, and a fresh nonce and timestamp. The phone therefore has to build
 * the same bytes in the same order, from the same package the repository committed — otherwise the owner's signature
 * is over something nobody can post, and the refusal arrives as an opaque 401.
 *
 * Two rules make that safe to do on a phone:
 *
 * * **The package is re-checked, not trusted.** Every vector's `input_hash` and `expected_output_hash` are recomputed
 *   here from the vector's own bytes, and a mismatch refuses the whole request before a signature exists. A package
 *   that has been edited after review is the one case where signing it would approve something nobody read.
 * * **The digest shown is the digest signed.** [submissionDigest] is pure and takes the hash function as a parameter,
 *   so the same code runs on the device (native SHA3) and in a JVM test (a Kotlin reference), and the value the
 *   screen prints is the value the key signs. There is no second path that could hash something else.
 *
 * Nothing here holds a key, opens a socket, or decides anything: it builds bytes. The signing is
 * `WalletController.signDigest`, and the submission is a separate, explicit step.
 */

/** Chess's registry identity, not the catalog listing: the registry refuses a listing id. */
internal const val CHESS_VERIFIER_GAME_ID = "530bc94d06453de7d659cf0c5ca53487"

/** Ultra Chess's AppChain. The service reads the chain's current owner and compares it with the signer. */
internal const val CHESS_VERIFIER_CHAIN_ID = 3

/**
 * The account that owns AppChain 3 today, as the ledger reports it.
 *
 * Shown so the screen can say "this wallet is not the owner" *before* a signature is produced, rather than letting
 * the service answer `403 only the current owner of AppChain #3 may do that`. It is a display fact, not an
 * authority: the node re-reads its own owner, and an ownership transfer makes this constant stale rather than wrong
 * in a way that could authorise anything.
 */
internal const val CHESS_CHAIN_OWNER = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"

/** Where the committed package is shipped inside the app. */
internal const val CHESS_REFEREE_ASSET = "games/chess-referee-v2.json"

/** The domain separator of the submission digest (`verifier::PROOF_DOMAIN`). */
internal const val VERIFIER_PROOF_DOMAIN = "UltraNet/verifier-admin/v1"

/** The domain separator of the vector commitment (`verifier::vectors_hash`). */
internal const val VERIFIER_VECTORS_DOMAIN = "UltraNet/verifier-vectors/v1"

/** The action word inside the digest. A submission is its own action, not a re-signed approval. */
internal const val VERIFIER_SUBMIT_ACTION = "submit"

/** How long a signed submission stays acceptable: the service's proof window, in seconds. */
internal const val VERIFIER_PROOF_WINDOW_SECONDS = 300L

/** One test vector, exactly as the package carries it. */
internal data class RefereeVector(
    val name: String,
    val inputHashHex: String,
    val expectedOutputHashHex: String,
    val inputHex: String,
    val expectedOutputHex: String,
)

/**
 * The referee submission the owner signs, minus the four fields each attempt supplies.
 *
 * [testVectorsHash] is a commitment over the vectors in their submitted order. The service recomputes it and refuses
 * an approval whose stored vectors no longer hash to it, so it is computed here from the same list that is posted —
 * never carried in the package, where an edit could leave the commitment and the vectors disagreeing.
 */
internal data class RefereeSubmission(
    val gameId: String,
    val chainId: Int,
    val version: Int,
    val moduleHashHex: String,
    val abiVersion: Int,
    val verifierClass: String,
    val inputSchema: String,
    val outputSchema: String,
    val fuel: Long,
    val memoryPages: Int,
    val maxInputBytes: Int,
    val maxRunMs: Long,
    val vectors: List<RefereeVector>,
    val testVectorsHash: ByteArray,
)

/** One prepared attempt: the digest, and the two fields it was made from. */
internal data class VerifierRequest(
    val submission: RefereeSubmission,
    val nonce: String,
    val timestamp: Long,
    val digestHex: String,
)

/** What became of reading the shipped package. */
internal sealed interface RefereePackage {
    data class Loaded(val submission: RefereeSubmission) : RefereePackage

    /**
     * The package does not hold together. [reason] says which rule it broke, because "the referee package is invalid"
     * leaves an operator with nothing to do; "vector 7's input does not hash to the value it claims" does.
     */
    data class Broken(val reason: String) : RefereePackage
}

/**
 * Read the package shipped in `assets/` and check it against itself.
 *
 * [sha3] is passed in rather than called directly so the device can use the native implementation and a JVM test the
 * reference one; the checks are the same either way.
 */
internal fun readRefereePackage(
    assets: AssetManager,
    sha3: (ByteArray) -> ByteArray,
): RefereePackage {
    val text = try {
        assets.open(CHESS_REFEREE_ASSET).bufferedReader(StandardCharsets.UTF_8).use { it.readText() }
    } catch (error: Exception) {
        return RefereePackage.Broken("The referee package is missing from this build (${error.message ?: "no asset"}).")
    }
    val json = runCatching { JSONObject(text) }.getOrNull()
        ?: return RefereePackage.Broken("The referee package is not JSON this build can read.")
    return parseRefereePackage(json, sha3)
}

/**
 * Parse and self-check a referee package.
 *
 * The rules are the ones `verifier::validate_submission` enforces, minus the ones only a signer can break: a
 * submission the phone refuses here is one the service would refuse too, and refusing it locally is what keeps the
 * owner from signing a request that cannot land.
 */
internal fun parseRefereePackage(json: JSONObject, sha3: (ByteArray) -> ByteArray): RefereePackage {
    val gameId = json.optString("game_id")
    if (gameId != CHESS_VERIFIER_GAME_ID) {
        return RefereePackage.Broken("The package is filed under game $gameId, not chess's registry id.")
    }
    val chainId = json.optInt("chain_id", 0)
    if (chainId != CHESS_VERIFIER_CHAIN_ID) {
        return RefereePackage.Broken("The package names AppChain #$chainId; chess is AppChain #$CHESS_VERIFIER_CHAIN_ID.")
    }
    val version = json.optInt("version", 0)
    if (version <= 0) return RefereePackage.Broken("The package names version $version.")
    val moduleHash = json.optString("module_hash").lowercase()
    if (!isHex(moduleHash) || moduleHash.length != 64) {
        return RefereePackage.Broken("The module hash is not 32 bytes of hex.")
    }
    val abiVersion = json.optInt("abi_version", 0)
    if (abiVersion <= 0) return RefereePackage.Broken("The package names ABI $abiVersion.")
    val verifierClass = json.optString("verifier_class").trim()
    if (verifierClass.isEmpty()) return RefereePackage.Broken("The package names no verifier class.")
    val inputSchema = json.optString("input_schema")
    val outputSchema = json.optString("output_schema")
    if (inputSchema.isEmpty() || outputSchema.isEmpty()) {
        return RefereePackage.Broken("The package does not name its input and output schemas.")
    }
    val maxInputBytes = json.optInt("max_input_bytes", 0)
    if (maxInputBytes <= 0) return RefereePackage.Broken("The package sets no input limit.")

    val rows = json.optJSONArray("test_vectors")
        ?: return RefereePackage.Broken("The package carries no test vectors.")
    if (rows.length() == 0 || rows.length() > 64) {
        return RefereePackage.Broken("The package carries ${rows.length()} vectors; the registry accepts 1 to 64.")
    }
    val vectors = ArrayList<RefereeVector>(rows.length())
    var previous: String? = null
    for (index in 0 until rows.length()) {
        val row = rows.optJSONObject(index)
            ?: return RefereePackage.Broken("Vector $index is not an object.")
        val name = row.optString("name")
        if (name.isEmpty()) return RefereePackage.Broken("Vector $index has no name.")
        // The registry stores vectors and requires their names strictly ascending, which is also what makes the
        // commitment's order canonical rather than a property of however this list happens to be written.
        if (previous != null && name <= previous) {
            return RefereePackage.Broken("Vector $index ($name) is not after ${previous}.")
        }
        previous = name

        val input = row.optString("input").lowercase()
        val expected = row.optString("expected_output").lowercase()
        if (input.isEmpty() || expected.isEmpty()) {
            return RefereePackage.Broken("Vector $name does not carry its bytes.")
        }
        if (!isHex(input) || input.length % 2 != 0) return RefereePackage.Broken("Vector $name's input is not hex.")
        if (!isHex(expected) || expected.length % 2 != 0) {
            return RefereePackage.Broken("Vector $name's expected output is not hex.")
        }
        val inputBytes = hexToBytes(input)
        val expectedBytes = hexToBytes(expected)
        if (inputBytes.size > maxInputBytes) {
            return RefereePackage.Broken("Vector $name is longer than the package's own input limit.")
        }
        // 38 bytes: one verdict byte, one ruleset byte, and a 36-byte digest. A different length is a different ABI.
        if (expectedBytes.size != 38) {
            return RefereePackage.Broken("Vector $name's expected output is ${expectedBytes.size} bytes, not 38.")
        }

        val claimedInput = row.optString("input_hash").lowercase()
        val claimedExpected = row.optString("expected_output_hash").lowercase()
        if (!isHex(claimedInput) || claimedInput.length != 64) {
            return RefereePackage.Broken("Vector $name has no 32-byte input hash.")
        }
        if (!isHex(claimedExpected) || claimedExpected.length != 64) {
            return RefereePackage.Broken("Vector $name has no 32-byte expected-output hash.")
        }
        // The check that makes shipping the package worth anything: the bytes decide, not the promise about them.
        if (toHex(sha3(inputBytes)) != claimedInput) {
            return RefereePackage.Broken("Vector $name's input does not hash to the value the package claims.")
        }
        if (toHex(sha3(expectedBytes)) != claimedExpected) {
            return RefereePackage.Broken("Vector $name's expected output does not hash to the value it claims.")
        }

        vectors.add(
            RefereeVector(
                name = name,
                inputHashHex = claimedInput,
                expectedOutputHashHex = claimedExpected,
                inputHex = input,
                expectedOutputHex = expected,
            ),
        )
    }

    return RefereePackage.Loaded(
        RefereeSubmission(
            gameId = gameId,
            chainId = chainId,
            version = version,
            moduleHashHex = moduleHash,
            abiVersion = abiVersion,
            verifierClass = verifierClass,
            inputSchema = inputSchema,
            outputSchema = outputSchema,
            fuel = json.optLong("fuel", 0),
            memoryPages = json.optInt("memory_pages", 0),
            maxInputBytes = maxInputBytes,
            maxRunMs = json.optLong("max_run_ms", 0),
            vectors = vectors,
            testVectorsHash = vectorsHash(vectors, sha3),
        ),
    )
}

/**
 * `verifier::vectors_hash`, byte for byte: the domain, then per vector its length-prefixed name and its two hashes.
 *
 * The order matters and is the submitted order, which [parseRefereePackage] has already checked is ascending by name.
 */
internal fun vectorsHash(vectors: List<RefereeVector>, sha3: (ByteArray) -> ByteArray): ByteArray {
    val out = ByteArrayOutputStream()
    out.write(VERIFIER_VECTORS_DOMAIN.toByteArray(StandardCharsets.UTF_8))
    for (vector in vectors) {
        text(out, vector.name)
        out.write(hexToBytes(vector.inputHashHex))
        out.write(hexToBytes(vector.expectedOutputHashHex))
    }
    return sha3(out.toByteArray())
}

/**
 * `verifier::submit_digest`, byte for byte.
 *
 * The layout is the service's, not this app's: the domain, the action, the game id, two u32s, the module hash, the
 * ABI, three names, four limits, the vector commitment, the nonce and the timestamp. Every integer is little-endian
 * and every string is prefixed with its length as a u32 — the same convention as every other proof in the service.
 * An independent signer reads this function, so it has to be the list the service hashes.
 */
internal fun submissionDigest(
    submission: RefereeSubmission,
    nonce: String,
    timestamp: Long,
    sha3: (ByteArray) -> ByteArray,
): ByteArray {
    val out = ByteArrayOutputStream()
    out.write(VERIFIER_PROOF_DOMAIN.toByteArray(StandardCharsets.UTF_8))
    text(out, VERIFIER_SUBMIT_ACTION)
    text(out, submission.gameId)
    u32(out, submission.chainId.toLong())
    u32(out, submission.version.toLong())
    out.write(hexToBytes(submission.moduleHashHex))
    u32(out, submission.abiVersion.toLong())
    text(out, submission.verifierClass)
    text(out, submission.inputSchema)
    text(out, submission.outputSchema)
    u64(out, submission.fuel)
    u32(out, submission.memoryPages.toLong())
    u32(out, submission.maxInputBytes.toLong())
    u64(out, submission.maxRunMs)
    out.write(submission.testVectorsHash)
    text(out, nonce)
    u64(out, timestamp)
    return sha3(out.toByteArray())
}

/**
 * The body of `POST /api/games/verifiers`.
 *
 * The service's struct is `deny_unknown_fields`, so this key set is exact: one extra key is a 400 and one missing key
 * is a 400. Built from the submission and the signature rather than from screen state, so what is sent is what was
 * signed.
 */
internal fun verifierSubmitBody(
    submission: RefereeSubmission,
    nonce: String,
    timestamp: Long,
    publicKeyHex: String,
    signatureHex: String,
): JSONObject {
    val vectors = JSONArray()
    for (vector in submission.vectors) {
        vectors.put(
            JSONObject()
                .put("name", vector.name)
                .put("input_hash", vector.inputHashHex)
                .put("expected_output_hash", vector.expectedOutputHashHex)
                .put("input", vector.inputHex)
                .put("expected_output", vector.expectedOutputHex),
        )
    }
    return JSONObject()
        .put("game_id", submission.gameId)
        .put("chain_id", submission.chainId)
        .put("version", submission.version)
        .put("module_hash", submission.moduleHashHex)
        .put("abi_version", submission.abiVersion)
        .put("verifier_class", submission.verifierClass)
        .put("input_schema", submission.inputSchema)
        .put("output_schema", submission.outputSchema)
        .put("fuel", submission.fuel)
        .put("memory_pages", submission.memoryPages)
        .put("max_input_bytes", submission.maxInputBytes)
        .put("max_run_ms", submission.maxRunMs)
        .put("test_vectors", vectors)
        .put("nonce", nonce)
        .put("timestamp", timestamp)
        .put("public_key", publicKeyHex)
        .put("signature", signatureHex)
}

/** Whether a signed attempt is still inside the service's window, measured against the phone's clock. */
internal fun hasExpired(request: VerifierRequest, nowSeconds: Long): Boolean =
    kotlin.math.abs(nowSeconds - request.timestamp) > VERIFIER_PROOF_WINDOW_SECONDS

/** Lowercase hex of [bytes]; the app's one encoder, so a hash and a key read the same way. */
internal fun toHex(bytes: ByteArray): String {
    val builder = StringBuilder(bytes.size * 2)
    for (byte in bytes) {
        val value = byte.toInt() and 0xFF
        builder.append(HEX[value ushr 4]).append(HEX[value and 0x0F])
    }
    return builder.toString()
}

/** Bytes of a hex string; callers have already established that it is hex of even length. */
internal fun hexToBytes(value: String): ByteArray {
    require(value.length % 2 == 0) { "hex of odd length" }
    val bytes = ByteArray(value.length / 2)
    for (index in bytes.indices) {
        val high = HEX.indexOf(value[index * 2])
        val low = HEX.indexOf(value[index * 2 + 1])
        require(high >= 0 && low >= 0) { "not hex" }
        bytes[index] = ((high shl 4) or low).toByte()
    }
    return bytes
}

/** Whether [value] is lowercase hex, the only spelling the registry accepts for a hash. */
internal fun isHex(value: String): Boolean = value.isNotEmpty() && value.all { it in '0'..'9' || it in 'a'..'f' }

private const val HEX = "0123456789abcdef"

private fun text(out: ByteArrayOutputStream, value: String) {
    val bytes = value.toByteArray(StandardCharsets.UTF_8)
    u32(out, bytes.size.toLong())
    out.write(bytes)
}

private fun u32(out: ByteArrayOutputStream, value: Long) {
    for (shift in 0 until 4) out.write(((value ushr (8 * shift)) and 0xFF).toInt())
}

private fun u64(out: ByteArrayOutputStream, value: Long) {
    for (shift in 0 until 8) out.write(((value ushr (8 * shift)) and 0xFF).toInt())
}
