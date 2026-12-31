package cc.ultranet.ultraverse.data

import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import kotlin.math.floor

/**
 * The public Games catalog, read from the same service the website reads.
 *
 * One endpoint carries it — `GET /api/games/explore`, the published-and-active games — and the payload is
 * the one `website/src/lib/games.ts` reads, so the phone and the site cannot drift into showing different
 * catalogs. "Published" is not a decision this app makes: the service returns only games whose owner has
 * published them, and a game with no `published_at` never appears here at all.
 *
 * The rule is copied on purpose: this layer **refuses to add anything**, and refuses to coerce. The
 * website's reader is written in a language where `typeof` decides, so a field of the wrong JSON type is
 * ignored rather than converted — `"name": 12345` is not the name "12345", `"chain_id": "3"` is not
 * chain 3, and `"results_verified": "true"` is not a verified scheme. This reader applies the same
 * strictness with `as?` instead of trusting `optString`/`optLong`, which would happily coerce all three.
 * A row with no usable id or name is dropped rather than shown with a placeholder, an unrecognised enum is
 * carried as unknown rather than guessed, and an absent deployment flag is read as false.
 */
internal enum class CatalogHosting { ULTRANET_HOSTED, OWNER_HOSTED, UNKNOWN }

/** What the platform last observed about an owner-hosted endpoint. Unknown is the honest default. */
internal enum class CatalogEndpointStatus { HEALTHY, UNAVAILABLE, TIMEOUT, INVALID_RESPONSE, UNKNOWN }

internal data class CatalogGame(
    val gameId: String,
    val chainId: Long?,
    val name: String,
    val description: String,
    val category: String,
    val hosting: CatalogHosting,
    /** `none`, `entry`, `reward`, `entry_and_reward`, or `unknown`. A declared model is not an enabled one. */
    val tokenModel: String,
    /** The owner's registered entry point. Only ever an `https` URL with no embedded credentials. */
    val endpoint: String?,
    val resultsVerified: Boolean,
    val publishedAt: Long?,
    val endpointStatus: CatalogEndpointStatus,
    val endpointCheckedAt: Long?,
    /** `probe`, `announcement`, or `unknown`: who made the observation above. */
    val endpointSource: String,
    /**
     * The runtime this listing actually executes on, when the service runs the game itself.
     *
     * `null` for an ordinary catalog game, whose own row is the whole truth. Present for a built-in game, and
     * authoritative: the listing states what the catalog declares, this states what is switched on.
     */
    val runtime: CatalogRuntime?,
)

/** The approved reward terms a runtime enforces, read from its policy rather than from the deployment flags. */
internal data class CatalogRuntimeRewards(
    /** True only when the game's flag is on *and* an approved policy exists: a flag alone reserves nothing. */
    val enabled: Boolean,
    val units: Long,
    /** The eligible outcomes, as the policy names them (`win`, `tie`, `win,tie`). */
    val eligible: String,
    val perPlayerPerDay: Long,
    val perGamePerDay: Long,
    val policyVersion: Long?,
    /** `policy` when the terms come from an approved policy, `platform` when there is none to show. */
    val source: String,
)

/** What the runtime's pool holds. Totals only: no addresses, no hashes, no signer material. */
internal data class CatalogRuntimePool(
    val gameId: String,
    val funded: Long,
    val reserved: Long,
    val paid: Long,
    val available: Long,
)

/**
 * The execution identity behind a listing: the id the runtime, the judge, the policy and the pool are filed under.
 *
 * Deliberately not the listing's id, and the id this app must never substitute for one. [game] and [unit] arrive
 * from the service so this app keeps no listing-id table of its own, and [terms] is the sentence the service
 * composed for the screen, so the phone and the website cannot word one approved policy differently.
 */
internal data class CatalogRuntime(
    val gameId: String,
    val game: String,
    val unit: String,
    val chainId: Long,
    /** `native` — this service judges the game itself; `adapter` — an approved module does. */
    val verification: String,
    val verified: Boolean,
    val rewards: CatalogRuntimeRewards,
    val terms: String?,
    val pool: CatalogRuntimePool?,
)

