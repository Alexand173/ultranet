package cc.ultranet.ultraverse.ui.games

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.CardGiftcard
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.data.AnswerTurn
import cc.ultranet.ultraverse.data.signIn
import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.PayoutReport
import cc.ultranet.ultraverse.data.RecordedLevel
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.data.WalletReport
import cc.ultranet.ultraverse.data.WinReport
import cc.ultranet.ultraverse.ui.chess.ChessGameSnapshot
import cc.ultranet.ultraverse.ui.chess.ChessResignOutcome
import cc.ultranet.ultraverse.ui.chess.ChessEndingFlow
import cc.ultranet.ultraverse.ui.chess.ChessStartOutcome
import cc.ultranet.ultraverse.ui.chess.ChessWin
import cc.ultranet.ultraverse.ui.chess.EventSubmission
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.serverCode
import cc.ultranet.ultraverse.ui.grid.GridDay
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.WalletController
import cc.ultranet.ultraverse.ui.tool.ToolInlineMessage
import cc.ultranet.ultraverse.ui.tool.ToolPrimaryAction
import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
import cc.ultranet.ultraverse.ui.tool.ToolStatusPill
import cc.ultranet.ultraverse.ui.tool.ToolStatusTone
import cc.ultranet.ultraverse.ui.tool.shortAddress
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Resign one game: declare the match, sign the resignation with the wallet's own key, submit it, and answer
 * with what the service said.
 *
 * The wallet's seed never leaves [WalletController] — it is handed the canonical bytes and returns a proof —
 * and nothing here decides that the game is over. That answer comes from the service, which checks the
 * signature, the registered match and the position itself.
 */
internal suspend fun resignChessGame(
    controller: WalletController,
    gamesApi: UltraNetGamesApi,
    snapshot: ChessGameSnapshot,
): ChessResignOutcome = chessEndingFlow(controller, gamesApi).resign(snapshot)

/**
 * Report a finished game: the same event machinery as a resignation, with kind `result` and this side's claim.
 *
 * The payload carries the plies the game was played with, so the service can check the result against the transcript
 * it holds (§3.3) and settle the stakes on the game that actually happened. Only the service's word settles anything;
 * this function returns what it answered and nothing more.
 */
internal suspend fun reportChessResult(
    controller: WalletController,
    gamesApi: UltraNetGamesApi,
    snapshot: ChessGameSnapshot,
    claim: Int,
): ChessResignOutcome = chessEndingFlow(controller, gamesApi).report(snapshot, claim)

/** The ending flow, wired to the live wallet and the service. One wiring for both endings. */
private fun chessEndingFlow(controller: WalletController, gamesApi: UltraNetGamesApi): ChessEndingFlow {
    return ChessEndingFlow(
        address = { controller.state.storedWallet?.address?.takeIf { controller.state.unlocked } },
        sign = { preimage -> controller.signGameMessage(preimage) },
        stateCommitment = { game, chain, match, payload ->
            GameEventSigner.stateCommitment(game, chain, match, payload)
        },
        declare = { declaration: MatchDeclaration ->
            gamesApi.registerMatch(
                action = declaration.action,
                gameId = declaration.gameId,
                chainId = declaration.chainId,
                matchId = declaration.matchId,
                white = declaration.white,
                black = declaration.black,
                nonce = declaration.nonce,
                timestamp = declaration.timestamp,
                publicKeyHex = declaration.publicKeyHex,
                signatureHex = declaration.signatureHex,
            )
        },
        submit = { event: EventSubmission ->
            gamesApi.submitSignedEvent(
                gameId = event.gameId,
                chainId = event.chainId,
                matchId = event.matchId,
                kind = event.kind,
                side = event.side,
                payloadHex = event.payloadHex,
                stateCommitmentHex = event.stateCommitmentHex,
                white = event.white,
                black = event.black,
                nonce = event.nonce,
                timestamp = event.timestamp,
                proofs = event.proofs,
            )
        },
    )
}

/** Mirrors the server's rule: a chess game shorter than this is not reported for a reward. */
internal const val CHESS_MIN_PLIES = 10

/** `0.000010` for 10 base units: six decimals, no rounding. */
internal fun formatUnits(units: Long): String = "${units / 1_000_000}.${(units % 1_000_000).toString().padStart(6, '0')}"

/** One line for the screen about what became of a win, and whether it is good news. */
internal data class RewardNote(val text: String, val positive: Boolean, val retryable: Boolean = false)

private const val TEST_REWARD = "Test reward"

