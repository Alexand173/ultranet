package cc.ultranet.ultraverse.data

import org.json.JSONArray
import org.json.JSONObject

/**
 * The public Games catalog, read from the same service the website reads.
 *
 * One endpoint carries it — `GET /api/games/explore`, the published-and-active games — and the payload is
 * the one `website/src/lib/games.ts` reads, so the phone and the site cannot drift into showing different
 * catalogs. The rule is copied on purpose: this layer **refuses to add anything**. A row with no usable id
 * or name is dropped rather than shown with a placeholder, an unrecognised enum is carried as unknown
 * rather than guessed, and an absent deployment flag is read as false. A catalog that invents an entry is
 * worse than one that is short an entry.
 *
 * The distinction the caller must keep: an answer with an empty `games` array is an empty marketplace and
 * is shown as one; an answer whose rows all failed to read is *not* an empty marketplace, and saying so
 * would be a claim about the marketplace made out of bytes this app could not parse.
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

private val GAME_ID_PATTERN = Regex("^[0-9a-f]{32}$")

/** The reads below all answer "no" for a value of the wrong type, which is what the contract says. */
private fun JSONObject.text(name: String): String? = if (has(name) && !isNull(name)) optString(name) else null

private fun JSONObject.number(name: String): Long? =
    if (has(name) && !isNull(name)) optLong(name).takeIf { it >= 0 } else null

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
 * someone's password into an address bar this app opens. Anything else is refused, so the button that
 * would send a player there is never drawn.
 */
internal fun acceptedEndpoint(raw: String?): String? {
    val trimmed = raw?.trim().orEmpty()
    if (trimmed.isEmpty()) return null
    val uri = runCatching { java.net.URI(trimmed) }.getOrNull() ?: return null
    if (!uri.scheme.equals("https", ignoreCase = true)) return null
    if (uri.host.isNullOrBlank()) return null
    if (uri.userInfo != null) return null
    return trimmed
}

internal fun parseGame(row: JSONObject): CatalogGame? {
    val gameId = row.text("game_id")?.trim().orEmpty()
    if (!GAME_ID_PATTERN.matches(gameId)) return null
    val name = row.text("name")?.trim().orEmpty()
    if (name.isEmpty()) return null
    return CatalogGame(
        gameId = gameId,
        chainId = row.number("chain_id"),
        name = name,
        description = row.text("description")?.trim().orEmpty(),
        category = row.text("category")?.trim()?.takeIf { it.isNotEmpty() } ?: "other",
        hosting = hostingOf(row.text("hosting_model")?.trim()),
        tokenModel = tokenModelOf(row.text("token_model")?.trim()),
        endpoint = acceptedEndpoint(row.text("endpoint")),
        resultsVerified = row.optBoolean("results_verified", false),
        publishedAt = row.number("published_at"),
        endpointStatus = endpointStatusOf(row.text("endpoint_status")?.trim()),
        endpointCheckedAt = row.number("endpoint_checked_at"),
        endpointSource = endpointSourceOf(row.text("endpoint_source")?.trim()),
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
    val rows: JSONArray = payload.optJSONArray("games")
        ?: return CatalogRead.Unreadable("The games service returned no catalog list")
    val economics = payload.optJSONObject("economics")
    val parsed = ArrayList<CatalogGame>(rows.length())
    for (index in 0 until rows.length()) {
        rows.optJSONObject(index)?.let { row -> parseGame(row)?.let(parsed::add) }
    }
    if (parsed.isEmpty() && rows.length() > 0) {
        return CatalogRead.Unreadable("The games service returned a catalog this app cannot read")
    }
    return CatalogRead.Readable(
        CatalogSnapshot(
            games = sortedByNewest(parsed),
            entryPaymentsEnabled = economics?.optBoolean("entry_payments_enabled", false) ?: false,
            rewardsEnabled = economics?.optBoolean("rewards_enabled", false) ?: false,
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
    CatalogHosting.UNKNOWN -> "Hosting not stated"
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
 * Whether a player may be sent to the owner's server. Only an owner-hosted game with an accepted `https`
 * endpoint that is healthy or not yet checked is offered; a server known to be down is not.
 */
internal fun CatalogGame.isLaunchable(): Boolean =
    hosting == CatalogHosting.OWNER_HOSTED &&
        endpoint != null &&
        (endpointStatus == CatalogEndpointStatus.HEALTHY || endpointStatus == CatalogEndpointStatus.UNKNOWN)

/** What the player is told about ULTRA, which depends on what the deployment actually enables. */
internal fun tokenLabel(tokenModel: String, rewardsEnabled: Boolean, entryPaymentsEnabled: Boolean): String {
    fun state(enabled: Boolean) = if (enabled) "enabled" else "off"
    return when (tokenModel) {
        "none" -> "No ULTRA"
        "entry" -> "ULTRA entry, ${state(entryPaymentsEnabled)}"
        "reward" -> "ULTRA rewards, ${state(rewardsEnabled)}"
        "entry_and_reward" -> "ULTRA entry and rewards, ${state(entryPaymentsEnabled && rewardsEnabled)}"
        else -> "ULTRA model not stated"
    }
}