/** The catalog plus the deployment's own ULTRA flags, which travel with the data rather than being assumed. */
internal data class CatalogSnapshot(
    val games: List<CatalogGame>,
    val entryPaymentsEnabled: Boolean,
    val rewardsEnabled: Boolean,
)

/** Why an answer could not be read. Kept as its own type so the screen can say what happened. */
internal sealed interface CatalogRead {
    data class Readable(val snapshot: CatalogSnapshot) : CatalogRead
    data class Unreadable(val reason: String) : CatalogRead
}

/**
 * What tapping a published game can do.
 *
 * [InApp] is a game this build carries a screen for; [External] is a game that runs on its owner's server;
 * [NotOffered] carries the reason a row has no action, which is shown in place of a button rather than
 * leaving a tap that does nothing.
 */
internal sealed interface LaunchVerdict {
    data class InApp(val screen: String) : LaunchVerdict
    data class External(val url: String) : LaunchVerdict
    data class NotOffered(val reason: String) : LaunchVerdict
}

private val GAME_ID_PATTERN = Regex("^[0-9a-f]{32}$")

/** The largest integer a JSON number can carry without losing precision — the web client's own ceiling. */
private const val MAX_SAFE_INTEGER = 9_007_199_254_740_991.0

private const val MAX_ENDPOINT_LENGTH = 300

/**
 * The raw value, or `null` when the key is absent or holds JSON `null`.
 *
 * Everything else below narrows the *type* rather than converting it. `optString` returns `"12345"` for
 * the number 12345 and `optLong` returns 3 for the string "3"; both would let a malformed payload become a
 * game the app then shows as real.
 */
private fun JSONObject.raw(name: String): Any? = if (has(name) && !isNull(name)) opt(name) else null

private fun JSONObject.text(name: String): String? = raw(name) as? String

private fun JSONObject.number(name: String): Long? {
    val value = raw(name) as? Number ?: return null
    val asDouble = value.toDouble()
    if (asDouble.isNaN() || asDouble.isInfinite()) return null
    if (asDouble < 0 || asDouble != floor(asDouble)) return null
    if (asDouble > MAX_SAFE_INTEGER) return null
    return value.toLong()
}

/** Only `true` is true: a string, a number or a missing key is not a verified result scheme. */
private fun JSONObject.boolean(name: String): Boolean = raw(name) as? Boolean ?: false

private fun hostingOf(value: String?): CatalogHosting = when (value) {
    "ultranet_hosted" -> CatalogHosting.ULTRANET_HOSTED
    "owner_hosted" -> CatalogHosting.OWNER_HOSTED
    else -> CatalogHosting.UNKNOWN
}

private fun tokenModelOf(value: String?): String = when (value) {
    "none", "entry", "reward", "entry_and_reward" -> value
    else -> "unknown"
}

private fun endpointStatusOf(value: String?): CatalogEndpointStatus = when (value) {
    "healthy" -> CatalogEndpointStatus.HEALTHY
    "unavailable" -> CatalogEndpointStatus.UNAVAILABLE
    "timeout" -> CatalogEndpointStatus.TIMEOUT
    "invalid_response" -> CatalogEndpointStatus.INVALID_RESPONSE
    else -> CatalogEndpointStatus.UNKNOWN
}

private fun endpointSourceOf(value: String?): String = when (value) {
    "probe", "announcement" -> value
    else -> "unknown"
}

/**
 * The owner's URL, or `null` when it must not be offered.
 *
 * Only `https` survives, and only without embedded credentials: `https://user:pass@host` would put
 * someone's password into an address bar this app opens. The same three refusals the web client makes.
 */
internal fun acceptedEndpoint(raw: String?): String? {
    val trimmed = raw?.trim().orEmpty()
    if (trimmed.isEmpty()) return null
    if (trimmed.length > MAX_ENDPOINT_LENGTH) return null
    val uri = runCatching { java.net.URI(trimmed) }.getOrNull() ?: return null
    if (!uri.scheme.equals("https", ignoreCase = true)) return null
    if (uri.host.isNullOrBlank()) return null
    if (uri.userInfo != null) return null
    return trimmed
}

