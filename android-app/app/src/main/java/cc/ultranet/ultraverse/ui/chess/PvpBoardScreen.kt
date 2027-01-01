package cc.ultranet.ultraverse.ui.chess

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.games.reportChessResult
import cc.ultranet.ultraverse.ui.games.PlayGates
import cc.ultranet.ultraverse.ui.games.resignChessGame
import cc.ultranet.ultraverse.wallet.WalletController
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * A game between two people, played through the service.
 *
 * # The service is the board
 *
 * This screen owns no game. What it shows is `GET /matches/{game}/{match}/moves` — the transcript the opponent's
 * plies arrive in — replayed through `ChessRules` so the same bytes draw the same position here as on the other
 * phone. A tap does not move a piece: it sends a signed ply, and the board changes when the next read says it did.
 *
 * That is why there is one state the single-player screen has never had:
 *
 * * `verified == false` means the referee has not confirmed the game — an illegal ply, a ply signed by the wrong
 *   side, a transcript it could not read. The board freezes, says the reason, and accepts nothing. There is no
 *   fallback to "the moves I saw", because those moves are exactly what is in doubt.
 *
 * # Whose move it is
 *
 * It comes from the service (`turn`), never from a local count. Two phones counting plies independently would
 * eventually disagree, and the one that is wrong would keep offering moves the service refuses.
 */
