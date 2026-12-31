package cc.ultranet.ultraverse.ui.games

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.SportsEsports
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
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
import cc.ultranet.ultraverse.data.poolLabel
import cc.ultranet.ultraverse.data.tokenLabelFor
import cc.ultranet.ultraverse.data.verificationLabel
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.tool.ToolActionRow
import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
import cc.ultranet.ultraverse.ui.tool.ToolStatusPill
import cc.ultranet.ultraverse.ui.tool.ToolStatusTone
import cc.ultranet.ultraverse.ui.tool.ToolTopBar

/**
 * The screens this build carries, keyed by the local id the app shell switches on.
 *
 * [published] is the map from a catalog game id to the screen that runs it, and it is the only thing that
 * makes the app claim it can run a published game. A catalog id is a listing, never an identity, so a game
 * enters this map only under the listing the platform actually published it as: an id, never a name. A name
 * is a label the owner can change, and building this list from one is the hardcoded game list this
 * directory no longer has.
 *
 * UltraGrid is here because the platform published it on 2026-12-12 under [GRID_CATALOG_GAME_ID], the id
 * `website/src/lib/builtin-games.ts` resolves to the same game — so the phone and the site open one game for
 * one listing. Ultra Chess is here under [CHESS_CATALOG_GAME_ID], the listing that table publishes it as.
 *
 * One known inconsistency, and it is not this app's to fix: the catalog row's own copy still reads "Not
 * available on Android yet", because that sentence lives in the listing the platform serves. This build has
 * carried the screen since H10d, so the sentence is stale; it should be corrected when the listing is next
 * edited, and until then a player is told the game is unavailable by the row that opens it.
 */
internal object NativeGameScreens {
    const val CHESS = "ultra-chess"
    const val GRID = "ultragrid"

    /**
     * This build's PvP lobby. Not a catalog id and never in [published]: no game is published for it, because a PvP
     * match is Ultra Chess played between two wallets, and its entry belongs to the app rather than to a listing.
     */
    const val PVP = "ultra-chess-pvp"

    /**
     * The catalog id UltraGrid is published under, copied from the website's built-in game table.
     *
     * A listing, not an identity: the game's registry identity is derived by the games service and never
     * appears on this side.
     */
    const val GRID_CATALOG_GAME_ID = "b32ac38661adf4ef7ed5c39213a03af1"

    /**
     * The catalog id Ultra Chess is published under, from the same table.
     *
     * Also a listing, and the same listing this site plays on the web at `/games/<id>/play`. It is not
     * `CHESS_REGISTRY_ID`: that is the identity the service files receipts under, and a catalog id is never one.
     */
    const val CHESS_CATALOG_GAME_ID = "3ad5f0381149fa50cf608fa87c4e5b48"