/**
 * Terms a screen cannot read are not terms: half a policy would be shown as a promise, so a rewards block with
 * a missing number is dropped and the whole runtime with it.
 */
private fun parseRuntimeRewards(value: Any?): CatalogRuntimeRewards? {
    val row = value as? JSONObject ?: return null
    val units = row.number("units") ?: return null
    val perPlayerPerDay = row.number("per_player_per_day") ?: return null
    val perGamePerDay = row.number("per_game_per_day") ?: return null
    return CatalogRuntimeRewards(
        enabled = row.boolean("enabled"),
        units = units,
        eligible = row.text("eligible")?.trim().orEmpty(),
        perPlayerPerDay = perPlayerPerDay,
        perGamePerDay = perGamePerDay,
        policyVersion = row.number("policy_version"),
        source = if (row.text("source") == "policy") "policy" else "platform",
    )
}

private fun parseRuntimePool(value: Any?): CatalogRuntimePool? {
    val row = value as? JSONObject ?: return null
    val gameId = row.text("game_id")?.trim().orEmpty()
    if (!GAME_ID_PATTERN.matches(gameId)) return null
    val funded = row.number("funded") ?: return null
    val reserved = row.number("reserved") ?: return null
    val paid = row.number("paid") ?: return null
    val available = row.number("available") ?: return null
    return CatalogRuntimePool(gameId, funded, reserved, paid, available)
}

/**
 * The runtime behind a listing, or `null` when the service sent none.
 *
 * An unreadable block is dropped rather than half-trusted: a row that showed "rewards enabled" from a body it
 * could not parse would be making the claim the block exists to prevent. The same rule as the website's reader.
 */
internal fun parseRuntime(value: Any?): CatalogRuntime? {
    val row = value as? JSONObject ?: return null
    val gameId = row.text("game_id")?.trim().orEmpty()
    if (!GAME_ID_PATTERN.matches(gameId)) return null
    // Required, not decorative: these two are what stop one game being described in another's words.
    val game = row.text("game")?.trim().orEmpty()
    val unit = row.text("unit")?.trim().orEmpty()
    if (game.isEmpty() || unit.isEmpty()) return null
    val chainId = row.number("chain_id") ?: return null
    val verification = when (row.text("verification")) {
        "native" -> "native"
        "adapter" -> "adapter"
        else -> return null
    }
    val rewards = parseRuntimeRewards(row.raw("rewards")) ?: return null
    return CatalogRuntime(
        gameId = gameId,
        game = game,
        unit = unit,
        chainId = chainId,
        verification = verification,
        verified = row.boolean("verified"),
        rewards = rewards,
        terms = row.text("terms")?.trim()?.takeIf { it.isNotEmpty() },
        pool = parseRuntimePool(row.raw("pool")),
    )
}

internal fun parseGame(row: JSONObject): CatalogGame? {
    val gameId = row.text("game_id")?.trim().orEmpty()
    if (!GAME_ID_PATTERN.matches(gameId)) return null
    val name = row.text("name")?.trim().orEmpty()
    if (name.isEmpty()) return null
    val hosting = hostingOf(row.text("hosting_model")?.trim())
    return CatalogGame(
        gameId = gameId,
        chainId = row.number("chain_id"),
        name = name,
        description = row.text("description")?.trim().orEmpty(),
        category = row.text("category")?.trim()?.takeIf { it.isNotEmpty() } ?: "other",
        hosting = hosting,
        tokenModel = tokenModelOf(row.text("token_model")?.trim()),
        // The endpoint is only meaningful for a game somebody else hosts: on our own, it is an address the
        // platform does not run, and offering it would send a player somewhere the catalog never claimed.
        endpoint = if (hosting == CatalogHosting.OWNER_HOSTED) acceptedEndpoint(row.text("endpoint")) else null,
        resultsVerified = row.boolean("results_verified"),
        publishedAt = row.number("published_at"),
        endpointStatus = endpointStatusOf(row.text("endpoint_status")?.trim()),
        endpointCheckedAt = row.number("endpoint_checked_at"),
        endpointSource = endpointSourceOf(row.text("endpoint_source")?.trim()),
        runtime = parseRuntime(row.raw("runtime")),
    )
}