internal fun rewardNote(result: GamesResult<WinReport>): RewardNote = when (result) {
    is GamesResult.Ok -> {
        val report = result.value
        when {
            !report.win -> RewardNote(
                "The server checked your answer against its own copy of today's puzzle and did not count it. " +
                    "If this keeps happening, your day and the server's may differ.",
                positive = false,
            )
            // The tenth answer finishes the day, and the day is what pays. Saying "a level does not pay" there
            // would be true of the level and wrong about what just happened, so the day's answer wins.
            report.completion != null -> when (report.completion.outcome) {
                "rewarded" -> RewardNote(
                    "$TEST_REWARD: +${report.completion.units} units " +
                        "(${formatUnits(report.completion.units)} \$ULTRA) reserved from the game's pool " +
                        "for finishing today's ten boards.",
                    positive = true,
                )
                else -> RewardNote(
                    "All ten boards are recorded, and nothing was paid for the day: " +
                        (report.completion.message ?: "the game's pool could not cover it."),
                    positive = false,
                )
            }
            report.outcome == "rewarded" -> RewardNote(
                buildString {
                    append("$TEST_REWARD: +${report.rewardUnits} units (${formatUnits(report.rewardUnits)} \$ULTRA) credited.")
                    append(
                        if (report.verified) {
                            " Checked by the server."
                        } else {
                            " Chess results are reported by your phone, so this prize is small and capped."
                        },
                    )
                },
                positive = true,
            )
            else -> RewardNote(report.message ?: "Your win is recorded, without a reward.", positive = false)
        }
    }
    is GamesResult.Refused -> when (result.code) {
        "date_mismatch" -> RewardNote(
            "Your phone's date doesn't match the server's (it is ${result.serverDate ?: "a different day"} there). " +
                "Set your clock to automatic to be rewarded.",
            positive = false,
        )
        else -> RewardNote(result.message, positive = false, retryable = result.code in RETRYABLE)
    }
    is GamesResult.Unavailable -> RewardNote(
        "Rewards are unavailable right now, so this win was not recorded. You can send it again.",
        positive = false,
        retryable = true,
    )
}

private val RETRYABLE = setOf("service_disabled", "chain_unavailable")

internal suspend fun submitGridReward(
    api: UltraNetGamesApi,
    address: String?,
    day: GridDay,
    level: Int,
    answer: List<AnswerTurn>,
): RewardNote = when {
    !day.official -> RewardNote("Practice puzzles are not rewarded.", positive = false)
    address == null -> RewardNote("Create a wallet to be credited for wins.", positive = false)
    else -> rewardNote(api.submitGridAnswer(address, day.date, level, answer))
}

/**
 * What the games service needs to know the win came from this wallet: its public key, and a way to sign a digest.
 * The seed stays inside the controller; this carries neither it nor the private key.
 */
internal data class GamesSigner(
    val publicKeyHex: String,
    val signDigest: suspend (ByteArray) -> ByteArray?,
)

/**
 * Makes sure the request goes out with a session: an existing one is used as it is, and only when there is none does
 * this sign in. `false` means the win must not be sent — a locked wallet, a refused challenge, a failed verify.
 */
private suspend fun ensureSession(
    api: UltraNetGamesApi,
    address: String,
    signer: GamesSigner?,
): Boolean {
    if (api.session.current() != null) return true
    if (signer == null) return false
    return signIn(api, address, signer.publicKeyHex, signer.signDigest) is GamesResult.Ok
}

/**
 * Ask the service for this wallet's Random start.
 *
 * Random's position is the service's, so this is the only way the screen may obtain one. A session is what the start
 * is filed against, so it signs in first when there is none — the same rule the result submission follows — and every
 * failure comes back as a sentence for the player rather than as an empty board.
 */
internal suspend fun requestRandomChessStart(
    api: UltraNetGamesApi,
    address: String?,
    signer: GamesSigner?,
): ChessStartOutcome {
    if (address == null) {
        return ChessStartOutcome.Refused(
            "Create a wallet to play Random: the service issues each day's start to a wallet.",
        )
    }
    if (!ensureSession(api, address, signer)) {
        return ChessStartOutcome.Refused(
            "Sign in to play Random: the service issues each day's start to a wallet, not to a browser.",
        )
    }
    return when (val answer = api.requestChessStart(address)) {
        is GamesResult.Ok -> ChessStartOutcome.Issued(answer.value.fen, answer.value.day, answer.value.reused)
        is GamesResult.Refused -> ChessStartOutcome.Refused(answer.message)
        is GamesResult.Unavailable -> ChessStartOutcome.Unavailable(answer.message)
    }
}

/**
 * The wins the service already holds for this day's board, or null when it could not be asked.
 *
 * Signed in first, because the day route answers for a wallet rather than for the world: an existing session
 * is reused and one is minted only when the wallet is unlocked and can sign. Every other outcome — a locked
 * wallet, no network, an older service, a refused read — is null, and what this phone holds stands. Telling a
 * finished day from a fresh one is a convenience, never a gate on play.
 */