@Composable
internal fun PvpBoardScreen(
    controller: WalletController,
    gamesApi: UltraNetGamesApi,
    target: PvpBoardTarget,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val matchId = target.matchId
    val myColour = target.colour
    val address = controller.state.storedWallet?.address

    val flow = remember(address, matchId) {
        PvpBoardFlow(
            wallet = PvpWallet.of(controller),
            read = { gameId, match -> gamesApi.matchMoves(gameId, match) },
            readMatch = { gameId, match -> gamesApi.registeredMatch(gameId, match) },
            startRequest = { gameId, match, chain, nonce, timestamp, publicKey, signature ->
                gamesApi.startMatch(gameId, match, chain, nonce, timestamp, publicKey, signature)
            },
            moveRequest = { gameId, match, chain, ply, move, nonce, timestamp, publicKey, signature ->
                gamesApi.submitMove(gameId, match, chain, ply, move, nonce, timestamp, publicKey, signature)
            },
        )
    }

    var report by remember(matchId) { mutableStateOf<UltraNetGamesApi.MovesReport?>(null) }
    var refusal by remember(matchId) { mutableStateOf<String?>(null) }
    var note by remember(matchId) { mutableStateOf<String?>(null) }
    var busy by remember(matchId) { mutableStateOf(false) }
    var confirmingResign by remember(matchId) { mutableStateOf(false) }
    var resigned by remember(matchId) { mutableStateOf(false) }
    var selected by remember(matchId) { mutableStateOf<Int?>(null) }
    var reporting by remember(matchId) { mutableStateOf(false) }
    var reportNote by remember(matchId) { mutableStateOf<String?>(null) }
    var reported by remember(matchId) { mutableStateOf(false) }

    // The same transcript, read twice: as a position to draw, and as the moves a resignation has to carry so the
    // payload says which game it ends.
    // Only a transcript the service has verified is drawn. An unverified one is a claim by one side, and a board built
    // from it would offer moves against a position nobody has refereed — `GamesApi` says to treat it as no state.
    val verified = report?.verified == true
    val played = remember(report?.moves, verified) { if (verified) ChessUci.movesOf(report?.moves ?: emptyList()) else null }
    val position = remember(played, verified) {
        PlayGates.boardFromTranscript(
            verified,
            played?.let { moves -> moves.fold(ChessPosition.standard()) { at, move -> ChessRules.apply(at, move) } },
        )
    }
    val legalMoves = remember(position) {
        // `legalMoves` narrows to a compulsory capture in Anti-Chess already, so this list is what the ruleset offers:
        // offering the quiet moves too would be offering moves the service refuses.
        if (position == null) emptyList() else ChessRules.legalMoves(position, target.mode)
    }
    val myTurn = report?.verified == true && report?.turn == myColour && !resigned && !reported
    val finished = report?.finished == true
    // Both endings describe this match: the lobby declared it, and the opponent is a wallet that signed it.
    val offer = if (reported) null else pvpReportOffer(report, myColour)

    /** This match as an ending has to describe it: the transcript's own plies, and who is on the other side. */
    fun snapshot() = ChessGameSnapshot(
        matchId = matchId,
        startFen = null,
        moves = played ?: emptyList(),
        side = if (myColour == "white") Side.White else Side.Black,
        mode = target.mode,
        opponent = target.opponent,
        declared = true,
    )

    /** One read, and the only thing that ever sets the board. */
    suspend fun refresh() {
        when (val answer = flow.transcript(matchId)) {
            is PvpTranscriptOutcome.Verified -> {
                report = answer.report
                refusal = null
            }
            is PvpTranscriptOutcome.Unverified -> {
                report = answer.report
                refusal = answer.report.reason
            }
            is PvpTranscriptOutcome.Refused -> refusal = answer.message
            is PvpTranscriptOutcome.Unavailable -> note = answer.message
        }
    }

    LaunchedEffect(matchId) { refresh() }
    // Two seconds while the other side is on move, ten when it is this one: the number that matters is the one that
    // changes without this phone doing anything.
    LaunchedEffect(matchId, report?.turn, report?.verified, finished) {
        while (!finished) {
            delay(if (report?.turn == myColour) 10_000 else 2_000)
            refresh()
        }
    }

    /**
     * A tap picks a piece, and the second tap picks where it goes.
     *
     * The first version of this sent the first legal move from the touched square, which is fine for a bishop and
     * wrong for every pawn: `e2` has two destinations, and the board played `e2e3`. The two taps a player already
     * makes on the single-player board are the interface here too — one square is not a move.
     */
    fun play(square: Int) {
        val current = position ?: return
        if (!myTurn || busy) return
        val legal = ChessRules.legalMoves(current, target.mode)
        val from = selected
        val chosen = if (from != null && from != square) {
            legal.firstOrNull { it.from == from && it.to == square }
        } else {
            null
        }
        if (chosen == null) {
            // Nothing to move to: a tap either picks one of this side's pieces or clears the selection.
            selected = square.takeIf { target -> legal.any { it.from == target } }
            return
        }
        val ply = (report?.plies ?: 0) + 1
        selected = null
        busy = true
        scope.launch {
            when (val answer = flow.send(matchId, ply, ChessUci.of(chosen), myColour)) {
                is PvpPlyOutcome.Sent -> {
                    note = null
                    refresh()
                }
                // A refused move is not a broken game: the board re-reads it, so the player sees the position the
                // service actually holds instead of the one this phone believed when it signed.
                is PvpPlyOutcome.NotYourTurn -> {
                    note = answer.message
                    refresh()
                }
                is PvpPlyOutcome.Refused -> {
                    note = answer.message
                    refresh()
                }
                is PvpPlyOutcome.WalletLocked -> note = "Unlock your wallet to move."
                is PvpPlyOutcome.Unavailable -> note = answer.message
            }
            busy = false
        }
    }

    fun reportGame(action: PvpReportOffer) {
        if (reporting || busy) return
        reporting = true
        reportNote = null
        scope.launch {
            when (val answer = reportChessResult(controller, gamesApi, snapshot(), action.claim)) {
                is ChessResignOutcome.Recorded -> {
                    reported = true
                    reportNote = null
                    refresh()
                }
                is ChessResignOutcome.Refused -> {
                    if (answer.code == "event_already_recorded" || answer.code == "match_not_playing") {
                        reportNote = "Somebody already reported this game."
                        reported = true
                        refresh()
                    } else {
                        reportNote = answer.message
                    }
                }
                ChessResignOutcome.WalletLocked -> reportNote = "Unlock your wallet to report."
                is ChessResignOutcome.Unavailable -> reportNote = answer.message
            }
            reporting = false
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onBack) { Text("Back", fontSize = 12.sp) }
            Spacer(Modifier.width(4.dp))
            Text(
                text = "PvP",
                color = UltraVerseColors.ink,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
            )
            Spacer(Modifier.width(8.dp))
            Text(
                text = "you are ${if (myColour == "white") "White" else "Black"}",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = matchId,
                color = UltraVerseColors.muted,
                fontSize = 9.sp,
                fontFamily = FontFamily.Monospace,
            )
        }

        if (report != null && !verified) {
            Text(
                text = "This transcript is not verified, so the board is not drawn. A position neither side's referee " +
                    "has accepted is not a game state, and playing from it would offer moves the service refuses.",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
            )
        }

        if (position != null) {
            ChessBoard(
                position = position,
                legalMoves = legalMoves,
                selected = selected,
                // The opponent's ply is the last thing that happened here; showing it is how a player follows the game.
                lastFrom = played?.lastOrNull()?.from,
                lastTo = played?.lastOrNull()?.to,
                mode = target.mode,
                // Anti-Chess says so on the board: the capture it forces is shown before the player picks a piece.
                forcedCapture = ChessRules.captureIsCompulsory(position, legalMoves, target.mode),
                enabled = myTurn && !busy,
                onSquare = { play(it) },
            )
        } else {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(120.dp)
                    .background(UltraVerseColors.surface, RoundedCornerShape(12.dp))
                    .testTag("pvp-board-waiting"),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = if (refusal != null) "This game cannot be shown" else "Reading the game…",
                    color = UltraVerseColors.dim,
                    fontSize = 12.sp,
                )
            }
        }

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(UltraVerseColors.surface, RoundedCornerShape(12.dp))
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .background(
                            if (finished || refusal != null) UltraVerseColors.supported else UltraVerseColors.gold,
                            RoundedCornerShape(3.dp),
                        )
                        .width(7.dp)
                        .height(7.dp),
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    text = headline(report, myColour, myTurn, resigned),
                    color = UltraVerseColors.ink,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f).testTag("pvp-board-state"),
                )
                Text(
                    text = "${report?.plies ?: 0} plies",
                    color = UltraVerseColors.dim,
                    fontSize = 10.sp,
                    fontFamily = FontFamily.Monospace,
                    modifier = Modifier.testTag("pvp-board-plies"),
                )
            }
            Text(
                text = detail(report, myTurn, busy, refusal),
                color = if (refusal != null) UltraVerseColors.unavailableStrong else UltraVerseColors.dim,
                fontSize = 11.sp,
                lineHeight = 16.sp,
                modifier = Modifier.testTag("pvp-board-detail"),
            )
            note?.let {
                Text(text = it, color = UltraVerseColors.dim, fontSize = 10.sp, lineHeight = 14.sp)
            }
            offer?.let { action ->
                // The outcome is the referee's, not a choice: the button says what it will report and does it.
                Text(
                    text = action.detail,
                    color = UltraVerseColors.dim,
                    fontSize = 10.sp,
                    lineHeight = 14.sp,
                )
                Button(
                    onClick = { reportGame(action) },
                    enabled = !reporting && !busy && report?.matchState != "settled",
                    modifier = Modifier.fillMaxWidth().height(44.dp).testTag("pvp-report"),
                    shape = RoundedCornerShape(12.dp),
                ) { Text(if (reporting) "Reporting…" else action.label, fontSize = 13.sp) }
            }
            reportNote?.let {
                Text(
                    text = it,
                    color = UltraVerseColors.unavailableStrong,
                    fontSize = 10.sp,
                    lineHeight = 14.sp,
                    modifier = Modifier.testTag("pvp-report-note"),
                )
            }
            // Resigning carries the transcript, so it is offered only for one the service verified: an unverified
            // transcript would sign a game that does not exist as far as the referee is concerned.
            if (!finished && !resigned && !reported && position != null) {
                TextButton(
                    onClick = { confirmingResign = true },
                    enabled = !busy,
                    modifier = Modifier.testTag("pvp-resign"),
                ) {
                    Text("Resign", fontSize = 12.sp)
                }
            }
        }
    }

    if (confirmingResign) {
        AlertDialog(
            onDismissRequest = { confirmingResign = false },
            title = { Text("Resign this game?") },
            text = {
                Text(
                    "The result is recorded and the loser's stake is paid to the winner. This cannot be undone.",
                    fontSize = 12.sp,
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirmingResign = false
                        busy = true
                        scope.launch {
                            when (val answer = resignChessGame(controller, gamesApi, snapshot())) {
                                is ChessResignOutcome.Recorded -> {
                                    resigned = true
                                    refresh()
                                }
                                is ChessResignOutcome.Refused -> refusal = answer.message
                                ChessResignOutcome.WalletLocked -> note = "Unlock your wallet to resign."
                                is ChessResignOutcome.Unavailable -> note = answer.message
                            }
                            busy = false
                        }
                    },
                ) { Text("Resign", fontSize = 12.sp) }
            },
            dismissButton = {
                TextButton(onClick = { confirmingResign = false }) { Text("Keep playing", fontSize = 12.sp) }
            },
        )
    }
}