/** Newest first, and a game with no `published_at` sorts last instead of jumping to the top. */
internal fun sortedByNewest(games: List<CatalogGame>): List<CatalogGame> = games.sortedByDescending { it.publishedAt ?: -1L }

/**
 * The whole answer, read exactly once.
 *
 * `Unreadable` is returned for the two failures that must not be flattened into "no games": a body with no
 * `games` array at all, and a body whose every row failed to read.
 */
internal fun parseCatalogEnvelope(payload: JSONObject): CatalogRead {
    val rows = payload.raw("games") as? JSONArray
        ?: return CatalogRead.Unreadable("The games service returned no catalog list")
    val economics = payload.raw("economics") as? JSONObject
    val parsed = ArrayList<CatalogGame>(rows.length())
    for (index in 0 until rows.length()) {
        (rows.opt(index) as? JSONObject)?.let { row -> parseGame(row)?.let(parsed::add) }
    }
    if (parsed.isEmpty() && rows.length() > 0) {
        return CatalogRead.Unreadable("The games service returned a catalog this app cannot read")
    }
    return CatalogRead.Readable(
        CatalogSnapshot(
            games = sortedByNewest(parsed),
            entryPaymentsEnabled = economics?.boolean("entry_payments_enabled") ?: false,
            rewardsEnabled = economics?.boolean("rewards_enabled") ?: false,
        ),
    )
}

/** The closed category set the service accepts, with the same labels the website uses. */
private val CATEGORY_LABELS = mapOf(
    "action" to "Action",
    "puzzle" to "Puzzle",
    "board" to "Board",
    "strategy" to "Strategy",
    "sports" to "Sports",
    "racing" to "Racing",
    "card" to "Card",
    "casual" to "Casual",
    "other" to "Other",
)

internal fun categoryLabel(category: String): String = CATEGORY_LABELS[category] ?: "Other"

internal fun hostingLabel(hosting: CatalogHosting): String = when (hosting) {
    CatalogHosting.ULTRANET_HOSTED -> "UltraNet-hosted"
    CatalogHosting.OWNER_HOSTED -> "Owner-hosted"
    CatalogHosting.UNKNOWN -> "Hosting unavailable"
}

/** What a player is told about the owner's server, in the service's own vocabulary. */
internal fun endpointStatusLabel(status: CatalogEndpointStatus): String = when (status) {
    CatalogEndpointStatus.HEALTHY -> "Answering"
    CatalogEndpointStatus.UNAVAILABLE -> "Not answering"
    CatalogEndpointStatus.TIMEOUT -> "No answer in time"
    CatalogEndpointStatus.INVALID_RESPONSE -> "Answered, but not to this protocol"
    CatalogEndpointStatus.UNKNOWN -> "Not checked yet"
}

/**
 * Whether a player may be sent to the owner's server, and to what.
 *
 * Only a server the platform has **confirmed answering** is opened. An unchecked or unrecognised status is
 * not permission: it is the absence of an observation, and handing a player's browser to an address nobody
 * has reached yet is how a catalog row becomes a dead end. The website can afford to be looser because it
 * opens its own game page, which carries the same status and a way back; this app opens somebody else's
 * server directly, so it asks for a confirmed answer first.
 *
 * [InApp] and [External] are the only two things a tap can do. Everything else returns the reason, so the
 * row explains itself instead of carrying a button that cannot work.
 */
