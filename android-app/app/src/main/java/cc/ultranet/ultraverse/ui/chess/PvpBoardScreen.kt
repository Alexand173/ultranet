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
    matchId: String,
    myColour: String,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val address = controller.state.storedWallet?.address

    val flow = remember(address, matchId) {
        PvpBoardFlow(
            address = { controller.state.storedWallet?.address },
            read = { gameId, match -> gamesApi.matchMoves(gameId, match) },
            startRequest = { gameId, match, chain, nonce, timestamp, publicKey, signature ->
                gamesApi.startMatch(gameId, match, chain, nonce, timestamp, publicKey, signature)
            },
            moveRequest = { gameId, match, chain, ply, move, nonce, timestamp, publicKey, signature ->
                gamesApi.submitMove(gameId, match, chain, ply, move, nonce, timestamp, publicKey, signature)
            },
            sign = { preimage -> controller.signGameMessage(preimage) },
        )
    }

    var report by remember(matchId) { mutableStateOf<UltraNetGamesApi.MovesReport?>(null) }
    var refusal by remember(matchId) { mutableStateOf<String?>(null) }
    var note by remember(matchId) { mutableStateOf<String?>(null) }
    var busy by remember(matchId) { mutableStateOf(false) }
    var confirmingResign by remember(matchId) { mutableStateOf(false) }
    var resigned by remember(matchId) { mutableStateOf(false) }

    // The same transcript, read twice: as a position to draw, and as the moves a resignation has to carry so the
    // payload says which game it ends.
    val played = remember(report?.moves) { ChessUci.movesOf(report?.moves ?: emptyList()) }
    val position = remember(played) { played?.let { moves -> moves.fold(ChessPosition.standard()) { at, move -> ChessRules.apply(at, move) } } }
    val legalMoves = remember(position) {
        if (position == null) emptyList() else ChessRules.legalMoves(position, ChessMode.Classic)
    }
    val myTurn = report?.verified == true && report?.turn == myColour && !resigned
    val finished = report?.finished == true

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

    fun play(square: Int) {
        val current = position ?: return
        val mine = ChessRules.legalMoves(current, ChessMode.Classic).filter { it.from == square }
        if (mine.isEmpty() || !myTurn || busy) return
        val ply = (report?.plies ?: 0) + 1
        val chosen = mine.first()
        busy = true
        scope.launch {
            when (val answer = flow.send(matchId, ply, ChessUci.of(chosen), myColour)) {
                is PvpPlyOutcome.Sent -> {
                    note = null
                    refresh()
                }
                is PvpPlyOutcome.NotYourTurn -> refusal = answer.message
                is PvpPlyOutcome.Refused -> refusal = answer.message
                is PvpPlyOutcome.WalletLocked -> note = "Unlock your wallet to move."
                is PvpPlyOutcome.Unavailable -> note = answer.message
            }
            busy = false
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

        if (position != null) {
            ChessBoard(
                position = position,
                legalMoves = legalMoves,
                selected = null,
                lastFrom = null,
                lastTo = null,
                mode = ChessMode.Classic,
                forcedCapture = false,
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
            if (!finished && !resigned) {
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
                        val snapshot = ChessGameSnapshot(
                            matchId = matchId,
                            startFen = ChessPosition.standard().toFen(),
                            moves = played ?: emptyList(),
                            side = if (myColour == "white") Side.White else Side.Black,
                            mode = ChessMode.Classic,
                        )
                        busy = true
                        scope.launch {
                            when (val answer = resignChessGame(controller, gamesApi, snapshot)) {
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
