package cc.ultranet.ultraverse.ui.chess

import cc.ultranet.ultraverse.ui.games.PlayGates
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.tool.ToolTopBar
import cc.ultranet.ultraverse.wallet.GameEventSigner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.random.Random

/** How long the opponent may think. Short enough that the board never feels stuck. */
private const val AI_BUDGET_MILLIS = 700L

/**
 * What came of asking the service for this wallet's Random start.
 *
 * [Issued] is the only outcome a board may be placed from. The two failures carry the service's own sentence, or a
 * sentence naming the step that failed, and are shown as they are: a player who is told "sign in" can act on it,
 * and a player told "something went wrong" cannot.
 */
internal sealed interface ChessStartOutcome {
    data class Issued(val fen: String, val day: String, val reused: Boolean) : ChessStartOutcome

    data class Refused(val message: String) : ChessStartOutcome

    data class Unavailable(val message: String) : ChessStartOutcome
}

/**
 * Ultra Chess — one board, three rulesets, the computer as the opponent.
 *
 * The whole game lives here: the chain never sees a move (see `docs/CHESS_APPCHAIN_PLAN.md`). The
 * player is always White and always moves first; the opponent replies from a search that can only
 * return moves the rules allow.
 */
@Composable
internal fun ChessScreen(
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    /** Called once when the player wins a game. The screen reports; it never decides a reward. */
    onPlayerWin: (ChessWin) -> Unit = {},
    /** What became of the win, to show under the result. Null shows nothing. */
    rewardNote: String? = null,
    /** Lets a test begin one move from the end of a game. The app always starts from the normal position. */
    startPosition: ChessPosition? = null,
    /**
     * Resign the current game: declare the match, sign the resignation and submit it. Null disables the
     * action — the screen never signs anything itself, and it never decides that a resignation happened.
     */
    onResign: (suspend (ChessGameSnapshot) -> ChessResignOutcome)? = null,
    /**
     * Ask the service for this wallet's Random start, once per day.
     *
     * The screen never shuffles a start of its own: a position the client chose is a position the player chose. Null
     * means this build has no games service to ask, and Random is then not started at all.
     */
    onRequestRandomStart: (suspend () -> ChessStartOutcome)? = null,
) {
    var mode by remember { mutableStateOf(ChessMode.Classic) }
    var position by remember { mutableStateOf(startPosition ?: ChessPosition.standard()) }
    // One id per game, so a win can be rewarded once however many times it is reported.
    var gameId by remember { mutableStateOf(newChessGameId()) }
    var history by remember { mutableStateOf(listOf<ChessPosition>()) }
    // The moves themselves, which the referee needs: the positions above are for Undo and for drawing.
    var moves by remember { mutableStateOf(listOf<Move>()) }
    // The position the game began from, when it was not the standard one. `null` means the standard start.
    var startFen by remember {
        mutableStateOf((startPosition ?: ChessPosition.standard()).toFen().takeIf { it != ChessPosition.STANDARD_FEN })
    }
    var resigning by remember { mutableStateOf(false) }
    var resignConfirmation by remember { mutableStateOf(false) }
    var resignation by remember { mutableStateOf<ChessResignOutcome?>(null) }
    var resigned by remember { mutableStateOf(false) }
    val resignScope = rememberCoroutineScope()
    var lastMove by remember { mutableStateOf<Move?>(null) }
    var lastMoveLabel by remember { mutableStateOf<String?>(null) }
    var selected by remember { mutableStateOf<Int?>(null) }
    var thinking by remember { mutableStateOf(false) }
    var pendingPromotion by remember { mutableStateOf<Move?>(null) }
    var pendingMode by remember { mutableStateOf<ChessMode?>(null) }
    var requestingStart by remember { mutableStateOf(false) }
    // What the last attempt to start Random came to, shown under the mode chips. Null says nothing happened.
    var startNote by remember { mutableStateOf<String?>(null) }
    val startScope = rememberCoroutineScope()

    // Repetition is counted from the positions this game has played through, because it is a fact about the game
    // rather than about the board: the same board in a different game has not repeated anything.
    val repetitions = remember(position, history) {
        1 + history.count { it.repetitionKey() == position.repetitionKey() }
    }
    // A resignation the service has recorded is a finished game, whatever the board says — and the board stays
    // exactly where it was, because that position is what was resigned.
    //
    // Remembered on what it is computed from: reading the position is the expensive part of a frame (it generates
    // the legal moves to decide mate, stalemate and the draws), and a tap that only changes the selection must not
    // pay for it again.
    val outcome = remember(resigned, position, mode, repetitions) {
        if (resigned) {
            ChessOutcome.Win(Side.Black, WinReason.Resignation)
        } else {
            ChessRules.outcome(position, mode, repetitions)
        }
    }
    val legalMoves = remember(position, mode) { ChessRules.legalMoves(position, mode) }
    // Whether the ruleset is forcing a capture right now: the board marks it and the rail says it, because a
    // player whose quiet move does nothing needs to know it was the rules rather than a broken tap. Asked of the
    // move list this frame already has, not of a second generation of it.
    val forcedCapture = remember(position, mode, legalMoves) {
        ChessRules.captureIsCompulsory(position, legalMoves, mode)
    }
    val lastFrom = lastMove?.from
    val lastTo = lastMove?.to

    /** Put a game on the board. The mode names the rules; the position is whatever it is played from. */
    fun resetBoard(next: ChessMode, start: ChessPosition, note: String?) {
        mode = next
        gameId = newChessGameId()
        position = start
        startFen = start.toFen().takeIf { it != ChessPosition.STANDARD_FEN }
        moves = emptyList()
        resignation = null
        resigned = false
        history = emptyList()
        lastMove = null
        lastMoveLabel = null
        selected = null
        pendingPromotion = null
        thinking = false
        startNote = note
    }

    /** A start that did not arrive leaves the board where it is, and says why under the chips. */
    fun failStart(message: String) {
        startNote = message
        // An untouched board has nothing to abandon, so it goes back to the mode that needs no service.
        if (moves.isEmpty()) mode = ChessMode.Classic
    }

    /**
     * Start a game in [next].
     *
     * Classic is immediate. Random is not: the position is the service's, so the board is not touched until one is
     * issued — a Random board showing a position nobody issued is the hole this closes.
     */
    fun startGame(next: ChessMode) {
        if (next != ChessMode.Random) {
            // Classic and Anti-Chess both start from the standard position; only Random is issued.
            resetBoard(next, ChessPosition.standard(), null)
            return
        }
        val ask = onRequestRandomStart
        if (ask == null) {
            failStart("Random needs the games service, which this build is not connected to.")
            return
        }
        requestingStart = true
        startNote = null
        startScope.launch {
            val outcome = runCatching { ask() }.getOrElse {
                ChessStartOutcome.Unavailable(it.message ?: "The Random start could not be requested.")
            }
            requestingStart = false
            when (outcome) {
                is ChessStartOutcome.Issued -> {
                    // The service is the authority on what it issued, but the app still has to read it: a FEN this
                    // build cannot parse is a board it cannot draw, and saying so beats drawing something else.
                    val issued = runCatching { ChessPosition.fromFen(outcome.fen) }.getOrNull()
                    if (issued == null) {
                        failStart("The service issued a position this app cannot read, so Random was not started.")
                    } else {
                        resetBoard(
                            ChessMode.Random,
                            issued,
                            if (outcome.reused) {
                                "Random start for ${outcome.day}: the position already issued to this wallet today."
                            } else {
                                "Random start for ${outcome.day}, issued by the service."
                            },
                        )
                    }
                }
                is ChessStartOutcome.Refused -> failStart(outcome.message)
                is ChessStartOutcome.Unavailable -> failStart(outcome.message)
            }
        }
    }

    fun play(move: Move) {
        // The label must be read against the position the move was played from.
        lastMoveLabel = moveLabel(position, move)
        history = history + position
        moves = moves + move
        lastMove = move
        position = ChessRules.apply(position, move)
        selected = null
    }

    // A win by the player is reported once per game: the effect is keyed on the game and the result.
    val playerWon = (outcome as? ChessOutcome.Win)?.side == Side.White
    LaunchedEffect(gameId, playerWon) {
        if (!playerWon) return@LaunchedEffect
        // The game itself travels with the win, so the service's referee can replay it and decide the
        // result from the position rather than from this screen's word. All three rulesets encode now:
        // Classic as result/v1, Random and Anti-Chess as result/v2 with their variant. A game too long to
        // encode is still reported without a payload rather than not at all — the win is recorded, and its
        // receipt says nothing proved it.
        val payload = runCatching {
            ChessPayload.forWin(
                mode = mode,
                chainId = CHESS_CHAIN_ID,
                day = ChessPayload.dayOf(System.currentTimeMillis()),
                startFen = startFen,
                moves = moves,
            )
        }.getOrNull()?.let(GameEventSigner::toHex)
        onPlayerWin(ChessWin(gameId = gameId, mode = mode, plies = moves.size, payloadHex = payload))
    }

    // The computer replies once per player move, and only while the game is running.
    //
    // `outcome` is a key as well as a condition: a resignation or a draw that arrives mid-search cancels this
    // effect. The `finally` is what keeps `thinking` from staying true — a leaked `thinking` disables the board for
    // the rest of the game, which looks like a frozen app rather than a finished one.
    LaunchedEffect(position, mode, outcome) {
        if (!ChessAi.shouldReply(position.sideToMove, outcome)) return@LaunchedEffect
        thinking = true
        try {
            val move = withContext(Dispatchers.Default) {
                ChessAi.chooseMove(position, mode, budgetMillis = AI_BUDGET_MILLIS, rng = Random.Default)
            }
            // Asked again: the search ran while the game could end, and an answer for a board that is gone is not
            // played. That half is what a gate read once at launch cannot cover.
            if (move != null && ChessAi.shouldReply(position.sideToMove, outcome)) play(move)
        } finally {
            thinking = false
        }
    }

    Column(modifier = modifier.fillMaxSize().background(UltraVerseColors.background)) {
        ToolTopBar(
            title = "Ultra Chess",
            subtitle = subtitle(mode, position, outcome),
            onBack = onBack,
        )

        ModeStrip(
            mode = mode,
            enabled = !requestingStart,
            onSelect = { next ->
                if (next == mode) return@ModeStrip
                // Switching games mid-play throws the position away, so ask first.
                if (history.isEmpty() && lastMove == null) startGame(next) else pendingMode = next
            },
        )
        if (requestingStart || startNote != null) {
            Text(
                text = if (requestingStart) {
                    "Asking the service for this wallet's Random start…"
                } else {
                    startNote.orEmpty()
                },
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
                lineHeight = 15.sp,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .testTag("chess-start-note"),
            )
        }

        // The ruleset says what it changes rather than only its name: a player choosing Anti-Chess is choosing a
        // different game, and the one sentence that decides it is cheaper than a rules page nobody opens.
        Text(
            text = modeNote(mode),
            color = UltraVerseColors.dim,
            fontSize = 11.sp,
            lineHeight = 15.sp,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 2.dp)
                .testTag("chess-mode-note"),
        )

        if (forcedCapture) {
            Text(
                text = "× A capture exists, so it must be taken. Only the captures are offered.",
                color = UltraVerseColors.gold,
                fontSize = 11.sp,
                lineHeight = 15.sp,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 2.dp)
                    .testTag("chess-forced-capture"),
            )
        }

        Column(modifier = Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Spacer(Modifier.height(10.dp))
            ChessBoard(
                position = position,
                legalMoves = legalMoves,
                selected = selected,
                lastFrom = lastFrom,
                lastTo = lastTo,
                mode = mode,
                forcedCapture = forcedCapture,
                enabled = PlayGates.chessBoardEnabled(outcome, thinking, position.sideToMove, resigning),
                onSquare = { square ->
                    val alreadySelected = selected
                    if (alreadySelected == null) {
                        selected = square.takeIf { position.occupantSide(it) == Side.White }
                    } else {
                        val candidates = legalMoves.filter { it.from == alreadySelected && it.to == square }
                        when {
                            candidates.isEmpty() -> {
                                selected = square.takeIf { position.occupantSide(it) == Side.White }
                            }
                            candidates.size > 1 && candidates.all { it.promotion != null } -> {
                                pendingPromotion = candidates.first()
                            }
                            else -> play(candidates.first())
                        }
                    }
                },
            )

            Spacer(Modifier.height(10.dp))
            StatusRail(
                outcome = outcome,
                mode = mode,
                thinking = thinking,
                // There is no check in Anti-Chess, so there is no sentence about one: a royal king is what "in check"
                // describes, and that ruleset does not have one.
                check = mode.kingIsRoyal &&
                    position.sideToMove == Side.White &&
                    ChessRules.isInCheck(position, Side.White),
                position = position,
                lastMoveLabel = lastMoveLabel,
                rewardNote = rewardNote,
                forcedCapture = forcedCapture,
            )

            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = {
                        if (history.isNotEmpty()) {
                            // Take back the move and the computer's answer to it, when there was one.
                            val steps = if (history.size >= 2) 2 else 1
                            position = history[history.size - steps]
                            history = history.dropLast(steps)
                            // The moves go back with the snapshots they produced, so a payload can never describe
                            // a game that was taken back. `minOf` keeps the two lists from drifting apart.
                            moves = moves.dropLast(minOf(steps, moves.size))
                            lastMove = null
                            lastMoveLabel = null
                            selected = null
                        }
                    },
                    enabled = history.isNotEmpty() && !thinking && !resigning,
                    modifier = Modifier.weight(1f).height(46.dp),
                    shape = RoundedCornerShape(12.dp),
                ) { Text("Undo", fontSize = 13.sp, maxLines = 1) }
                OutlinedButton(
                    // A second Random request while the first is in flight would race it: both reset the board, and
                    // the one that answers last wins. Disabled, and guarded again in the handler.
                    onClick = { if (PlayGates.newGameEnabled(requestingStart)) startGame(mode) },
                    enabled = PlayGates.newGameEnabled(requestingStart),
                    modifier = Modifier.weight(1f).height(46.dp),
                    shape = RoundedCornerShape(12.dp),
                ) { Text(if (requestingStart) "Starting…" else "New game", fontSize = 13.sp, maxLines = 1) }
            }
            // Resigning is a signed statement, so it is offered only when there is a game to resign and a
            // host that can sign it. A game that is already over cannot be resigned — the service refuses a
            // decided board anyway, and offering the action would be a lie about what it does.
            if (onResign != null && !resigned && outcome == ChessOutcome.Ongoing && moves.isNotEmpty()) {
                Spacer(Modifier.height(8.dp))
                OutlinedButton(
                    onClick = { resignConfirmation = true },
                    enabled = !resigning && !thinking,
                    modifier = Modifier.fillMaxWidth().height(42.dp).testTag("chess-resign"),
                    shape = RoundedCornerShape(12.dp),
                ) {
                    Text(
                        text = if (resigning) "Resigning…" else "Resign",
                        fontSize = 13.sp,
                        maxLines = 1,
                    )
                }
            }
            resignation?.let { answer ->
                Spacer(Modifier.height(8.dp))
                Text(
                    text = answer.note(),
                    color = if (answer is ChessResignOutcome.Recorded) UltraVerseColors.supported else UltraVerseColors.dim,
                    fontSize = 11.sp,
                    lineHeight = 16.sp,
                    modifier = Modifier.testTag("chess-resign-note"),
                )
            }
            Spacer(Modifier.height(8.dp))
        }
    }

    pendingPromotion?.let { move ->
        AlertDialog(
            onDismissRequest = { pendingPromotion = null },
            title = { Text("Promote the pawn") },
            text = {
                // The fifth choice is explained where it is offered: a king is a surprising promotion, and Anti-Chess
                // is the only ruleset in which it is not a position the rules cannot describe.
                Text(
                    if (mode.allowsKingPromotion) {
                        "The pawn reaches the last rank. Here a king is an ordinary piece, so it may become one."
                    } else {
                        "The pawn reaches the last rank and must become another piece."
                    },
                )
            },
            confirmButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    ChessRules.promotionTypes(mode).forEach { type ->
                        TextButton(
                            onClick = {
                                play(move.copy(promotion = type))
                                pendingPromotion = null
                            },
                        ) { Text(type.name, fontSize = 12.sp) }
                    }
                }
            },
        )
    }

    if (resignConfirmation && onResign != null) {
        AlertDialog(
            onDismissRequest = { resignConfirmation = false },
            title = { Text("Resign this game?") },
            text = {
                Text(
                    "The game ends and Black wins. Your wallet signs the resignation over the position on " +
                        "the board, and the result appears only once the service has verified it.",
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        resignConfirmation = false
                        resigning = true
                        resignation = null
                        val snapshot = ChessGameSnapshot(
                            matchId = gameId,
                            startFen = startFen,
                            moves = moves,
                            side = Side.White,
                            // The resignation's payload has to name the ruleset, or an anti game is written as
                            // result/v1 and replayed by standard rules.
                            mode = mode,
                        )
                        resignScope.launch {
                            val answer = onResign(snapshot)
                            resignation = answer
                            resigning = false
                            // The game is over only when the service says it recorded the event.
                            if (answer is ChessResignOutcome.Recorded) resigned = true
                        }
                    },
                ) { Text("Resign") }
            },
            dismissButton = { TextButton(onClick = { resignConfirmation = false }) { Text("Keep playing") } },
        )
    }

    pendingMode?.let { next ->
        AlertDialog(
            onDismissRequest = { pendingMode = null },
            title = { Text("Start ${next.label}?") },
            text = { Text("The current game is abandoned and the board is reset.") },
            confirmButton = {
                TextButton(onClick = { pendingMode = null; startGame(next) }) { Text("Start") }
            },
            dismissButton = { TextButton(onClick = { pendingMode = null }) { Text("Keep playing") } },
        )
    }
}