    /** Published catalog id to the local screen that runs it. */
    val published: Map<String, String> = mapOf(
        GRID_CATALOG_GAME_ID to GRID,
        CHESS_CATALOG_GAME_ID to CHESS,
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
 * The Games directory: the published catalog, and nothing else.
 *
 * The catalog is the web platform's, read from the service the website reads, so this list cannot contain a
 * game the platform has not published and cannot omit one it has. What a row can do is decided by
 * [LaunchVerdict]: a game this build carries a screen for opens inside the app, an owner-hosted game whose
 * server the platform has *confirmed answering* opens on that server, and everything else says why it
 * cannot be opened instead of pretending to be tappable.
 *
 * The rewards card stays on top whether or not anything is published: what a player has earned does not
 * depend on what is on sale, and hiding the balance until a game appears would hide money.
 */
@Composable
internal fun GamesScreen(
    onBack: () -> Unit,
    onOpen: (gameId: String) -> Unit,
    /** The PvP lobby, which is this app's own screen rather than a published game. */
    onOpenPvp: () -> Unit = {},
    modifier: Modifier = Modifier,
    /** The address rewards are credited to; null when the phone has no wallet. */
    walletAddress: String? = null,
    gamesApi: UltraNetGamesApi = remember { UltraNetGamesApi() },
    /** Catalog game id to the local screen that runs it. Empty until a published id is known. */
    nativeScreens: Map<String, String> = NativeGameScreens.published,
    /** Opens the owner's actions: the identity link and a pool deposit, for a game this wallet owns. */
    onOpenAdmin: () -> Unit = {},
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
            Spacer(Modifier.height(14.dp))
            PvpEntryCard(onOpenPvp)
            Spacer(Modifier.height(14.dp))
            CatalogCard(
                state = catalog,
                nativeScreens = nativeScreens,
                onOpenNative = onOpen,
                onOpenEndpoint = { url -> openEndpoint(context, url) },
                onRetry = { reload++ },
            )
            // Where a published game will appear is the question an *empty* card leaves open. With rows on
            // screen the answer is already above, and during an outage it would be a note about a catalog the
            // reader cannot reach — so it is shown only when the service answered with nothing.
            val live = catalog as? CatalogState.Live
            if (live != null && live.snapshot.games.isEmpty()) {
                Spacer(Modifier.height(12.dp))
                CatalogPublishingNote()
            }
            // The owner's side is a separate destination rather than a row inside a game's card: it is signed by a
            // key, it acts on a chain, and it must not look like something a player taps.
            Spacer(Modifier.height(12.dp))
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
                    .testTag("games-admin-entry"),
            ) {
                ToolSectionLabel(
                    "FOR GAME OWNERS",
                    color = UltraVerseColors.cyan,
                    modifier = Modifier.padding(start = 16.dp, top = 12.dp),
                )
                ToolActionRow(
                    title = "Administration",
                    description = "Link the chess listing to its runtime, then record pool deposits. Signed by your wallet.",
                    icon = Icons.Outlined.Settings,
                    onClick = onOpenAdmin,
                )
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

/**
 * The way into PvP, shown whether or not anything is published.
 *
 * It is not a catalog row and must not look like one: a match is Ultra Chess between two wallets, so the entry is
 * this app's, and the card says what it is for rather than borrowing a marketplace's authority.
 */
@Composable
private fun PvpEntryCard(onOpen: () -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "Ultra Chess PvP",
                color = UltraVerseColors.ink,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = "Two wallets, one match. Each side stakes 0.000100 ULTRA before the first move.",
                color = UltraVerseColors.muted,
                fontSize = 12.sp,
                lineHeight = 17.sp,
            )
        }
        Spacer(Modifier.height(8.dp))
        TextButton(onClick = onOpen) { Text("Open", color = UltraVerseColors.cyan, fontSize = 13.sp) }
    }
}

/** The badge is a claim about the read, so it only ever says what the read proved. */
private data class ConnectionBadge(val label: String, val tone: ToolStatusTone)

private fun badgeFor(state: CatalogState): ConnectionBadge = when (state) {
    CatalogState.Loading -> ConnectionBadge("Reading…", ToolStatusTone.NEUTRAL)
    is CatalogState.Live -> ConnectionBadge("Connected", ToolStatusTone.POSITIVE)
    is CatalogState.Unavailable -> ConnectionBadge("Offline", ToolStatusTone.NEGATIVE)
}

/**
 * The catalog as its own card: what the platform lists, whether the service answered at all, and — when it
 * did — how many games that is. The count sits above the content because it answers the first question a
 * visitor has, and "0 PUBLISHED" is a complete answer rather than a missing list.
 */
@Composable
private fun CatalogCard(
    state: CatalogState,
    nativeScreens: Map<String, String>,
    onOpenNative: (String) -> Unit,
    onOpenEndpoint: (String) -> Unit,
    onRetry: () -> Unit,
) {
    val badge = badgeFor(state)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .testTag("games-catalog-card"),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 16.dp, end = 14.dp, top = 14.dp, bottom = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = Icons.Outlined.SportsEsports,
                contentDescription = null,
                tint = UltraVerseColors.cyan,
                modifier = Modifier.size(20.dp),
            )
            Spacer(Modifier.width(8.dp))
            ToolSectionLabel(
                text = "GAMES CATALOG",
                color = UltraVerseColors.cyan,
                modifier = Modifier.weight(1f),
            )
            ToolStatusPill(
                text = badge.label,
                tone = badge.tone,
                modifier = Modifier.testTag("games-catalog-status"),
            )
        }
        HorizontalDivider(color = UltraVerseColors.outline.copy(alpha = 0.55f))
        when (state) {
            CatalogState.Loading -> CatalogLoading()
            is CatalogState.Unavailable -> CatalogUnavailable(message = state.message, onRetry = onRetry)
            is CatalogState.Live -> CatalogList(
                snapshot = state.snapshot,
                nativeScreens = nativeScreens,
                onOpenNative = onOpenNative,
                onOpenEndpoint = onOpenEndpoint,
            )
        }
    }
}

