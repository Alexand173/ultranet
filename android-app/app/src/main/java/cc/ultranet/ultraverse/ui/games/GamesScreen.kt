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
import androidx.compose.material.icons.outlined.GridView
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.data.CatalogGame
import cc.ultranet.ultraverse.data.CatalogHosting
import cc.ultranet.ultraverse.data.CatalogSnapshot
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.data.categoryLabel
import cc.ultranet.ultraverse.data.endpointStatusLabel
import cc.ultranet.ultraverse.data.hostingLabel
import cc.ultranet.ultraverse.data.isLaunchable
import cc.ultranet.ultraverse.data.tokenLabel
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.tool.ToolActionRow
import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
import cc.ultranet.ultraverse.ui.tool.ToolTopBar

/** One game in the directory. The id is the routing key the app shell switches on. */
internal data class GameEntry(
    val id: String,
    val title: String,
    val description: String,
    val icon: ImageVector,
)

internal object GameCatalog {
    const val CHESS_ID = "ultra-chess"
    const val GRID_ID = "ultragrid"

    /** In the order they are listed. Each is a native screen inside this app; none opens a browser. */
    val entries = listOf(
        GameEntry(
            id = CHESS_ID,
            title = "Ultra Chess",
            description = "Classic, Random and Anti-Chess against the computer",
            icon = Icons.Outlined.SportsEsports,
        ),
        GameEntry(
            id = GRID_ID,
            title = "UltraGrid",
            description = "A daily route-the-signal puzzle, tied to AppChain #1",
            icon = Icons.Outlined.GridView,
        ),
    )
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
 * The Games directory: the games this app carries, and the published catalog the service returns.
 *
 * The two are different things and are shown as different things. Ultra Chess and UltraGrid are screens in
 * this app. A catalog game is somebody's published game: an owner-hosted one opens on the server its owner
 * runs, and is offered only when that server is healthy or has not been checked yet — a server known to be
 * down gets its reason in place of a button.
 */
@Composable
internal fun GamesScreen(
    onBack: () -> Unit,
    onOpen: (gameId: String) -> Unit,
    modifier: Modifier = Modifier,
    /** The address rewards are credited to; null when the phone has no wallet. */
    walletAddress: String? = null,
    gamesApi: UltraNetGamesApi = remember { UltraNetGamesApi() },
) {
    val context = LocalContext.current
    var reload by remember { mutableIntStateOf(0) }
    var catalog by remember { mutableStateOf<CatalogState>(CatalogState.Loading) }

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
                "${GameCatalog.entries.size} GAMES IN THIS APP",
                modifier = Modifier.padding(horizontal = 16.dp),
            )
            Spacer(Modifier.height(4.dp))
            GameCatalog.entries.forEachIndexed { position, game ->
                if (position > 0) {
                    HorizontalDivider(
                        color = UltraVerseColors.outline.copy(alpha = 0.4f),
                        modifier = Modifier.padding(start = 52.dp),
                    )
                }
                ToolActionRow(
                    title = game.title,
                    description = game.description,
                    icon = game.icon,
                    onClick = { onOpen(game.id) },
                    modifier = Modifier.testTag("games-entry-${game.id}"),
                )
            }
            Spacer(Modifier.height(20.dp))
            ToolSectionLabel(
                when (val state = catalog) {
                    is CatalogState.Live -> "${state.snapshot.games.size} PUBLISHED"
                    else -> "PUBLISHED BY DEVELOPERS"
                },
                modifier = Modifier.padding(horizontal = 16.dp),
            )
            Spacer(Modifier.height(4.dp))
            when (val state = catalog) {
                CatalogState.Loading -> CatalogLoading()
                is CatalogState.Unavailable -> CatalogUnavailable(message = state.message, onRetry = { reload++ })
                is CatalogState.Live -> CatalogList(
                    snapshot = state.snapshot,
                    onOpenEndpoint = { url -> openEndpoint(context, url) },
                )
            }
            Spacer(Modifier.height(16.dp))
            Text(
                text = "Ultra Chess and UltraGrid run inside this app. A published game opens on the server " +
                    "its owner runs, at the address that owner registered.",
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
            text = "Catalog unavailable",
            color = UltraVerseColors.ink,
            fontSize = 13.sp,
            modifier = Modifier.testTag("games-catalog-unavailable"),
        )
        Spacer(Modifier.height(4.dp))
        Text(text = message, color = UltraVerseColors.dim, fontSize = 11.sp, lineHeight = 16.sp)
        TextButton(onClick = onRetry, modifier = Modifier.testTag("games-catalog-retry")) {
            Text("Read it again", fontSize = 12.sp)
        }
    }
}

@Composable
private fun CatalogList(snapshot: CatalogSnapshot, onOpenEndpoint: (String) -> Unit) {
    if (snapshot.games.isEmpty()) {
        Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
            Text(
                text = "No games are published yet.",
                color = UltraVerseColors.ink,
                fontSize = 13.sp,
                modifier = Modifier.testTag("games-catalog-empty"),
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = "The catalog answered and it is empty. A game appears here after its owner registers " +
                    "it against their AppChain and publishes it.",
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
        ToolActionRow(
            title = game.name,
            description = gameRowDescription(game, snapshot),
            icon = if (game.hosting == CatalogHosting.OWNER_HOSTED) Icons.Outlined.Public else Icons.Outlined.SportsEsports,
            onClick = { game.endpoint?.let(onOpenEndpoint) },
            enabled = game.isLaunchable(),
            modifier = Modifier.testTag("games-catalog-row-${game.gameId}"),
        )
    }
}

/**
 * One line, in the order a player decides by: what it is, where it runs, and what ULTRA does with it — then
 * the one caveat that would stop them tapping. Nothing here is a metric the service does not return.
 */
private fun gameRowDescription(game: CatalogGame, snapshot: CatalogSnapshot): String {
    val parts = mutableListOf(categoryLabel(game.category), hostingLabel(game.hosting))
    game.chainId?.let { parts.add("AppChain #$it") }
    parts.add(tokenLabel(game.tokenModel, snapshot.rewardsEnabled, snapshot.entryPaymentsEnabled))
    if (game.resultsVerified) parts.add("results verified")
    if (game.hosting == CatalogHosting.OWNER_HOSTED && !game.isLaunchable()) {
        parts.add(endpointStatusLabel(game.endpointStatus))
    }
    return parts.joinToString(" · ")
}

private fun openEndpoint(context: Context, url: String) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { context.startActivity(intent) }
}
