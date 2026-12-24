package cc.ultranet.ultraverse.ui.chess

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.wallet.WalletController
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * The PvP lobby, in the order the protocol forced: address first, code second.
 *
 * A declaration is signed over **both** wallets, so the player who declares must already know the opponent's
 * address. Whoever wants to be found shows an address; the other declares the match and answers with a code; the
 * first enters the code and accepts. Two panes, two messages, no assumption anywhere:
 *
 * * nothing is shown as ready until the service says the match is `active`;
 * * the code is the match id, grouped 4-4-4-4, and a code this build did not issue is refused before a request;
 * * the waiting pane reads the match every few seconds, so a reconnected phone learns the truth from the service
 *   rather than from what it remembers doing.
 *
 * Staking is the next step and is not on this screen: a match is `active` here, and nothing starts a game until
 * both sides' stakes are `held` — which the service now answers for.
 */
@Composable
internal fun PvpLobbyScreen(
    controller: WalletController,
    gamesApi: UltraNetGamesApi = remember { UltraNetGamesApi() },
    onBack: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboardManager.current
    val myAddress = controller.state.storedWallet?.address

    val flow = remember(controller, gamesApi) {
        PvpLobbyFlow(
            address = { controller.state.storedWallet?.address },
            sign = { preimage ->
                controller.signGameMessage(preimage)
            },
            declare = { declaration ->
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
            read = { gameId, matchId -> gamesApi.registeredMatch(gameId, matchId) },
        )
    }

    // Which side of the handshake this phone is on. The protocol has no third role.
    var hosting by remember { mutableStateOf(true) }
    var hostAddress by remember { mutableStateOf("") }
    var codeTyped by remember { mutableStateOf("") }
    var code by remember { mutableStateOf<String?>(null) }
    var report by remember { mutableStateOf<UltraNetGamesApi.MatchReport?>(null) }
    var note by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }

    fun say(outcome: PvpLobbyOutcome) {
        when (outcome) {
            is PvpLobbyOutcome.Created -> {
                code = outcome.code
                report = outcome.report
                note = "Code ready. Send it to your opponent."
            }
            is PvpLobbyOutcome.Joined -> {
                report = outcome.report
                note = "Both wallets are bound. The match is ready for the stakes."
            }
            is PvpLobbyOutcome.Waiting -> {
                report = outcome.report
                note = if (outcome.report.state == "active") {
                    "Both wallets are bound."
                } else {
                    "Waiting for the other wallet."
                }
            }
            is PvpLobbyOutcome.Refused -> note = outcome.message
            PvpLobbyOutcome.WalletLocked -> note = "Unlock your wallet to play a person."
            is PvpLobbyOutcome.Unavailable -> note = outcome.message
        }
    }

    // The waiting pane is a read, not a promise: the service decides when the second signature landed.
    LaunchedEffect(code) {
        val waiting = code ?: return@LaunchedEffect
        while (true) {
            when (val outcome = flow.status(waiting)) {
                is PvpLobbyOutcome.Waiting -> {
                    report = outcome.report
                    if (outcome.report.state == "active") return@LaunchedEffect
                }
                is PvpLobbyOutcome.Refused -> {
                    note = outcome.message
                    return@LaunchedEffect
                }
                is PvpLobbyOutcome.Unavailable -> Unit
                else -> return@LaunchedEffect
            }
            delay(3_000)
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
            TextButton(onClick = onBack) { Text("Back") }
            Spacer(Modifier.fillMaxWidth(0.02f))
            Text("Play a person", style = MaterialTheme.typography.titleMedium)
        }
        Text(
            "Both wallets sign one declaration, so one of you shares an address and the other answers with a code.",
            style = MaterialTheme.typography.bodySmall,
        )

        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = { hosting = true; note = null }, enabled = !busy) {
                Text(if (hosting) "• Host" else "Host")
            }
            OutlinedButton(onClick = { hosting = false; note = null }, enabled = !busy) {
                Text(if (!hosting) "• Join" else "Join")
            }
        }

        if (hosting) {
            Text("Your address", style = MaterialTheme.typography.labelLarge)
            Text(myAddress ?: "Unlock your wallet to see it.", style = MaterialTheme.typography.bodySmall)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = { myAddress?.let { clipboard.setText(AnnotatedString(it)) } },
                    enabled = myAddress != null,
                ) { Text("Copy address") }
            }
            Spacer(Modifier.height(4.dp))
            OutlinedTextField(
                value = codeTyped,
                onValueChange = { typed -> codeTyped = typo(typed) },
                label = { Text("Code from your opponent") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None),
                modifier = Modifier.fillMaxWidth(),
            )
            Button(
                onClick = {
                    busy = true
                    scope.launch {
                        say(flow.join(codeTyped))
                        busy = false
                    }
                },
                enabled = !busy && MatchCode.normalize(codeTyped) != null,
            ) { Text("Accept the match") }
        } else {
            OutlinedTextField(
                value = hostAddress,
                onValueChange = { hostAddress = it.trim() },
                label = { Text("Opponent's wallet address") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Button(
                onClick = {
                    busy = true
                    scope.launch {
                        say(flow.create(hostAddress))
                        busy = false
                    }
                },
                enabled = !busy && hostAddress.length == 64,
            ) { Text("Create the match") }
        }

        code?.let { created ->
            Spacer(Modifier.height(4.dp))
            Text("Match code", style = MaterialTheme.typography.labelLarge)
            Text(MatchCode.format(created), style = MaterialTheme.typography.headlineSmall)
            OutlinedButton(onClick = { clipboard.setText(AnnotatedString(created)) }) {
                Text("Copy code")
            }
        }

        report?.let { match ->
            Spacer(Modifier.height(4.dp))
            Text("Match ${MatchCode.format(match.matchId)}", style = MaterialTheme.typography.bodySmall)
            Text(
                when (match.state) {
                    "active" -> "Both wallets bound: the match is active."
                    "settled" -> "This match already has a result."
                    else -> "Waiting for the other wallet to accept."
                },
                style = MaterialTheme.typography.bodyMedium,
            )
            Text(
                "Stakes: white ${match.whiteStake ?: "not held"}, black ${match.blackStake ?: "not held"}",
                style = MaterialTheme.typography.bodySmall,
            )
            if (!match.bothStakesHeld) {
                Text(
                    "A game starts only when both stakes are held. Staking comes next.",
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }

        note?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
    }
}

/**
 * What the field keeps as a person types: digits and hex letters, plus the separators they add. It is deliberately
 * not the normalised code — a field that rewrites itself mid-typing loses the caret — and the button is enabled on
 * `MatchCode.normalize`, which is the only check that matters.
 */
private fun typo(input: String): String =
    input.filter { it.isLetterOrDigit() || it == ' ' || it == '-' }.lowercase().take(19)