internal fun CatalogGame.launchVerdict(nativeScreens: Map<String, String>): LaunchVerdict {
    nativeScreens[gameId]?.let { return LaunchVerdict.InApp(it) }
    if (hosting != CatalogHosting.OWNER_HOSTED) {
        // UltraNet-hosted, or a hosting model this app does not recognise: nothing on this device runs it,
        // and there is no owner's address to hand off to.
        return LaunchVerdict.NotOffered("Not available on Android yet")
    }
    val address = endpoint ?: return LaunchVerdict.NotOffered("The owner registered no usable address")
    return when (endpointStatus) {
        CatalogEndpointStatus.HEALTHY -> LaunchVerdict.External(address)
        CatalogEndpointStatus.UNKNOWN ->
            LaunchVerdict.NotOffered("Not checked yet: this app opens a server the platform has confirmed answering")
        else -> LaunchVerdict.NotOffered(endpointStatusLabel(endpointStatus))
    }
}

/**
 * What the player is told about ULTRA, in the website's own words.
 *
 * A declared model is not an enabled one, and the combined model is the case where a single "off" would
 * lie: `entry_and_reward` with payments enabled and rewards disabled is neither "on" nor "off", so each
 * half is stated. The wording is copied from `website/src/lib/games.ts` so the two apps cannot describe
 * the same deployment differently.
 */
internal fun tokenLabel(
    tokenModel: String,
    entryPaymentsEnabled: Boolean,
    rewardsEnabled: Boolean,
): String = when (tokenModel) {
    "none" -> "Free to play"
    "entry" -> if (entryPaymentsEnabled) "ULTRA entry payment" else "ULTRA entry declared — payments not enabled"
    "reward" -> if (rewardsEnabled) "ULTRA rewards for verified wins" else "ULTRA rewards declared — not enabled"
    "entry_and_reward" -> when {
        entryPaymentsEnabled && rewardsEnabled -> "ULTRA entry + rewards"
        entryPaymentsEnabled -> "ULTRA entry enabled — rewards not enabled"
        rewardsEnabled -> "ULTRA entry declared — not enabled, rewards enabled"
        else -> "ULTRA entry + rewards declared — not enabled"
    }
    else -> "ULTRA usage not reported"
}

/**
 * What the runtime's reward state is, in the website's own words.
 *
 * A built-in game's ULTRA state belongs to its runtime, not to the `token_model` its listing declares: the row
 * says what the catalog advertises, the runtime says what is switched on. Reading only the row is how a funded,
 * paying game came to be shown as "not enabled".
 */
internal fun runtimeTokenLabel(runtime: CatalogRuntime): String {
    val rewards = runtime.rewards
    return when {
        rewards.enabled && rewards.source == "policy" ->
            "Free to enter · ${rewards.units} base units per eligible result"
        rewards.source == "policy" -> "Free to enter · ULTRA rewards declared, disabled on this deployment"
        else -> "Free to enter · ULTRA rewards not enabled on this deployment"
    }
}

/** The whole ULTRA line for a row: the runtime's state when there is one, the declared model otherwise. */
internal fun tokenLabelFor(game: CatalogGame, snapshot: CatalogSnapshot): String {
    val runtime = game.runtime
        ?: return tokenLabel(game.tokenModel, snapshot.entryPaymentsEnabled, snapshot.rewardsEnabled)
    return runtimeTokenLabel(runtime)
}

/**
 * Who judges this game, in the same words the website uses.
 *
 * A native game is verified by this build's engine and never by a verifier row, so a missing registry entry is
 * not an unverified game. The declared scheme is only the fallback for a game this deployment does not run.
 */
internal fun verificationLabel(game: CatalogGame): String {
    val runtime = game.runtime
    if (runtime == null) return if (game.resultsVerified) "results verified" else "not independently verified"
    return when {
        runtime.verified && runtime.verification == "native" -> "verified natively"
        runtime.verified -> "results verified"
        runtime.verification == "native" -> "engine identity differs"
        else -> "verifier not approved"
    }
}

/** `available` against `funded`, grouped the way the website groups it, so the two read the same. */
internal fun poolLabel(pool: CatalogRuntimePool): String =
    "${groupedUnits(pool.available)} of ${groupedUnits(pool.funded)} available"

/** The service's own terms sentence, or `null` when nothing is being paid. */
internal fun rewardTerms(runtime: CatalogRuntime): String? = runtime.terms

private fun groupedUnits(value: Long): String = String.format(Locale.US, "%,d", value)
