package cc.ultranet.ultraverse.ui.grid

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.TextButton
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.data.AnswerTurn
import cc.ultranet.ultraverse.data.RecordedLevel
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.games.GamesSigner
import cc.ultranet.ultraverse.ui.games.PlayGates
import cc.ultranet.ultraverse.ui.games.RewardNote
import cc.ultranet.ultraverse.ui.games.fetchRecordedLevels
import cc.ultranet.ultraverse.ui.games.submitGridReward
import cc.ultranet.ultraverse.ui.grid.GridEngine.Puzzle
import cc.ultranet.ultraverse.ui.grid.GridEngine.Tile
import cc.ultranet.ultraverse.ui.grid.GridEngine.TileKind
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.tool.ToolInlineMessage
import cc.ultranet.ultraverse.ui.tool.ToolPrimaryAction
import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
import cc.ultranet.ultraverse.ui.tool.ToolTopBar
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * UltraGrid: ten puzzles a day, derived for this wallet. Tap a tile to turn it a quarter turn clockwise
 * and light a path from S to T in as few turns as you can.
 *
 * Every claim the screen makes about a position ("solved", "over the limit") comes from
 * [GridEngine.verify], the judge the server uses too. A win on the official day is sent to the games
 * service, which replays it and decides the reward; this screen only shows what the server said, in the
 * server's terms, and never decides or promises a reward itself.
 */
@Composable
internal fun GridScreen(
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    /** Where the day comes from. Tests pass a fixed day; the app reads the chain for this wallet. */
    dayLoader: (suspend () -> GridDay)? = null,
    progress: GridProgressStore = GridProgressStore(LocalContext.current),
    /**
     * The wallet address that owns today's board and that wins are credited to; null when the wallet is
     * locked, in which case there is no official board to play and the screen falls back to practice.
     */
    walletAddress: String? = null,
    gamesApi: UltraNetGamesApi = remember { UltraNetGamesApi() },
    /**
     * Signs the games session this screen needs to read what the service already recorded for the day. A
     * null signer is a locked wallet: the board is practice and nothing is read or sent.
     */
    signer: GamesSigner? = null,
    /**
     * Where the day's recorded wins come from. Tests pass a fixed answer; the app reads the service, which
     * needs a session only a real wallet can mint. Null means read the service.
     */
    recordedLoader: (suspend () -> List<RecordedLevel>?)? = null,
) {
    val context = LocalContext.current
    val practiceSalts = remember(context) { GridPracticeSaltStore(context) }
    // Built here rather than as a default argument, because it needs this wallet and this phone's salt.
    val loader: suspend () -> GridDay =
        dayLoader ?: { loadGridDay(address = walletAddress, salt = practiceSalts.salt()) }
    var day by remember { mutableStateOf<GridDay?>(null) }
    // Keyed on the wallet, not on `Unit`: an address that arrives after this screen opened is a different set of
    // boards, and a practice set must not be left standing in for the player's day once one exists.
    LaunchedEffect(PlayGates.gridReloadKey(walletAddress)) { day = loader() }

    // Generating ten puzzles is a few dozen hashes: cheap, but not something to do on the UI thread.
    val puzzles by produceState<List<Puzzle>?>(initialValue = null, day) {
        value = day?.let { current -> withContext(Dispatchers.Default) { GridEngine.dailySet(current.seed()) } }
    }

    Column(modifier = modifier.fillMaxSize().background(UltraVerseColors.background)) {
        ToolTopBar(
            title = "UltraGrid",
            subtitle = day?.let { "Day ${it.date} · AppChain #${it.chainId}" } ?: "Loading today's set…",
            onBack = onBack,
        )

        val current = day
        val set = puzzles
        if (current == null || set == null) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(24.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp, color = UltraVerseColors.cyan)
                Text(
                    text = "Reading the chain's last anchor…",
                    modifier = Modifier.padding(start = 12.dp),
                    color = UltraVerseColors.muted,
                    fontSize = 13.sp,
                )
            }
        } else {
            PlayArea(
                day = current,
                puzzles = set,
                progress = progress,
                walletAddress = walletAddress,
                api = gamesApi,
                signer = signer,
                recordedLoader = recordedLoader,
            )
        }
    }
}

