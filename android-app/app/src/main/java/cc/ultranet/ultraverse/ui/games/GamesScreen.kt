package cc.ultranet.ultraverse.ui.games

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.SportsEsports
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.data.CatalogGame
import cc.ultranet.ultraverse.data.CatalogHosting
import cc.ultranet.ultraverse.data.CatalogSnapshot
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.LaunchVerdict
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.data.categoryLabel
import cc.ultranet.ultraverse.data.hostingLabel
import cc.ultranet.ultraverse.data.launchVerdict
import cc.ultranet.ultraverse.data.tokenLabel
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.tool.ToolActionRow
import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
import cc.ultranet.ultraverse.ui.tool.ToolTopBar

/**
 * The screens this build carries, keyed by the local id the app shell switches on.
 *
 * [published] is the map from a catalog game id to the screen that runs it, and it is the only thing that
 * makes the app claim it can run a published game. It is empty on purpose: no game is published today, and
 * filling it from a *name* would be the hardcoded game list this directory no longer has — a name is a
 * label, never an identity. When the owner publishes one of these games, its catalog id is recorded here
 * and the row becomes playable without touching anything else.
 */
internal object NativeGameScreens {
    const val CHESS = "ultra-chess"
    const val GRID = "ultragrid"

    val published: Map<String, String> = emptyMap()
}

/**
 * What the catalog read came to. The same three states the website shows, kept apart for the same reason: a
 * failed read rendered as "no games" would be a statement about the marketplace made out of an outage.
 */
private sealed interface CatalogState {
    data object Loading : CatalogState
    data class Live(val snapshot: CatalogSnapshot) : CatalogState
    data class Unavailable(val message: String) : CatalogState
}

/**
 * The Games directory: the published catalog, and nothing else.
 *
 * The catalog is the web platform's, read from the service the website reads, so this list cannot contain a
 * game the platform has not published and cannot omit one it has. What a row can do is decided by
 * [LaunchVerdict]: a game this build carries a screen for opens inside the app, an owner-hosted game whose
 * server the platform has *confirmed answering* opens on that server, and everything else says why it
 * cannot be opened instead of pretending to be tappable.
 */
@Composable
internal fun GamesScreen(
    onBack: () -> Unit,
    onOpen: (gameId: String) -> Unit,
    modifier: Modifier = Modifier,
    /** The address rewards are credited to; null when the phone has no wallet. */
    walletAddress: String? = null,
    gamesApi: UltraNetGamesApi = remember { UltraNetGamesApi() },
    /** Catalog game id to the local screen that runs it. Empty until a published id is known. */
    nativeScreens: Map<String, String> = NativeGameScreens.published,
) {
    val context = LocalContext.current
    var reload by remember { mutableIntStateOf(0) }
    var catalog by remember { mutableStateOf<CatalogState>(CatalogState.Loading) }

    // Re-read on every entry and on every retry, so a game published since the last visit appears and a
    // withdrawn one disappears. Nothing is cached across visits: a stale row would present an unlisted game
    // as still on offer.
    LaunchedEffect(gamesApi, reload) {
        catalog = CatalogState.Loading
        catalog = when (val answer = gamesApi.explore()) {
            is GamesResult.Ok -> CatalogState.Live(answer.value)
            is GamesResult.Refused -> CatalogState.Unavailable(answer.message)
            is GamesResult.Unavailable -> CatalogState.Unavailable(answer.message)
        }
    }

    Column(modifier = modifier.fillMaxSize().background(UltraVerseColors.background)) {
        ToolTopBar(title = "Games", subtitle = "Applications", onBack = onBack)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(top = 12.dp),
        ) {
            RewardsCard(
                address = walletAddress,
                api = gamesApi,
                modifier = Modifier.padding(horizontal = 16.dp),
            )
            Spacer(Modifier.height(16.dp))
            ToolSectionLabel(
                when (val state = catalog) {
                    is CatalogState.Live -> "${state.snapshot.games.size} PUBLISHED"
                    else -> "PUBLISHED GAMES"
                },
                modifier = Modifier.padding(horizontal = 16.dp),
            )
            Spacer(Modifier.height(4.dp))
            when (val state = catalog) {
                CatalogState.Loading -> CatalogLoading()
                is CatalogState.Unavailable -> CatalogUnavailable(message = state.message, onRetry = { reload++ })
                is CatalogState.Live -> CatalogList(
                    snapshot = state.snapshot,
                    nativeScreens = nativeScreens,
                    onOpenNative = onOpen,
                    onOpenEndpoint = { url -> openEndpoint(context, url) },
                )
            }
            Spacer(Modifier.height(16.dp))
            Text(
                text = "This is the same public catalog the website shows. A game appears here once its " +
                    "owner has registered it against their AppChain and published it.",
                modifier = Modifier.padding(horizontal = 16.dp),
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
                lineHeight = 16.sp,
            )
        }
    }
}