// There is deliberately no `newPosition(mode)` here any more: a Random position is the service's, and the screen
// asks for it in `startGame`. `ChessPosition.random` stays in the rules for tests and for anything that needs a
// shuffled board locally, but no production path builds a Random game out of it.

/**
 * A win by the player: what the app reports to the games service.
 *
 * [payloadHex] is the `result/v1` or `result/v2` game the service's referee replays — null when the game could not be
 * encoded at all, which now means a game too long for the payload rather than a ruleset the format cannot name.
 * Nothing about the reward is decided here.
 */
internal data class ChessWin(
    val gameId: String,
    val mode: ChessMode,
    val plies: Int,
    val payloadHex: String? = null,
)

/** The mode as the games service names it. */
internal fun ChessMode.serverCode(): String = when (this) {
    ChessMode.Classic -> "classic"
    ChessMode.Random -> "random"
    ChessMode.AntiChess -> "anti"
}

/** 36 characters of hex and hyphens: inside the server's 16 to 64 letters, digits, `-` and `_`. */
internal fun newChessGameId(): String = java.util.UUID.randomUUID().toString()

/**
 * The one sentence that decides each ruleset, shown under the chips.
 *
 * Only the part a player would otherwise get wrong: Classic does not need to be told it is chess, and Anti-Chess
 * cannot be played at all without knowing that the capture is not optional.
 */