private sealed interface RewardState {
    data object Sending : RewardState
    data class Done(val note: RewardNote) : RewardState
}

@Composable
private fun PlayArea(
    day: GridDay,
    puzzles: List<Puzzle>,
    progress: GridProgressStore,
    walletAddress: String?,
    api: UltraNetGamesApi,
    signer: GamesSigner?,
    recordedLoader: (suspend () -> List<RecordedLevel>?)?,
) {
    val games = remember(puzzles) { puzzles.map { GridGame(it) } }
    var solved by remember(day) { mutableStateOf(progress.solved(day.progressKey)) }
    var level by rememberSaveable(day.progressKey) { mutableIntStateOf(-1) }
    // Whether the player has chosen a level in this visit. Until they have, the screen may move to the first
    // level still open — including after the service's answer below adds levels this phone had not seen.
    var picked by rememberSaveable(day.progressKey) { mutableStateOf(false) }
    if (level < 0) {
        // First time here today: land on the first level not yet solved.
        level = (0 until GridEngine.LEVELS_PER_DAY).firstOrNull { it !in solved } ?: 0
    }

    // What the service already holds for this day, read once per day and merged into the phone's progress: a
    // reinstall or a second phone must not restart a day the wallet has finished. Every failure leaves local
    // progress alone, so play never depends on this read.
    var recordedByService by remember(day) { mutableStateOf(emptySet<Int>()) }
    LaunchedEffect(day, puzzles) {
        val held = if (recordedLoader != null) {
            recordedLoader()
        } else {
            fetchRecordedLevels(api, walletAddress, day, signer)
        } ?: return@LaunchedEffect
        val known = held.mapNotNull { entry ->
            // A level with no recorded cost is still not ticked here: the strip says "solved in N turns", and
            // inventing the N would be the only lie on the screen.
            val turns = entry.moves ?: return@mapNotNull null
            entry.level.takeIf { it in puzzles.indices }?.let { it to turns }
        }.toMap()
        if (known.isEmpty()) return@LaunchedEffect
        solved = progress.merge(day.progressKey, known)
        recordedByService = known.keys
        if (!picked) level = (0 until puzzles.size).firstOrNull { it !in solved } ?: level
    }
    val game = games[level]
    val verdict = game.verdict()

    // Ticking a level off is stored on this phone; the reward is the server's business, below.
    LaunchedEffect(game, verdict.win, verdict.moves) {
        if (verdict.win) solved = progress.record(day.progressKey, level, verdict.moves)
    }

    // The first win on a level is sent to the games service, once. The answer sent is the position at
    // that moment; later taps on a solved board do not send it again. If the service could not be
    // reached the note offers "Send again", which clears it and re-keys this effect.
    val rewards = remember(day) { mutableStateMapOf<Int, RewardState>() }
    var retry by remember { mutableIntStateOf(0) }
    LaunchedEffect(game, verdict.win, retry) {
        if (!verdict.win) return@LaunchedEffect
        val thisLevel = level
        val existing = rewards[thisLevel]
        if (existing is RewardState.Sending) return@LaunchedEffect
        if (existing is RewardState.Done && !existing.note.retryable) return@LaunchedEffect
        rewards[thisLevel] = RewardState.Sending
        try {
            val answer = game.answer().map { AnswerTurn(it.cell, it.turns) }
            // Only an official board of this wallet may be sent. `submitGridReward` is the single place that
            // decides that — it answers "Practice puzzles are not rewarded." and "Create a wallet to be
            // credited for wins." without making a request — and this is the screen's only submission path,
            // so a practice board or a locked wallet can never reach the service by another route.
            rewards[thisLevel] = RewardState.Done(submitGridReward(api, walletAddress, day, thisLevel, answer))
        } finally {
            // A cancelled send must not leave "Sending…" on screen for ever.
            if (rewards[thisLevel] is RewardState.Sending) rewards.remove(thisLevel)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Spacer(Modifier.height(8.dp))
        DayCard(day)
        Spacer(Modifier.height(12.dp))

        LevelStrip(
            solved = solved,
            selected = level,
            sides = puzzles.map { it.width },
            onSelect = {
                level = it
                picked = true
            },
        )
        Spacer(Modifier.height(12.dp))

        if (puzzles.isNotEmpty() && solved.size >= puzzles.size) {
            DayCompleteCard(byService = recordedByService.size >= puzzles.size, date = day.date)
            Spacer(Modifier.height(12.dp))
        }

        ToolSectionLabel("LEVEL ${level + 1} · ${game.puzzle.width}×${game.puzzle.height}")
        Spacer(Modifier.height(6.dp))
        GridBoard(game = game)

        Spacer(Modifier.height(12.dp))
        StatusBlock(game = game, verdict = verdict, best = solved[level])
        val rewardState = rewards[level]
        if (verdict.win && rewardState != null) {
            Spacer(Modifier.height(8.dp))
            RewardLine(
                state = rewardState,
                onRetry = {
                    rewards.remove(level)
                    retry += 1
                },
            )
        }

        Spacer(Modifier.height(10.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(
                onClick = { game.undo() },
                enabled = game.tapCount > 0,
                modifier = Modifier.weight(1f).height(46.dp).testTag("grid-undo"),
            ) { Text("Undo", fontSize = 13.sp) }
            OutlinedButton(
                onClick = { game.reset() },
                enabled = game.tapCount > 0,
                modifier = Modifier.weight(1f).height(46.dp).testTag("grid-reset"),
            ) { Text("Reset", fontSize = 13.sp) }
        }
        if (verdict.win && level < GridEngine.LEVELS_PER_DAY - 1) {
            Spacer(Modifier.height(10.dp))
            ToolPrimaryAction(label = "Next level", onClick = { level += 1 })
        }

        Spacer(Modifier.height(16.dp))
        ToolInlineMessage(
            title = "How to play",
            text = "Tap a tile to turn it a quarter turn clockwise. Light a path from S to T in as few turns as " +
                "you can. Walls, crosses and the S and T tiles do not turn. Par is what the puzzle was built " +
                "around; a shorter route may exist.",
        )
        Spacer(Modifier.height(10.dp))
        Text(
            text = "A test game with small test rewards. Your ten puzzles are derived from your own wallet address " +
                "and rebuilt on your phone from the chain's last anchor, so an answer that wins for one wallet does " +
                "not win for another. Wins on today's official set are checked by the games service, and each day's " +
                "results are anchored to AppChain #1 once the day has ended.",
            color = UltraVerseColors.dim,
            fontSize = 11.sp,
            lineHeight = 16.sp,
        )
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun RewardLine(state: RewardState, onRetry: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(UltraVerseColors.surface)
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .testTag("grid-reward"),
    ) {
        when (state) {
            RewardState.Sending -> Text(
                text = "Sending your win to the games service…",
                color = UltraVerseColors.muted,
                fontSize = 12.sp,
            )
            is RewardState.Done -> {
                Text(
                    text = state.note.text,
                    color = if (state.note.positive) UltraVerseColors.supported else UltraVerseColors.muted,
                    fontSize = 12.sp,
                    lineHeight = 17.sp,
                    fontWeight = if (state.note.positive) FontWeight.SemiBold else FontWeight.Normal,
                )
                if (state.note.retryable) {
                    TextButton(onClick = onRetry, modifier = Modifier.testTag("grid-reward-retry")) {
                        Text("Send again", color = UltraVerseColors.cyan, fontSize = 12.sp)
                    }
                }
            }
        }
    }
}

/**
 * What a phone shows once the wallet's ten boards are done.
 *
 * Two sentences, because the two sources differ: the service recorded them, in which case a reinstall or another
 * phone learns the same, or only this device has them, in which case the service has reported nothing and the
 * count is this phone's. Saying the first when only the second is true would claim a record nobody made.
 */
@Composable
private fun DayCompleteCard(byService: Boolean, date: String) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(UltraVerseColors.cyan.copy(alpha = 0.10f))
            .padding(14.dp)
            .testTag("grid-day-complete"),
    ) {
        Text(
            text = "DAY COMPLETE",
            color = UltraVerseColors.cyan,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
        )
        Spacer(Modifier.height(4.dp))
        Text(
            text = if (byService) {
                "The games service holds all ten wins for $date. New boards for this wallet at 00:00 UTC."
            } else {
                "All ten levels are solved on this phone. The service has not reported today's wins, so this is " +
                    "this device's count."
            },
            color = UltraVerseColors.ink,
            fontSize = 12.sp,
            lineHeight = 17.sp,
        )
    }
}

@Composable
private fun DayCard(day: GridDay) {
    Column(modifier = Modifier.testTag("grid-day")) {
        if (day.official) {
            val seeded = day.anchorSequence?.let {
                "Built from UltraGrid anchor #$it · root ${day.rootHex.take(8)}…${day.rootHex.takeLast(8)}"
            } ?: "No earlier anchor on the chain, so today's set uses the zero root."
            ToolInlineMessage(title = "Today's set, for your wallet", text = seeded)
        } else {
            ToolInlineMessage(
                title = "Practice set",
                text = "${day.note ?: "Today's official set is unavailable."} These are practice puzzles, a " +
                    "different set from any wallet's official one, and nothing played here counts.",
            )
        }
    }
}

@Composable
private fun LevelStrip(
    solved: Map<Int, Int>,
    selected: Int,
    sides: List<Int>,
    onSelect: (Int) -> Unit,
) {
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        sides.forEachIndexed { index, side ->
            val isSelected = index == selected
            val best = solved[index]
            Box(
                modifier = Modifier
                    .size(width = 44.dp, height = 48.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(if (isSelected) UltraVerseColors.cyan else UltraVerseColors.surface)
                    .border(
                        BorderStroke(1.dp, if (isSelected) UltraVerseColors.cyan else UltraVerseColors.outline),
                        RoundedCornerShape(12.dp),
                    )
                    .clickable(role = Role.Button, onClickLabel = "Open level ${index + 1}") { onSelect(index) }
                    .semantics(mergeDescendants = true) {
                        contentDescription = buildString {
                            append("Level ${index + 1}, $side by $side")
                            if (best != null) append(", solved in $best turns")
                            if (isSelected) append(", selected")
                        }
                    }
                    .testTag("grid-level-$index"),
                contentAlignment = Alignment.Center,
            ) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        text = "${index + 1}",
                        color = if (isSelected) UltraVerseColors.backgroundDeep else UltraVerseColors.ink,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        text = if (best != null) "✓" else "${side}×$side",
                        color = if (isSelected) UltraVerseColors.backgroundDeep
                        else if (best != null) UltraVerseColors.supported else UltraVerseColors.dim,
                        fontSize = 10.sp,
                    )
                }
            }
        }
    }
}