@Composable
private fun CatalogLoading() {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
        LinearProgressIndicator(modifier = Modifier.fillMaxWidth().testTag("games-catalog-loading"))
        Spacer(Modifier.height(8.dp))
        Text(
            text = "Reading the catalog from the games service…",
            color = UltraVerseColors.dim,
            fontSize = 11.sp,
        )
    }
}

@Composable
private fun CatalogUnavailable(message: String, onRetry: () -> Unit) {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
        Text(
            text = "Games catalog unavailable",
            color = UltraVerseColors.ink,
            fontSize = 13.sp,
            modifier = Modifier.testTag("games-catalog-unavailable"),
        )
        Spacer(Modifier.height(4.dp))
        Text(
            text = "$message Nothing is listed while the service cannot be read, because a game withdrawn a " +
                "minute ago would still look playable.",
            color = UltraVerseColors.dim,
            fontSize = 11.sp,
            lineHeight = 16.sp,
        )
        // Deliberately not "Try again": the rewards card above carries that label for its own retry, and two
        // identical buttons on one screen make the reader guess which one they pressed.
        TextButton(onClick = onRetry, modifier = Modifier.testTag("games-catalog-retry")) {
            Text("Read it again", fontSize = 12.sp)
        }
    }
}

@Composable
private fun CatalogList(
    snapshot: CatalogSnapshot,
    nativeScreens: Map<String, String>,
    onOpenNative: (String) -> Unit,
    onOpenEndpoint: (String) -> Unit,
) {
    if (snapshot.games.isEmpty()) {
        Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
            Text(
                text = "No published games available",
                color = UltraVerseColors.ink,
                fontSize = 13.sp,
                modifier = Modifier.testTag("games-catalog-empty"),
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = "The catalog is connected and answering — it is simply empty. A game appears here " +
                    "after its owner registers it against their AppChain and publishes it.",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
                lineHeight = 16.sp,
            )
        }
        return
    }
    snapshot.games.forEachIndexed { position, game ->
        if (position > 0) {
            HorizontalDivider(
                color = UltraVerseColors.outline.copy(alpha = 0.4f),
                modifier = Modifier.padding(start = 52.dp),
            )
        }
        val verdict = game.launchVerdict(nativeScreens)
        ToolActionRow(
            title = game.name,
            description = gameRowDescription(game, snapshot, verdict),
            icon = if (game.hosting == CatalogHosting.OWNER_HOSTED) Icons.Outlined.Public else Icons.Outlined.SportsEsports,
            onClick = {
                when (verdict) {
                    is LaunchVerdict.InApp -> onOpenNative(verdict.screen)
                    is LaunchVerdict.External -> onOpenEndpoint(verdict.url)
                    is LaunchVerdict.NotOffered -> Unit
                }
            },
            enabled = verdict !is LaunchVerdict.NotOffered,
            modifier = Modifier.testTag("games-catalog-row-${game.gameId}"),
        )
    }
}

/**
 * One line, in the order a player decides by: what it is, where it runs, and what ULTRA does with it — then
 * the one caveat that would stop them tapping. Nothing here is a metric the service does not return.
 */
private fun gameRowDescription(
    game: CatalogGame,
    snapshot: CatalogSnapshot,
    verdict: LaunchVerdict,
): String {
    val parts = mutableListOf(categoryLabel(game.category), hostingLabel(game.hosting))
    game.chainId?.let { parts.add("AppChain #$it") }
    parts.add(
        tokenLabel(
            tokenModel = game.tokenModel,
            entryPaymentsEnabled = snapshot.entryPaymentsEnabled,
            rewardsEnabled = snapshot.rewardsEnabled,
        ),
    )
    if (game.resultsVerified) parts.add("results verified")
    if (verdict is LaunchVerdict.NotOffered) parts.add(verdict.reason)
    return parts.joinToString(" · ")
}

private fun openEndpoint(context: Context, url: String) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { context.startActivity(intent) }
}