internal fun modeNote(mode: ChessMode): String = when (mode) {
    ChessMode.Classic -> "Checkmate wins. Repetition, the fifty-move rule or an agreed draw ends it level."
    ChessMode.Random -> "Classic rules, from the start the service issued to this wallet today."
    ChessMode.AntiChess ->
        "Capture is compulsory, the king is not royal, and you win by losing every piece or by being stalemated."
}

private fun subtitle(mode: ChessMode, position: ChessPosition, outcome: ChessOutcome): String = when (outcome) {
    is ChessOutcome.Win -> if (outcome.side == Side.White) "You won" else "The computer won"
    ChessOutcome.Draw -> "Draw"
    ChessOutcome.Ongoing -> "${mode.label} · you are White"
}

/**
 * The three rulesets as one segmented row. The selected plate takes the cyan keyline; the others
 * stay flat, so the control reads as a choice rather than three buttons.
 */
@Composable
private fun ModeStrip(mode: ChessMode, enabled: Boolean, onSelect: (ChessMode) -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        ChessMode.entries.forEach { entry ->
            val selectedMode = entry == mode
            val shape = RoundedCornerShape(10.dp)
            Box(
                modifier = Modifier
                    .weight(1f)
                    .height(38.dp)
                    .clip(shape)
                    .background(if (selectedMode) UltraVerseColors.cyan.copy(alpha = 0.12f) else UltraVerseColors.surface, shape)
                    .border(
                        width = 1.dp,
                        color = if (selectedMode) UltraVerseColors.cyan else UltraVerseColors.outline.copy(alpha = 0.6f),
                        shape = shape,
                    )
                    .clickable(enabled = enabled, role = Role.Tab, onClick = { onSelect(entry) })
                    .testTag("chess-mode-${entry.name}"),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = entry.label,
                    color = if (selectedMode) UltraVerseColors.cyan else UltraVerseColors.muted,
                    fontSize = 12.sp,
                    fontWeight = if (selectedMode) FontWeight.SemiBold else FontWeight.Normal,
                    maxLines = 1,
                )
            }
        }
    }
}