@Composable
private fun GridBoard(game: GridGame) {
    val puzzle = game.puzzle
    val cells = game.cells
    val powered = game.powered()
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(UltraVerseColors.backgroundDeep)
            .border(BorderStroke(1.dp, UltraVerseColors.outline), RoundedCornerShape(14.dp))
            .padding(4.dp)
            .testTag("grid-board"),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        for (y in 0 until puzzle.height) {
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for (x in 0 until puzzle.width) {
                    val index = y * puzzle.width + x
                    GridCell(
                        index = index,
                        x = x,
                        y = y,
                        tile = cells[index],
                        powered = powered[index],
                        isSource = index == puzzle.source,
                        isTarget = index == puzzle.target,
                        modifier = Modifier.weight(1f),
                        onTap = { game.tap(index) },
                    )
                }
            }
        }
    }
}

@Composable
private fun GridCell(
    index: Int,
    x: Int,
    y: Int,
    tile: Tile,
    powered: Boolean,
    isSource: Boolean,
    isTarget: Boolean,
    modifier: Modifier,
    onTap: () -> Unit,
) {
    val litColor = UltraVerseColors.cyan
    val idleColor = UltraVerseColors.dim
    val surface = UltraVerseColors.surface
    val wall = UltraVerseColors.outline
    val turnable = tile.kind.rotatable
    Box(
        modifier = modifier
            .aspectRatio(1f)
            .clip(RoundedCornerShape(6.dp))
            .background(if (tile.kind == TileKind.Wall) wall.copy(alpha = 0.55f) else surface)
            .then(
                if (turnable) {
                    Modifier.clickable(role = Role.Button, onClickLabel = "Turn tile", onClick = onTap)
                } else {
                    Modifier
                },
            )
            .semantics(mergeDescendants = true) {
                contentDescription = describeCell(x, y, tile, powered, isSource, isTarget)
            }
            .testTag("grid-cell-$index"),
        contentAlignment = Alignment.Center,
    ) {
        if (tile.kind != TileKind.Wall) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val stroke = size.minDimension * 0.17f
                val center = Offset(size.width / 2f, size.height / 2f)
                val ends = arrayOf(
                    Offset(center.x, 0f),
                    Offset(size.width, center.y),
                    Offset(center.x, size.height),
                    Offset(0f, center.y),
                )
                val color = if (powered) litColor else idleColor
                for (direction in 0 until 4) {
                    if (tile.arms and (1 shl direction) != 0) {
                        drawLine(color, center, ends[direction], strokeWidth = stroke, cap = StrokeCap.Round)
                    }
                }
                if (Integer.bitCount(tile.arms) >= 3) {
                    drawCircle(color, radius = stroke * 0.75f, center = center)
                }
            }
        }
        if (isSource || isTarget) {
            Box(
                modifier = Modifier
                    .fillMaxSize(0.62f)
                    .clip(RoundedCornerShape(50))
                    .background(if (powered || isSource) litColor else idleColor),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = if (isSource) "S" else "T",
                    color = UltraVerseColors.backgroundDeep,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Bold,
                )
            }
        }
    }
}