internal suspend fun fetchRecordedLevels(
    api: UltraNetGamesApi,
    address: String?,
    day: GridDay,
    signer: GamesSigner?,
): List<RecordedLevel>? {
    if (!day.official || address == null) return null
    if (!ensureSession(api, address, signer)) return null
    return when (val result = api.recordedLevels(address, day.date)) {
        is GamesResult.Ok -> result.value
        is GamesResult.Refused -> null
        is GamesResult.Unavailable -> null
    }
}

internal suspend fun submitChessReward(
    api: UltraNetGamesApi,
    address: String?,
    win: ChessWin,
    signer: GamesSigner? = null,
): RewardNote = when {
    address == null -> RewardNote("Create a wallet to be credited for wins.", positive = false)
    win.plies < CHESS_MIN_PLIES -> RewardNote(
        "Too short to count: a game needs at least $CHESS_MIN_PLIES plies (half-moves) to be rewarded.",
        positive = false,
    )
    else -> {
        // Signed or not at all: a result belongs to the wallet that played it, and an anonymous attempt would be a
        // refusal dressed up as a submission. No fallback, and no second attempt without the session.
        if (!ensureSession(api, address, signer)) {
            return RewardNote("Sign in to send your win: unlock the wallet and try again.", positive = false)
        }
        // The payload is the evidence: the `result/v1` bytes are what the service's approved referee replays before
        // the result is judged. It travels only when this client could describe the game that was played.
        rewardNote(api.submitChessResult(address, win.gameId, win.mode.serverCode(), win.plies, win.payloadHex))
    }
}

private val TESTING_NOTE =
    "These are small test rewards. UltraGrid answers are checked by the server; chess results are reported by " +
        "your phone, so chess prizes are capped and can stop at any time."

/**
 * The card's badge: what the last wallet read proved, and nothing beyond it.
 *
 * "Connected" is reserved for an answer that carried a balance. A refusal from a reachable service is not an
 * outage and does not read as one, and a phone with no wallet is not "offline" — it has nothing to ask about.
 */
private data class RewardsBadge(val label: String, val tone: ToolStatusTone)

private fun rewardsBadge(address: String?, wallet: GamesResult<WalletReport>?): RewardsBadge = when {
    address == null -> RewardsBadge("No wallet", ToolStatusTone.NEUTRAL)
    wallet == null -> RewardsBadge("Reading…", ToolStatusTone.NEUTRAL)
    wallet is GamesResult.Ok -> RewardsBadge("Connected", ToolStatusTone.POSITIVE)
    // A refusal is an answer. Calling it "Not connected" would blame the network for what the service decided,
    // and the card body below already quotes the service's own reason.
    wallet is GamesResult.Refused -> RewardsBadge("Refused", ToolStatusTone.NEGATIVE)
    else -> RewardsBadge("Offline", ToolStatusTone.NEGATIVE)
}

/**
 * What the player has earned, and the one thing they can do with it. The balance is read from the
 * server, never kept here, so the screen cannot show money the server does not owe.
 */