/**
 * The plate itself, drawn with the same mark language as the website board: a frame for the square that is
 * picked, a dot for a quiet destination, a ring for a capture, a wash on the two squares of the last move, a
 * red frame under a king in check, and the hatch for a capture the ruleset forces. Colours belong to sides,
 * never to squares, so a white piece is bone and a black piece is ink wherever it stands. Files and ranks are
 * printed on a thin rail outside the plate, which is what makes a square nameable in both clients.
 */
@Composable
internal fun ChessBoard(
    position: ChessPosition,
    legalMoves: List<Move>,
    selected: Int?,
    lastFrom: Int?,
    lastTo: Int?,
    mode: ChessMode,
    forcedCapture: Boolean,
    enabled: Boolean,
    onSquare: (Int) -> Unit,
) {
    val destinations = remember(legalMoves, selected) {
        if (selected == null) emptySet() else legalMoves.filter { it.from == selected }.map { it.to }.toSet()
    }
    // A destination the ruleset forces is drawn in the warning colour, not in the ordinary cyan: "you may take" and
    // "you must take" are the same move in two different games, and a mark that cannot tell them apart cannot be
    // played by.
    val checkedKing = remember(position, mode) {
        if (!mode.kingIsRoyal) return@remember null
        val side = position.sideToMove
        if (!ChessRules.isInCheck(position, side)) return@remember null
        position.squares.indexOfFirst { it == if (side == Side.White) 'K' else 'k' }.takeIf { it >= 0 }
    }

    val rail = 14.dp
    Column(modifier = Modifier.fillMaxWidth()) {
        BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
            val squareSize = (maxWidth - rail) / 8
            val density = LocalDensity.current
            val glyphSize = with(density) { (squareSize.toPx() * 0.66f).toSp() }
            val glyphLineHeight = with(density) { (squareSize.toPx() * 0.8f).toSp() }
            Row {
                Column(modifier = Modifier.width(rail).height(squareSize * 8)) {
                    for (rank in 0 until 8) {
                        Box(
                            modifier = Modifier.height(squareSize).fillMaxWidth(),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                text = "${8 - rank}",
                                color = UltraVerseColors.muted,
                                fontSize = 9.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                        }
                    }
                }
                Column(
                    modifier = Modifier
                        .width(squareSize * 8)
                        .clip(RoundedCornerShape(12.dp))
                        .border(
                            1.dp,
                            UltraVerseColors.outline.copy(alpha = 0.7f),
                            RoundedCornerShape(12.dp),
                        )
                        .testTag("chess-board"),
                ) {
                    for (rank in 0 until 8) {
                        Row(modifier = Modifier.fillMaxWidth()) {
                            for (file in 0 until 8) {
                                val square = ChessPosition.square(file, rank)
                                val dark = (file + rank) % 2 == 1
                                Box(
                                    modifier = Modifier
                                        .size(squareSize)
                                        .background(
                                            if (dark) UltraVerseColors.boardDark
                                            else UltraVerseColors.boardLight,
                                        )
                                        .clickable(enabled = enabled, onClick = { onSquare(square) })
                                        .semantics {
                                            contentDescription = squareDescription(position, square) +
                                                when {
                                                    square !in destinations -> ""
                                                    forcedCapture -> ", must take"
                                                    else -> ", legal destination"
                                                }
                                        },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    if (square == lastFrom || square == lastTo) {
                                        Box(
                                            Modifier
                                                .fillMaxSize()
                                                .background(UltraVerseColors.cyan.copy(alpha = 0.10f)),
                                        )
                                        // The last move is a tape along the square's inner edge, not a tint: a line under the
                                        // pieces reads as a direction, two tinted tiles read as unrelated.
                                        Box(
                                            Modifier
                                                .align(
                                                    if (square == lastTo) Alignment.BottomCenter else Alignment.TopCenter,
                                                )
                                                .fillMaxWidth()
                                                .height(2.dp)
                                                .background(UltraVerseColors.cyan.copy(alpha = 0.7f)),
                                        )
                                    }
                                    if (square == selected) {
                                        Box(
                                            Modifier
                                                .fillMaxSize()
                                                .background(UltraVerseColors.cyan.copy(alpha = 0.10f)),
                                        )
                                        Box(
                                            Modifier
                                                .fillMaxSize()
                                                .border(2.dp, UltraVerseColors.cyan, RoundedCornerShape(2.dp)),
                                        )
                                    }
                                    if (square == checkedKing) {
                                        Box(
                                            Modifier
                                                .fillMaxSize()
                                                .background(
                                                    UltraVerseColors.unavailableStrong.copy(alpha = 0.18f),
                                                ),
                                        )
                                        Box(
                                            Modifier
                                                .fillMaxSize()
                                                .border(
                                                    2.dp,
                                                    UltraVerseColors.unavailableStrong,
                                                    RoundedCornerShape(2.dp),
                                                ),
                                        )
                                    }
                                    val piece = position.pieceAt(square)
                                    if (piece != ' ') {
                                        val white = piece.isUpperCase()
                                        Text(
                                            text = glyph(piece),
                                            color = if (white) UltraVerseColors.boardPieceWhite
                                            else UltraVerseColors.boardPieceBlack,
                                            fontSize = glyphSize,
                                            fontFamily = FontFamily.Serif,
                                            lineHeight = glyphLineHeight,
                                            style = TextStyle(
                                                shadow = Shadow(
                                                    color = if (white) UltraVerseColors.boardPieceWhiteEdge
                                                    else UltraVerseColors.boardPieceBlackEdge,
                                                    offset = Offset(0.8f, 0.8f),
                                                    blurRadius = 2f,
                                                ),
                                            ),
                                        )
                                    }
                                    if (square in destinations && piece == ' ') {
                                        Box(
                                            Modifier
                                                .size(squareSize * 0.24f)
                                                .background(UltraVerseColors.cyan, CircleShape),
                                        )
                                    }
                                    if (square in destinations && piece != ' ') {
                                        // A capture is violet, gold only when the ruleset compels it:
                                        // "you may take" and "you must take" are different games.
                                        val ring =
                                            if (forcedCapture) UltraVerseColors.gold else UltraVerseColors.violet
                                        Box(
                                            Modifier
                                                .size(squareSize * 0.86f)
                                                .border(3.dp, ring.copy(alpha = 0.9f), CircleShape),
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = rail, top = 4.dp),
        ) {
            for (file in 0 until 8) {
                Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.Center) {
                    Text(
                        text = ('a' + file).toString(),
                        color = UltraVerseColors.muted,
                        fontSize = 9.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
        }
    }
}

/** One line under the board: whose turn, whether it is check, and how it ended. */
@Composable
private fun StatusRail(
    outcome: ChessOutcome,
    mode: ChessMode,
    thinking: Boolean,
    check: Boolean,
    position: ChessPosition,
    lastMoveLabel: String?,
    rewardNote: String?,
    forcedCapture: Boolean,
) {
    // A result is stated in the vocabulary of the ruleset that ended it. In Anti-Chess nothing is "mated": there are
    // two ways to win, and each says which one happened, from the winner's point of view and from this player's.
    val headline = when (outcome) {
        is ChessOutcome.Win -> {
            val player = outcome.side == Side.White
            when (outcome.reason) {
                WinReason.Checkmate -> if (player) "You won — Black is mated" else "The computer won — you are mated"
                WinReason.AllPiecesLost ->
                    if (player) "You won — you gave away every piece" else "The computer won — it gave away every piece"
                WinReason.NoLegalMove ->
                    if (player) "You won — you were stalemated" else "The computer won — it was stalemated"
                WinReason.Resignation -> "You resigned — Black wins"
            }
        }
        ChessOutcome.Draw -> "Draw"
        ChessOutcome.Ongoing -> when {
            thinking -> "Computer thinking…"
            check -> "Check — your move"
            forcedCapture -> "Your move — the capture is the move"
            else -> "Your move"
        }
    }
    val detail = lastMoveLabel?.let { "Last move $it" } ?: "Tap a piece, then a highlighted square."
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(12.dp))
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .testTag("chess-status"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .background(
                        when (outcome) {
                            is ChessOutcome.Win -> if (outcome.side == Side.White) UltraVerseColors.supported else UltraVerseColors.unavailable
                            ChessOutcome.Draw -> UltraVerseColors.dim
                            ChessOutcome.Ongoing -> if (thinking) UltraVerseColors.gold else UltraVerseColors.cyan
                        },
                        CircleShape,
                    ),
            )
            Spacer(Modifier.width(8.dp))
            Text(
                text = headline,
                color = UltraVerseColors.ink,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = "Move ${position.fullmoveNumber}",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
            )
        }
        Spacer(Modifier.height(3.dp))
        Text(text = detail, color = UltraVerseColors.dim, fontSize = 11.sp)
        if (rewardNote != null) {
            Spacer(Modifier.height(6.dp))
            Text(
                text = rewardNote,
                color = UltraVerseColors.muted,
                fontSize = 11.sp,
                lineHeight = 16.sp,
                modifier = Modifier.testTag("chess-reward"),
            )
        }
    }
}

/**
 * What one resignation answer says on the screen.
 *
 * A recorded result is the only wording that claims anything happened; a refusal and an outage say what they
 * are, and a locked wallet says nothing was sent at all.
 */
private fun ChessResignOutcome.note(): String = when (this) {
    is ChessResignOutcome.Recorded -> {
        val result = when (outcome) {
            "white_wins" -> "White wins"
            "black_wins" -> "Black wins"
            "draw" -> "Draw"
            else -> outcome
        }
        "Resigned — $result. The service verified the signature over this position and recorded it (${digest.take(12)}…)."
    }
    is ChessResignOutcome.Refused -> "Not recorded: $message"
    is ChessResignOutcome.Unavailable -> "Not recorded: $message"
    ChessResignOutcome.WalletLocked -> "Open the wallet to resign — the resignation is signed with your own key."
}

/** `e2–e4`, `e5×d6`, `O-O`, `e7–e8=Q` — long algebraic, which needs no disambiguation table. */
private fun moveLabel(position: ChessPosition, move: Move): String {
    if (move.castle) {
        return if (ChessPosition.fileOf(move.to) == 6) "O-O" else "O-O-O"
    }
    // The position has already advanced, so the captured pawn of an en-passant move is not on `to`.
    val capture = move.enPassant || position.pieceAt(move.to) != ' '
    val from = squareName(move.from)
    val to = squareName(move.to)
    val promotion = move.promotion?.let { "=${it.name.first()}" }.orEmpty()
    return "$from${if (capture) "×" else "–"}$to$promotion"
}

private fun squareName(square: Int): String {
    val file = ('a' + ChessPosition.fileOf(square))
    val rank = 8 - ChessPosition.rankOf(square)
    return "$file$rank"
}

/** `wK e1` style, so a screen reader reads the square rather than a symbol. */
private fun squareDescription(position: ChessPosition, square: Int): String {
    val piece = position.pieceAt(square)
    val name = squareName(square)
    if (piece == ' ') return "$name, empty"
    val side = if (piece.isUpperCase()) "white" else "black"
    val type = when (piece.lowercaseChar()) {
        'p' -> "pawn"
        'n' -> "knight"
        'b' -> "bishop"
        'r' -> "rook"
        'q' -> "queen"
        else -> "king"
    }
    return "$name, $side $type"
}

private fun ChessPosition.occupantSide(square: Int): Side? = when {
    pieceAt(square) == ' ' -> null
    pieceAt(square).isUpperCase() -> Side.White
    else -> Side.Black
}

private fun glyph(piece: Char): String = when (piece) {
    'K' -> "♔"
    'Q' -> "♕"
    'R' -> "♖"
    'B' -> "♗"
    'N' -> "♘"
    'P' -> "♙"
    'k' -> "♚"
    'q' -> "♛"
    'r' -> "♜"
    'b' -> "♝"
    'n' -> "♞"
    'p' -> "♟"
    else -> ""
}
