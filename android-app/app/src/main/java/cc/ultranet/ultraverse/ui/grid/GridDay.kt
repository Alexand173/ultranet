package cc.ultranet.ultraverse.ui.grid

import android.content.Context
import cc.ultranet.ultraverse.data.UltraNetOperatorApi
import org.json.JSONObject
import java.security.SecureRandom
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/** UltraGrid is AppChain #1: the day's puzzles are bound to that chain's anchors. */
internal const val GRID_CHAIN_ID = 1

/**
 * Which ten puzzles are being played, and where their seed came from.
 *
 * An **official** day is built from the wallet's own address and the previous UltraGrid anchor read off the
 * public ledger, so the phone, the server and an auditor rebuild the same ten boards for that address. A
 * **practice** day is what the phone falls back to when there is no unlocked wallet or the ledger cannot be
 * read: it is derived under its own domain from a salt kept on this phone, it is a different set for every
 * install, and nothing played on it may ever be sent anywhere.
 */
internal class GridDay(
    val date: String,
    val chainId: Int,
    val previousRoot: ByteArray,
    /** Sequence of the anchor whose root seeded this day; null when there was none or for practice. */
    val anchorSequence: Long?,
    val official: Boolean,
    /** Why the day is not official, in words for the screen. */
    val note: String?,
    /** The wallet this board belongs to. Null for a practice board, which belongs to nobody. */
    val player: ByteArray? = null,
    /** The salt a practice board is derived under. Null for an official board. */
    val practiceSalt: ByteArray? = null,
) {
    fun seed(): ByteArray = if (official) {
        // An official board is derived *for this wallet*. Without its address there is no board to build,
        // which is why a locked wallet gets a practice set instead of somebody else's day.
        val owner = player ?: error("grid day $date is official but carries no player")
        GridEngine.dailySeedV2(chainId, date, previousRoot, owner)
            ?: error("grid day $date has an invalid seed input")
    } else {
        val salt = practiceSalt ?: error("practice day $date carries no salt")
        GridEngine.practiceSeed(chainId, date, previousRoot, salt)
            ?: error("practice day $date has an invalid seed input")
    }

    /** Progress is kept per day and per kind, because a practice set is a different set of puzzles. */
    val progressKey: String get() = if (official) date else "$date/practice"

    val rootHex: String get() = previousRoot.joinToString("") { "%02x".format(it) }
}

private val ZERO_ROOT = ByteArray(32)

/** `YYYY-MM-DD` in UTC. A day of puzzles is a UTC day, so every phone agrees where it begins. */
internal fun utcDate(epochSeconds: Long): String =
    SimpleDateFormat("yyyy-MM-dd", Locale.ROOT)
        .apply { timeZone = TimeZone.getTimeZone("UTC") }
        .format(Date(epochSeconds * 1000))

/** A 32-byte value from 64 hex characters: an address and an anchor root have the same shape. */
private fun decodeHex32(hex: String): ByteArray? {
    if (hex.length != 64) return null
    return runCatching {
        ByteArray(32) { hex.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
    }.getOrNull()
}

internal fun practiceDay(date: String, reason: String, salt: ByteArray): GridDay = GridDay(
    date = date,
    chainId = GRID_CHAIN_ID,
    previousRoot = ZERO_ROOT,
    anchorSequence = null,
    official = false,
    note = reason,
    player = null,
    practiceSalt = salt,
)

/**
 * Read today's seed input from the chain: the root of the latest UltraGrid anchor mined **before 00:00
 * UTC** of today, or 32 zero bytes if there was none. That "before midnight" rule is the spec's
 * (`docs/ULTRAGRID_GAME_SPEC.md` §2): it fixes a day's puzzles by something already on L1 before the
 * day began.
 *
 * The day belongs to [address]. Without an unlocked wallet there is no official board — a practice board
 * stands in for it, derived under its own domain from [salt], and it can never be submitted.
 *
 * Any failure to read the ledger yields a practice day rather than a guess, because a guessed root
 * would silently build puzzles nobody else has.
 */
internal suspend fun loadGridDay(
    address: String?,
    salt: ByteArray,
    api: UltraNetOperatorApi = UltraNetOperatorApi(),
    nowSeconds: Long = System.currentTimeMillis() / 1000,
): GridDay {
    val date = utcDate(nowSeconds)
    val player = address?.let(::decodeHex32)
        ?: return practiceDay(date, "Unlock the wallet to play today's board.", salt)
    val dayStart = nowSeconds / 86_400 * 86_400
    return try {
        val chain = api.appChainLedger().chains.firstOrNull { it.id == GRID_CHAIN_ID }
            ?: return practiceDay(
                date,
                "UltraGrid (AppChain #$GRID_CHAIN_ID) is not on the ledger this node reports.",
                salt,
            )

        // Walk back from the newest anchors in pages until one predates today.
        var from = (chain.anchorCount - PAGE + 1).coerceAtLeast(1)
        var found: cc.ultranet.ultraverse.data.AppChainAnchorRecord? = null
        while (true) {
            val page = api.appChainAnchors(GRID_CHAIN_ID, limit = PAGE.toInt(), from = from)
            found = page.lastOrNull { it.blockTimestamp < dayStart }
            if (found != null || from <= 1) break
            from = (from - PAGE).coerceAtLeast(1)
        }

        if (found == null) {
            GridDay(date, GRID_CHAIN_ID, ZERO_ROOT, anchorSequence = null, official = true, note = null, player = player)
        } else {
            val root = decodeHex32(found.stateRoot)
                ?: return practiceDay(
                    date,
                    "The ledger returned an anchor root that is not 64 hex characters.",
                    salt,
                )
            GridDay(
                date,
                GRID_CHAIN_ID,
                root,
                anchorSequence = found.sequence,
                official = true,
                note = null,
                player = player,
            )
        }
    } catch (error: Exception) {
        practiceDay(
            date,
            "The chain's last anchor could not be read (${error.message ?: error.javaClass.simpleName}).",
            salt,
        )
    }
}

private const val PAGE = 50L

/**
 * The salt a practice board is derived under, kept on this phone.
 *
 * It is generated once with [SecureRandom] and then persisted, so practice puzzles stay the same from one
 * launch to the next — without it the board would change under the player mid-day. It is deliberately not
 * derived from anything: practice must not be reproducible by the server, because nothing played there is
 * ever sent to it.
 */
internal class GridPracticeSaltStore(context: Context) {
    private val preferences = context.applicationContext
        .getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)

    fun salt(): ByteArray {
        preferences.getString(KEY, null)?.let { stored ->
            runCatching { ByteArray(stored.length / 2) { stored.substring(it * 2, it * 2 + 2).toInt(16).toByte() } }
                .getOrNull()
                ?.takeIf { it.size == SALT_BYTES }
                ?.let { return it }
        }
        val fresh = ByteArray(SALT_BYTES).also { SecureRandom().nextBytes(it) }
        preferences.edit().putString(KEY, fresh.joinToString("") { "%02x".format(it) }).commit()
        return fresh
    }

    fun clear() {
        preferences.edit().remove(KEY).commit()
    }

    private companion object {
        const val PREFERENCES_NAME = "ultraverse.grid.practice"
        const val KEY = "salt"
        const val SALT_BYTES = 32
    }
}