/**
 * The one line that says where the game stands.
 *
 * The vocabulary is the service's: `verified` decides whether there is a board at all, `turn` decides whose move it
 * is, and a finished game names the winner from this player's side.
 */
private fun headline(
    report: UltraNetGamesApi.MovesReport?,
    myColour: String,
    myTurn: Boolean,
    resigned: Boolean,
): String {
    if (resigned) return "You resigned"
    if (report == null) return "Reading the game"
    if (!report.verified) return "Not confirmed by the service"
    return when (report.winner) {
        "draw" -> "Draw"
        "white", "black" -> {
            val mine = report.winner == myColour
            if (mine) "You won" else "You lost"
        }
        else -> if (myTurn) "Your move" else "Their move"
    }
}

private fun detail(
    report: UltraNetGamesApi.MovesReport?,
    myTurn: Boolean,
    busy: Boolean,
    refusal: String?,
): String {
    if (refusal != null) {
        return "The service has not confirmed this game: $refusal. Nothing can be played until it does."
    }
    if (report == null) return "Asking the service for the game."
    if (!report.verified) return "The service has not confirmed this game, so the board is frozen."
    if (busy) return "Sending your move…"
    if (report.finished) {
        return "The game is over. ${
            if (report.winner == "draw") "It was a draw." else "The result is recorded."
        }"
    }
    return if (myTurn) {
        "Tap a piece, then a highlighted square."
    } else {
        "Waiting for the other player."
    }
}