@Composable
internal fun RewardsCard(address: String?, api: UltraNetGamesApi, modifier: Modifier = Modifier) {
    var wallet by remember { mutableStateOf<GamesResult<WalletReport>?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    var confirming by remember { mutableStateOf(false) }
    var withdrawing by remember { mutableStateOf(false) }
    var withdrawNote by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()

    LaunchedEffect(address, reload) {
        wallet = if (address == null) null else api.wallet(address)
    }
    // While a withdrawal is open, watch it: the player should see it become paid without leaving.
    val open = (wallet as? GamesResult.Ok)?.value?.openPayout
    LaunchedEffect(open?.id, open?.state) {
        var current: PayoutReport? = open
        while (current != null && current.isOpen) {
            delay(10_000)
            when (val next = api.payout(current.id)) {
                is GamesResult.Ok -> {
                    current = next.value
                    if (!next.value.isOpen) reload += 1
                }
                else -> Unit
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(14.dp)
            .testTag("rewards-card"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                imageVector = Icons.Outlined.CardGiftcard,
                contentDescription = null,
                tint = UltraVerseColors.cyan,
                modifier = Modifier.size(20.dp),
            )
            Spacer(Modifier.width(8.dp))
            ToolSectionLabel("YOUR REWARDS", color = UltraVerseColors.cyan, modifier = Modifier.weight(1f))
            val badge = rewardsBadge(address, wallet)
            ToolStatusPill(
                text = badge.label,
                tone = badge.tone,
                modifier = Modifier.testTag("rewards-connection"),
            )
        }
        Spacer(Modifier.height(6.dp))
        when {
            address == null -> Text(
                text = "Create a wallet to collect rewards.",
                color = UltraVerseColors.muted,
                fontSize = 13.sp,
                modifier = Modifier.testTag("rewards-status"),
            )
            wallet == null -> Text("Loading…", color = UltraVerseColors.dim, fontSize = 13.sp)
            else -> when (val result = wallet) {
                is GamesResult.Ok -> WalletBody(
                    report = result.value,
                    withdrawing = withdrawing,
                    withdrawNote = withdrawNote,
                    onWithdraw = { confirming = true },
                )
                is GamesResult.Refused -> Text(result.message, color = UltraVerseColors.muted, fontSize = 13.sp)
                is GamesResult.Unavailable -> Column {
                    Text(
                        text = "Rewards are unavailable right now.",
                        color = UltraVerseColors.muted,
                        fontSize = 13.sp,
                        modifier = Modifier.testTag("rewards-status"),
                    )
                    TextButton(onClick = { reload += 1 }) { Text("Try again", color = UltraVerseColors.cyan, fontSize = 12.sp) }
                }
                null -> Unit
            }
        }
        Spacer(Modifier.height(8.dp))
        Text(text = TESTING_NOTE, color = UltraVerseColors.dim, fontSize = 11.sp, lineHeight = 16.sp)
    }

    val report = (wallet as? GamesResult.Ok)?.value
    if (confirming && report != null && address != null) {
        AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text("Withdraw ${report.availableUltra} \$ULTRA?") },
            text = {
                Text(
                    "It is sent to your own wallet address ${shortAddress(address)}. The network fee is paid by " +
                        "the rewards wallet, not by you.",
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirming = false
                        withdrawing = true
                        scope.launch {
                            withdrawNote = when (val result = api.withdraw(address)) {
                                is GamesResult.Ok -> null
                                is GamesResult.Refused -> result.message
                                is GamesResult.Unavailable -> "Withdrawals are unavailable right now. Your balance is unchanged."
                            }
                            withdrawing = false
                            reload += 1
                        }
                    },
                    modifier = Modifier.testTag("rewards-withdraw-confirm"),
                ) { Text("Withdraw") }
            },
            dismissButton = { TextButton(onClick = { confirming = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun WalletBody(
    report: WalletReport,
    withdrawing: Boolean,
    withdrawNote: String?,
    onWithdraw: () -> Unit,
) {
    Text(
        text = "${report.availableUltra} \$ULTRA",
        color = UltraVerseColors.ink,
        fontSize = 24.sp,
        fontWeight = FontWeight.Bold,
        modifier = Modifier.testTag("rewards-balance"),
    )
    Text(
        text = "${report.availableUnits} units available · ${formatUnits(report.paidUnits)} \$ULTRA already paid out",
        color = UltraVerseColors.muted,
        fontSize = 12.sp,
    )
    if (report.today.isNotEmpty()) {
        Text(
            text = "Today: " + report.today.joinToString(" · ") {
                val name = if (it.game == "grid") "UltraGrid" else "Ultra Chess"
                val unpaid = if (it.recorded > 0) " (+${it.recorded} recorded)" else ""
                "$name ${it.rewarded} rewarded$unpaid"
            },
            modifier = Modifier.padding(top = 4.dp),
            color = UltraVerseColors.dim,
            fontSize = 11.sp,
        )
    }
    Spacer(Modifier.height(10.dp))
    val open = report.openPayout
    when {
        open != null -> ToolInlineMessage(
            title = "Withdrawal ${open.amountUltra} \$ULTRA · ${open.state}",
            text = open.message + (open.transactionHash?.let { " Transaction ${shortAddress(it)}." } ?: ""),
        )
        report.payoutsPaused -> ToolInlineMessage(
            text = "Withdrawals are paused right now. Your balance is safe and stays yours.",
            title = "Paused",
        )
        else -> {
            ToolPrimaryAction(
                label = if (withdrawing) "Withdrawing…" else "Withdraw ${report.availableUltra} \$ULTRA",
                onClick = onWithdraw,
                enabled = report.canWithdraw,
                busy = withdrawing,
                icon = Icons.Outlined.AccountBalanceWallet,
                modifier = Modifier.testTag("rewards-withdraw"),
            )
            // Stated whether or not the button is on: the threshold answers "how much do I need" either way.
            Text(
                text = "Minimum withdrawal: ${formatUnits(report.minWithdrawUnits)} \$ULTRA.",
                modifier = Modifier.padding(top = 6.dp),
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
            )
        }
    }
    withdrawNote?.let {
        Spacer(Modifier.height(8.dp))
        ToolInlineMessage(text = it, isError = true, title = "Withdrawal not started")
    }
}