private fun sideNames(arms: Int): String =
    listOf("north", "east", "south", "west").filterIndexed { direction, _ -> arms and (1 shl direction) != 0 }
        .joinToString(" and ")

private fun describeCell(x: Int, y: Int, tile: Tile, powered: Boolean, isSource: Boolean, isTarget: Boolean): String =
    buildString {
        append("Row ${y + 1}, column ${x + 1}: ")
        append(
            when {
                isSource -> "source"
                isTarget -> "target"
                tile.kind == TileKind.Wall -> "wall"
                tile.kind == TileKind.Cross -> "cross, open on every side"
                else -> "${tile.kind.name.lowercase()}, open ${sideNames(tile.arms)}"
            },
        )
        if (powered && tile.kind != TileKind.Wall) append(", carrying signal")
        if (tile.kind.rotatable) append(". Tap to turn it a quarter turn clockwise.")
    }

@Composable
private fun StatusBlock(game: GridGame, verdict: GridEngine.Outcome, best: Int?) {
    val headline: String
    val detail: String
    when {
        verdict.connected && verdict.moves <= verdict.par -> {
            headline = "Solved in ${verdict.moves} turns"
            detail = "Par or better. Par is ${verdict.par}."
        }
        verdict.win -> {
            headline = "Solved in ${verdict.moves} turns"
            detail = "Par is ${verdict.par}; fewer turns is better."
        }
        verdict.connected -> {
            headline = "Connected, but ${verdict.moves} turns is over the limit"
            detail = "The limit is ${verdict.limit} (par ${verdict.par}). Undo and look for a shorter route."
        }
        else -> {
            headline = "Turns ${verdict.moves}"
            detail = "Par ${verdict.par} · limit ${verdict.limit}"
        }
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(UltraVerseColors.surface)
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .testTag("grid-status"),
    ) {
        Text(
            text = headline,
            color = if (verdict.win) UltraVerseColors.supported else UltraVerseColors.ink,
            fontSize = 16.sp,
            fontWeight = FontWeight.Bold,
        )
        Text(text = detail, color = UltraVerseColors.muted, fontSize = 12.sp, lineHeight = 17.sp)
        if (best != null) {
            Text(
                text = "Your best on this phone: $best turns",
                modifier = Modifier.padding(top = 4.dp),
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
            )
        }
    }
}