/**
 * The better of what this phone holds and what the service recorded, per level.
 *
 * Neither number is a claim about the other: a win proved here may be cheaper than the one that was recorded,
 * and a level recorded on another device is one this phone has never seen. The smaller count is kept, because
 * a tick means "this level is done", not "this is what the service thinks it cost".
 */
internal fun mergeRecorded(existing: Map<Int, Int>, recorded: Map<Int, Int>): Map<Int, Int> {
    if (recorded.isEmpty()) return existing
    val merged = existing.toMutableMap()
    recorded.forEach { (level, turns) ->
        if (level < 0 || turns < 0) return@forEach
        val previous = merged[level]
        if (previous == null || turns < previous) merged[level] = turns
    }
    return merged
}

/**
 * Best verified turn count per level, kept on this phone. It is a convenience for ticking off levels, not a
 * proof of anything: nothing here is sent to a server or recorded on the chain. What the service recorded for
 * today arrives through [GridProgressStore.merge], which is the only way a level this phone never played can
 * still be ticked.
 */
internal class GridProgressStore(context: Context) {
    private val preferences = context.applicationContext
        .getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)

    private fun load(): JSONObject =
        runCatching { JSONObject(preferences.getString(KEY, null) ?: "{}") }.getOrDefault(JSONObject())

    /** Level -> fewest turns, for one day. */
    fun solved(progressKey: String): Map<Int, Int> {
        val day = load().optJSONObject(progressKey) ?: return emptyMap()
        return day.keys().asSequence().mapNotNull { level ->
            level.toIntOrNull()?.let { it to day.optInt(level, -1) }
        }.filter { it.second >= 0 }.toMap()
    }

    /** Keeps the better of the stored and the new count, and forgets days older than [MAX_DAYS]. */
    fun record(progressKey: String, level: Int, turns: Int): Map<Int, Int> {
        val all = load()
        val day = all.optJSONObject(progressKey) ?: JSONObject().also { all.put(progressKey, it) }
        val previous = day.optInt(level.toString(), Int.MAX_VALUE)
        if (turns < previous) day.put(level.toString(), turns)
        prune(all)
        preferences.edit().putString(KEY, all.toString()).commit()
        return solved(progressKey)
    }

    /**
     * Takes in the wins the games service recorded for the day.
     *
     * The service is the authority for what was recorded, so this is how a reinstall or a second phone learns
     * that today's board is finished. Where both sides know a level the cheaper count is kept
     * ([mergeRecorded]); no merge here can make a level unsolved that either side holds.
     */
    fun merge(progressKey: String, recorded: Map<Int, Int>): Map<Int, Int> {
        if (recorded.isEmpty()) return solved(progressKey)
        val all = load()
        val day = all.optJSONObject(progressKey) ?: JSONObject().also { all.put(progressKey, it) }
        mergeRecorded(solved(progressKey), recorded).forEach { (level, turns) -> day.put(level.toString(), turns) }
        prune(all)
        preferences.edit().putString(KEY, all.toString()).commit()
        return solved(progressKey)
    }

    private fun prune(all: JSONObject) {
        val keep = all.keys().asSequence().toList().sortedDescending().take(MAX_DAYS).toSet()
        all.keys().asSequence().toList().filterNot { it in keep }.forEach { all.remove(it) }
    }

    fun clear() {
        preferences.edit().clear().commit()
    }

    private companion object {
        const val PREFERENCES_NAME = "ultraverse.grid"
        const val KEY = "solved"
        const val MAX_DAYS = 28
    }
}