@Composable
private fun CatalogLoading() {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp)) {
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
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp)) {
        Text(
            text = "Games catalog unavailable",
            color = UltraVerseColors.ink,
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.testTag("games-catalog-unavailable"),
        )
        Spacer(Modifier.height(4.dp))
        // The service's own words on their own line. Glued to the sentence below they read as one broken
        // sentence — "maintenance Nothing is listed…" — which is exactly how a short refusal code looks.
        Text(text = message, color = UltraVerseColors.muted, fontSize = 12.sp, lineHeight = 17.sp)
        Spacer(Modifier.height(6.dp))
        Text(
            text = "Nothing is listed while the service cannot be read, because a game withdrawn a minute ago " +
                "would still look playable.",
            color = UltraVerseColors.dim,
            fontSize = 12.sp,
            lineHeight = 17.sp,
        )
        // Deliberately not "Try again": the rewards card above carries that label for its own retry, and two
        // identical buttons on one screen make the reader guess which one they pressed. The zero padding puts
        // the label on the same left edge as the text above it instead of a text-button's inset.
        TextButton(
            onClick = onRetry,
            contentPadding = PaddingValues(horizontal = 0.dp, vertical = 8.dp),
            modifier = Modifier.testTag("games-catalog-retry").padding(top = 2.dp),
        ) {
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
    Text(
        text = "${snapshot.games.size} PUBLISHED",
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 16.dp)
            .testTag("games-catalog-count"),
        color = UltraVerseColors.ink,
        fontSize = 22.sp,
        fontWeight = FontWeight.Bold,
        textAlign = TextAlign.Center,
    )
    if (snapshot.games.isEmpty()) {
        CatalogEmpty()
        return
    }
    Spacer(Modifier.height(6.dp))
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
 * What an empty marketplace is, said plainly: the service answered, the answer was zero, and that is not a
 * fault. The illustration carries no information — the words do — so it is decorative and hidden from
 * screen readers.
 */
@Composable
private fun CatalogEmpty() {
    Column(
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            modifier = Modifier
                .size(116.dp)
                .background(UltraVerseColors.cyan.copy(alpha = 0.10f), CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = Icons.Outlined.SportsEsports,
                contentDescription = null,
                tint = UltraVerseColors.cyan,
                modifier = Modifier.size(54.dp),
            )
        }
        Spacer(Modifier.height(16.dp))
        Text(
            text = "No published games available",
            color = UltraVerseColors.ink,
            fontSize = 16.sp,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
            modifier = Modifier.testTag("games-catalog-empty"),
        )
        Spacer(Modifier.height(6.dp))
        Text(
            text = "The Games catalog is connected and responding, but no games have been published yet.",
            color = UltraVerseColors.muted,
            fontSize = 12.sp,
            lineHeight = 18.sp,
            textAlign = TextAlign.Center,
        )
    }
}

/** Where a published game will show up, said below the card so the empty state is not the last word. */
@Composable
private fun CatalogPublishingNote() {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .background(UltraVerseColors.cyan.copy(alpha = 0.09f), RoundedCornerShape(14.dp))
            .padding(horizontal = 14.dp, vertical = 12.dp),
    ) {
        Icon(
            imageVector = Icons.Outlined.Info,
            contentDescription = null,
            tint = UltraVerseColors.cyan,
            modifier = Modifier.size(18.dp),
        )
        Spacer(Modifier.width(10.dp))
        Text(
            text = "This is the same public catalog the website shows. A game published there appears here " +
                "automatically once this build supports it on Android.",
            color = UltraVerseColors.ink,
            fontSize = 12.sp,
            lineHeight = 17.sp,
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
    // The runtime's own chain, when there is one: the listing's chain is where the catalog row was filed, and for a
    // built-in game the pool and the judge live on the runtime's.
    (game.runtime?.chainId ?: game.chainId)?.let { parts.add("AppChain #$it") }
    // The same three facts the website shows on the card: what ULTRA does, who judges it, and what is available.
    parts.add(tokenLabelFor(game, snapshot))
    parts.add(verificationLabel(game))
    game.runtime?.pool?.let { parts.add(poolLabel(it)) }
    if (verdict is LaunchVerdict.NotOffered) parts.add(verdict.reason)
    return parts.joinToString(" · ")
}

private fun openEndpoint(context: Context, url: String) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { context.startActivity(intent) }
}
