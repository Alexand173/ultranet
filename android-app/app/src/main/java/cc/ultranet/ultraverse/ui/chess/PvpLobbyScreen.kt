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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.data.MatchCode
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.wallet.WalletController
import java.util.Locale
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import androidx.compose.ui.platform.testTag

/**
 * The PvP lobby, in the order the protocol forced: address first, code second.
 *
 * A declaration is signed over **both** wallets, so the player who declares must already know the opponent's
 * address. Whoever wants to be found shows an address; the other declares the match and answers with a code; the
 * first enters the code and accepts. Two panes, two messages, and nothing shown as ready until the service says so.
 *
 * Three rules this screen follows, because getting any of them wrong makes it lie:
 *
 * * **The service is the only source of state.** A match is `active` because `GET /matches/…` says `active`, not
 *   because this phone remembers signing.
 * * **Once bound, the form is gone.** An active match is a finished handshake, so the panes and their buttons are
 *   replaced by the match itself. There is no second declaration from this screen while one is standing.
 * * **A refusal belongs where it happened.** Each pane carries its own error, next to the button that caused it,
 *   so a rejected code is never a line below the fold.
 *
 * Staking is the next step and is not on this screen: a match is `active` here, and nothing starts a game until
 * both sides' stakes are `held` — which the service answers for.
 */
@Composable
internal fun PvpLobbyScreen(
    controller: WalletController,
    gamesApi: UltraNetGamesApi = remember { UltraNetGamesApi() },
    onBack: () -> Unit = {},
    /**
     * The code this phone issued, for the host app to share. It is a callback rather than a read of the screen
     * because the code only exists inside this composable's state, and a caller that needs to send it — a share
     * sheet, a test — should not have to scrape it back out of the tree.
     */
    onCodeIssued: (String) -> Unit = {},
    /** Open the board for a match the service reports as `playing`, with the colour this wallet plays. */
    onOpenBoard: (PvpBoardTarget) -> Unit = {},
    /**
     * The match this lobby was last looking at, so returning from the board resumes it instead of forgetting it.
     *
     * Without this the lobby was a screen with no memory: Back from the board showed the empty panes, and the code a
     * player had just been given was gone. It is the code and not the report because the service is the state — the
     * lobby re-reads it on entry.
     */
    resuming: String? = null,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboardManager.current
    val myAddress = controller.state.storedWallet?.address

    val flow = remember(controller, gamesApi) {
        PvpLobbyFlow(
            address = { controller.state.storedWallet?.address },
            sign = { preimage -> controller.signGameMessage(preimage) },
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
                    mode = declaration.mode,
                )
            },
            read = { gameId, matchId -> gamesApi.registeredMatch(gameId, matchId) },
        )
    }

    // The staking half. Its clock and its fee come from the node, so the terms callback is the only place this
    // screen touches anything but its own state.
    val boardFlow = remember(controller, gamesApi) {
        PvpBoardFlow(
            wallet = PvpWallet.of(controller),
            read = { gameId, match -> gamesApi.matchMoves(gameId, match) },
            startRequest = { gameId, match, chain, nonce, timestamp, publicKey, signature ->
                gamesApi.startMatch(gameId, match, chain, nonce, timestamp, publicKey, signature)
            },
            moveRequest = { gameId, match, chain, ply, move, nonce, timestamp, publicKey, signature ->
                gamesApi.submitMove(gameId, match, chain, ply, move, nonce, timestamp, publicKey, signature)
            },
        )
    }

    val stakeFlow = remember(controller, gamesApi) {
        PvpStakeFlow(
            address = { controller.state.storedWallet?.address },
            read = { gameId, matchId -> gamesApi.registeredMatch(gameId, matchId) },
            terms = { _, payee -> controller.stakeTerms(payee) },
            sign = { request -> controller.signMatchStake(request) },
            declare = { gameId, matchId, body -> gamesApi.declareStake(gameId, matchId, body) },
        )
    }

    // Which side of the handshake this phone is on. The protocol has no third role.
    var hosting by remember { mutableStateOf(true) }
    var hostAddress by remember { mutableStateOf("") }
    // The ruleset a new match is declared under. Chosen once, by the player who declares it, and then read from the
    // row: it is signed before the first move, so nothing after that signature may change it.
    var mode by remember { mutableStateOf(ChessMode.Classic) }
    var codeTyped by remember { mutableStateOf("") }
    var code by remember { mutableStateOf<String?>(MatchCode.normalize(resuming.orEmpty())) }
    var report by remember { mutableStateOf<UltraNetGamesApi.MatchReport?>(null) }
    var busy by remember { mutableStateOf(false) }
    // One error per pane, so a refusal sits beside the action that earned it.
    var hostError by remember { mutableStateOf<String?>(null) }
    var guestError by remember { mutableStateOf<String?>(null) }
    var copied by remember { mutableStateOf<String?>(null) }
    var staking by remember { mutableStateOf(false) }
    var stakeError by remember { mutableStateOf<String?>(null) }
    var starting by remember { mutableStateOf(false) }
    var startError by remember { mutableStateOf<String?>(null) }

    // `playing` is a match that has begun: it is bound, and it is no longer something to stake at.
    val bound = report?.state in setOf("active", "playing", "settled")

    fun sayGuest(outcome: PvpLobbyOutcome) {
        when (outcome) {
            is PvpLobbyOutcome.Created -> {
                code = outcome.code
                report = outcome.report
                guestError = null
                onCodeIssued(outcome.code)
            }
            is PvpLobbyOutcome.Refused -> guestError = outcome.message
            PvpLobbyOutcome.WalletLocked -> guestError = "Unlock your wallet to play a person."
            is PvpLobbyOutcome.Unavailable -> guestError = outcome.message
            else -> guestError = "The service answered something this screen cannot read."
        }
    }

    fun sayHost(outcome: PvpLobbyOutcome) {
        when (outcome) {
            is PvpLobbyOutcome.Joined -> {
                report = outcome.report
                hostError = null
            }
            is PvpLobbyOutcome.Waiting -> {
                report = outcome.report
                hostError = null
            }
            // A host cannot create a match, so a code is not something this pane can produce.
            is PvpLobbyOutcome.Created -> hostError = null
            is PvpLobbyOutcome.Refused -> hostError = outcome.message
            PvpLobbyOutcome.WalletLocked -> hostError = "Unlock your wallet to play a person."
            is PvpLobbyOutcome.Unavailable -> hostError = outcome.message
        }
    }

    /** One stake. Every answer here is the service's, and a refusal is shown beside the button that earned it. */
    fun sayStake(outcome: PvpStakeOutcome) {
        when (outcome) {
            is PvpStakeOutcome.Held -> {
                report = outcome.report
                stakeError = null
            }
            is PvpStakeOutcome.Waiting -> {
                report = outcome.report
                stakeError = null
            }
            is PvpStakeOutcome.Refused -> stakeError = outcome.message
            PvpStakeOutcome.WalletLocked -> stakeError = "Unlock your wallet to stake."
            is PvpStakeOutcome.Unavailable -> stakeError = outcome.message
        }
    }

    // While the card is open and the stakes are not both in, the service is read rather than remembered: the other
    // side's stake can land at any moment, and only the service knows when.
    LaunchedEffect(report?.matchId, report?.state, report?.bothStakesHeld) {
        val standing = report ?: return@LaunchedEffect
        if (standing.state != "active" || standing.bothStakesHeld) return@LaunchedEffect
        while (true) {
            when (val outcome = stakeFlow.status(standing.matchId)) {
                is PvpStakeOutcome.Waiting -> {
                    report = outcome.report
                    if (outcome.report.bothStakesHeld || outcome.report.state != "active") {
                        return@LaunchedEffect
                    }
                }
                is PvpStakeOutcome.Refused, is PvpStakeOutcome.Unavailable -> Unit
                else -> return@LaunchedEffect
            }
            delay(3_000)
        }
    }

    // The waiting pane is a read, not a promise: the service decides when the second signature landed.
    LaunchedEffect(code) {
        val waiting = code ?: return@LaunchedEffect
        while (true) {
            when (val outcome = flow.status(waiting)) {
                is PvpLobbyOutcome.Waiting -> {
                    report = outcome.report
                    // `playing` and `settled` no longer move on their own: only the board changes a game in progress.
                    if (outcome.report.state != "pending") {
                        return@LaunchedEffect
                    }
                }
                is PvpLobbyOutcome.Refused -> {
                    guestError = outcome.message
                    return@LaunchedEffect
                }
                is PvpLobbyOutcome.Unavailable -> Unit
                else -> return@LaunchedEffect
            }
            delay(3_000)
        }
    }

    fun copy(value: String, tag: String) {
        clipboard.setText(AnnotatedString(value))
        copied = tag
    }

    // "Copied" is a claim, and a claim that never expires is a lie the second time it is read.
    LaunchedEffect(copied) {
        if (copied == null) return@LaunchedEffect
        delay(2_000)
        copied = null
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onBack) { Text("Back") }
            Spacer(Modifier.width(8.dp))
            Text(
                text = "Play a person",
                color = UltraVerseColors.ink,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }

        if (!bound) {
            Text(
                text = if (hosting) {
                    "Share your address. Your opponent declares the match and sends you a code."
                } else {
                    "Enter your opponent's address. You declare the match and send the code back."
                },
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
                lineHeight = 16.sp,
            )
            PaneToggle(
                hosting = hosting,
                enabled = !busy,
                onHosting = {
                    hosting = true
                    guestError = null
                },
                onJoining = {
                    hosting = false
                    hostError = null
                },
            )
        }

        if (!bound && hosting) {
            HostPane(
                myAddress = myAddress,
                codeTyped = codeTyped,
                busy = busy,
                error = hostError,
                copiedAddress = copied == "address",
                onAddressCopy = { myAddress?.let { copy(it, "address") } },
                onCodeChange = { typed -> codeTyped = typo(typed) },
                onAccept = {
                    busy = true
                    scope.launch {
                        sayHost(flow.join(codeTyped))
                        busy = false
                    }
                },
            )
        }

        if (!bound && !hosting) {
            JoinPane(
                hostAddress = hostAddress,
                busy = busy,
                error = guestError,
                onAddressChange = { typed ->
                    hostAddress = typed.trim()
                    guestError = null
                },
                mode = mode,
                onMode = { mode = it },
                onCreate = {
                    busy = true
                    scope.launch {
                        sayGuest(flow.create(hostAddress, mode))
                        busy = false
                    }
                },
            )
        }

        code?.let { created ->
            CodeBlock(
                code = created,
                copied = copied == "code",
                onCopy = { copy(created, "code") },
            )
        }

        report?.let { match ->
            MatchCard(
                match = match,
                myAddress = myAddress,
                onCopy = { value -> copy(value, "match") },
            )
        }

        // A match is `active` but not playable until both stakes are held, so the stake is the next thing on the
        // card — and it is the service's answer that moves it, never this phone's signature. A `playing` match keeps
        // the same card: it still shows the two stakes that are in, and it is where the game is entered from.
        report?.takeIf { it.state == "active" || it.state == "playing" }?.let { match ->
            StakeSection(
                match = match,
                myAddress = myAddress,
                busy = staking,
                error = stakeError,
                starting = starting,
                startError = startError,
                onStake = {
                    staking = true
                    stakeError = null
                    scope.launch {
                        sayStake(stakeFlow.stake(match.matchId))
                        staking = false
                    }
                },
                onStart = {
                    starting = true
                    startError = null
                    scope.launch {
                        when (val answer = boardFlow.begin(match.matchId)) {
                            is PvpBoardOutcome.Playing -> {
                                PvpBoardTarget.of(match, myAddress)?.let(onOpenBoard)
                            }
                            is PvpBoardOutcome.Refused -> startError = answer.message
                            PvpBoardOutcome.WalletLocked -> startError = "Unlock your wallet to begin."
                            is PvpBoardOutcome.Unavailable -> startError = answer.message
                        }
                        starting = false
                    }
                },
                onOpenBoard = { PvpBoardTarget.of(match, myAddress)?.let(onOpenBoard) },
            )
        }
    }
}

/**
 * The two roles, said out loud. A bullet in front of the chosen word is invisible to a screen reader, so the
 * choice is carried by [selected] and [Role.Tab] as well as by the filled button.
 */
@Composable
private fun PaneToggle(
    hosting: Boolean,
    enabled: Boolean,
    onHosting: () -> Unit,
    onJoining: () -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        PaneButton("Host", hosting, enabled, onHosting, "pvp-pane-host")
        PaneButton("Join", !hosting, enabled, onJoining, "pvp-pane-join")
    }
}

@Composable
private fun PaneButton(
    label: String,
    chosen: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
    tag: String,
) {
    val modifier = Modifier
        .height(40.dp)
        .semantics {
            selected = chosen
            role = Role.Tab
        }
        .testTag(tag)
    if (chosen) {
        Button(onClick = onClick, enabled = enabled, modifier = modifier, shape = RoundedCornerShape(10.dp)) {
            Text(label, fontSize = 12.sp)
        }
    } else {
        OutlinedButton(onClick = onClick, enabled = enabled, modifier = modifier, shape = RoundedCornerShape(10.dp)) {
            Text(label, fontSize = 12.sp)
        }
    }
}

/** The side that was found: its address, and the code the opponent sent back. */
@Composable
private fun HostPane(
    myAddress: String?,
    codeTyped: String,
    busy: Boolean,
    error: String?,
    copiedAddress: Boolean,
    onAddressCopy: () -> Unit,
    onCodeChange: (String) -> Unit,
    onAccept: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SectionLabel("Your address")
        if (myAddress == null) {
            Text(
                text = "Unlock your wallet to see it.",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
            )
        } else {
            AddressValue(myAddress)
            Row(verticalAlignment = Alignment.CenterVertically) {
                OutlinedButton(
                    onClick = onAddressCopy,
                    modifier = Modifier.height(38.dp).testTag("pvp-copy-address"),
                    shape = RoundedCornerShape(10.dp),
                ) { Text(if (copiedAddress) "Copied" else "Copy address", fontSize = 12.sp) }
            }
        }

        Spacer(Modifier.height(2.dp))
        SectionLabel("Code from your opponent")
        OutlinedTextField(
            value = codeTyped,
            onValueChange = onCodeChange,
            placeholder = { Text("#### #### #### ####", fontSize = 13.sp, fontFamily = FontFamily.Monospace) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None),
            modifier = Modifier.fillMaxWidth().testTag("pvp-code-field"),
        )
        Button(
            onClick = onAccept,
            enabled = !busy && MatchCode.normalize(codeTyped) != null,
            modifier = Modifier.fillMaxWidth().height(46.dp).testTag("pvp-accept"),
            shape = RoundedCornerShape(12.dp),
        ) { Text("Accept the match", fontSize = 13.sp) }
        if (error != null) Refusal(error, "pvp-host-error")
    }
}

/** The side that declares: the opponent's address in, the code out. */
@Composable
private fun JoinPane(
    hostAddress: String,
    busy: Boolean,
    error: String?,
    onAddressChange: (String) -> Unit,
    onCreate: () -> Unit,
    mode: ChessMode = ChessMode.Classic,
    onMode: (ChessMode) -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SectionLabel("Opponent's wallet address")
        OutlinedTextField(
            value = hostAddress,
            onValueChange = onAddressChange,
            placeholder = { Text("64 hexadecimal characters", fontSize = 12.sp) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None),
            modifier = Modifier.fillMaxWidth().testTag("pvp-address-field"),
        )
        Text(
            text = "${hostAddress.length} of 64",
            color = if (hostAddress.length == 64) UltraVerseColors.supported else UltraVerseColors.dim,
            fontSize = 11.sp,
            fontFamily = FontFamily.Monospace,
        )
        SectionLabel("Ruleset")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (option in listOf(ChessMode.Classic, ChessMode.AntiChess)) {
                if (option == mode) {
                    Button(
                        onClick = { onMode(option) },
                        enabled = !busy,
                        modifier = Modifier.weight(1f).height(40.dp).testTag("pvp-mode-${option.wire}"),
                        shape = RoundedCornerShape(10.dp),
                    ) { Text(option.label, fontSize = 12.sp) }
                } else {
                    OutlinedButton(
                        onClick = { onMode(option) },
                        enabled = !busy,
                        modifier = Modifier.weight(1f).height(40.dp).testTag("pvp-mode-${option.wire}"),
                        shape = RoundedCornerShape(10.dp),
                    ) { Text(option.label, fontSize = 12.sp) }
                }
            }
        }
        Text(
            text = if (mode == ChessMode.AntiChess) {
                "Capture is compulsory, there is no check, and you win by losing every piece. The ruleset is signed " +
                    "with the match, so it cannot change after the first move."
            } else {
                "Checkmate wins. The ruleset is signed with the match, so it cannot change after the first move."
            },
            color = UltraVerseColors.dim,
            fontSize = 11.sp,
            lineHeight = 16.sp,
        )
        Button(
            onClick = onCreate,
            enabled = !busy && hostAddress.length == 64,
            modifier = Modifier.fillMaxWidth().height(46.dp).testTag("pvp-create"),
            shape = RoundedCornerShape(12.dp),
        ) { Text("Create the match", fontSize = 13.sp) }
        if (error != null) Refusal(error, "pvp-guest-error")
    }
}

/** The code this phone issued: grouped so it can be read aloud, and copyable as one string. */
@Composable
private fun CodeBlock(code: String, copied: Boolean, onCopy: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(12.dp))
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        SectionLabel("Match code")
        SelectionContainer {
            Text(
                text = MatchCode.format(code),
                color = UltraVerseColors.ink,
                fontSize = 20.sp,
                fontFamily = FontFamily.Monospace,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.testTag("pvp-code"),
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            OutlinedButton(
                onClick = onCopy,
                modifier = Modifier.height(38.dp).testTag("pvp-copy-code"),
                shape = RoundedCornerShape(10.dp),
            ) { Text(if (copied) "Copied" else "Copy code", fontSize = 12.sp) }
            Spacer(Modifier.width(10.dp))
            Text(
                text = "Send it to your opponent.",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
            )
        }
    }
}

/**
 * The handshake, once it is standing. This replaces the panes: there is nothing left to type.
 *
 * Every line here is the service's answer — the two wallets, the state, and each side's stake in words a player
 * uses. `held` is a service word and does not appear on screen.
 */
@Composable
private fun MatchCard(
    match: UltraNetGamesApi.MatchReport,
    myAddress: String?,
    onCopy: (String) -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(12.dp))
            .padding(horizontal = 14.dp, vertical = 12.dp)
            .testTag("pvp-match"),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .background(
                        if (match.state == "active") UltraVerseColors.supported else UltraVerseColors.gold,
                        CircleShape,
                    ),
            )
            Spacer(Modifier.width(8.dp))
            Text(
                text = when (match.state) {
                    "playing" -> "Game in progress"
                    "active" -> "Both wallets bound"
                    "settled" -> "This match has a result"
                    else -> "Waiting for the other wallet"
                },
                color = UltraVerseColors.ink,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f).testTag("pvp-match-state"),
            )
            Text(
                text = MatchCode.format(match.matchId),
                color = UltraVerseColors.dim,
                fontSize = 10.sp,
                fontFamily = FontFamily.Monospace,
            )
        }

        if (match.state == "active") {
            Text(
                text = "The match is active. Staking comes next.",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
            )
        }

        Spacer(Modifier.height(2.dp))
        ParticipantLine("White", match.white, myAddress, onCopy)
        ParticipantLine("Black", match.black, myAddress, onCopy)

    }
}

@Composable
private fun ParticipantLine(side: String, address: String, myAddress: String?, onCopy: (String) -> Unit) {
    if (address.isEmpty()) return
    val mine = address == myAddress
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = if (mine) "$side · you" else side,
                color = if (mine) UltraVerseColors.cyan else UltraVerseColors.dim,
                fontSize = 10.sp,
                fontWeight = FontWeight.SemiBold,
            )
            Spacer(Modifier.weight(1f))
            TextButton(onClick = { onCopy(address) }, modifier = Modifier.height(28.dp)) {
                Text("Copy", fontSize = 11.sp)
            }
        }
        SelectionContainer {
            Text(
                text = groupAddress(address),
                color = UltraVerseColors.muted,
                fontSize = 10.sp,
                fontFamily = FontFamily.Monospace,
            )
        }
    }
}

/** The address as a person reads it: eight groups of eight, monospace, and selectable without the copy button. */
@Composable
private fun AddressValue(address: String) {
    SelectionContainer {
        Text(
            text = groupAddress(address),
            color = UltraVerseColors.muted,
            fontSize = 11.sp,
            lineHeight = 17.sp,
            fontFamily = FontFamily.Monospace,
            modifier = Modifier.fillMaxWidth().testTag("pvp-address"),
        )
    }
}

/**
 * Each side puts up the same stake before anybody plays, so a card with one stake is a blocked match, not a
 * half-agreement. Three states, and no fourth: not staked, this side held, both held.
 *
 * There is deliberately **no Start button**. The playable board and the transition into it are C2.3; a button here
 * would either do nothing or, worse, change the screen locally and let a player believe a game had begun when the
 * service had said nothing.
 */
@Composable
private fun StakeSection(
    match: UltraNetGamesApi.MatchReport,
    myAddress: String?,
    busy: Boolean,
    error: String?,
    starting: Boolean = false,
    startError: String? = null,
    onStake: () -> Unit,
    onStart: () -> Unit = {},
    onOpenBoard: () -> Unit = {},
) {
    val mine = when (myAddress) {
        match.white -> match.whiteStake
        match.black -> match.blackStake
        else -> null
    }
    val opponent = if (myAddress == match.white) match.black else match.white
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(12.dp))
            .padding(horizontal = 14.dp, vertical = 12.dp)
            .testTag("pvp-stake-section"),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .background(
                        if (match.bothStakesHeld) UltraVerseColors.supported else UltraVerseColors.gold,
                        CircleShape,
                    ),
            )
            Spacer(Modifier.width(8.dp))
            Text(
                text = when {
                    match.bothStakesHeld -> "Both stakes confirmed"
                    mine == "held" -> "Your stake is held"
                    else -> "Your stake is not up yet"
                },
                color = UltraVerseColors.ink,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f).testTag("pvp-stake-state"),
            )
            Text(
                text = stakeAmount(),
                color = UltraVerseColors.dim,
                fontSize = 10.sp,
                fontFamily = FontFamily.Monospace,
                modifier = Modifier.testTag("pvp-stake-amount"),
            )
        }

        when {
            match.bothStakesHeld -> {
                Text(
                    text = if (match.state == "playing") "Game in progress" else "Ready to play",
                    color = UltraVerseColors.supported,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.testTag("pvp-ready"),
                )
                Text(
                    text = if (match.state == "playing") {
                        "Both stakes are in and the game has begun."
                    } else {
                        "Both stakes are in. Starting the game opens the board; the money moves when the game ends."
                    },
                    color = UltraVerseColors.dim,
                    fontSize = 11.sp,
                    lineHeight = 16.sp,
                )
                // One button, and which one depends on the service: `Start` only while the match is still `active`,
                // the board itself once it is `playing`. Neither is ever enabled by a local flag.
                if (match.state == "playing") {
                    Button(
                        onClick = onOpenBoard,
                        modifier = Modifier.fillMaxWidth().height(44.dp).testTag("pvp-open-board"),
                        shape = RoundedCornerShape(12.dp),
                    ) { Text("Open the board", fontSize = 13.sp) }
                } else if (match.state == "active") {
                    Button(
                        onClick = onStart,
                        enabled = !starting,
                        modifier = Modifier.fillMaxWidth().height(44.dp).testTag("pvp-start-game"),
                        shape = RoundedCornerShape(12.dp),
                    ) { Text(if (starting) "Starting…" else "Start the game", fontSize = 13.sp) }
                }
                startError?.let { Refusal(it, "pvp-start-error") }
            }
            mine == "held" -> Text(
                text = "Waiting for ${shortAddress(opponent)} to stake.",
                color = UltraVerseColors.dim,
                fontSize = 11.sp,
                lineHeight = 16.sp,
            )
            else -> {
                Text(
                    text = "You pay ${groupAddress(opponent)} if you lose.",
                    color = UltraVerseColors.muted,
                    fontSize = 10.sp,
                    lineHeight = 15.sp,
                    fontFamily = FontFamily.Monospace,
                )
                Button(
                    onClick = onStake,
                    enabled = !busy && myAddress != null,
                    modifier = Modifier.fillMaxWidth().height(44.dp).testTag("pvp-sign-stake"),
                    shape = RoundedCornerShape(12.dp),
                ) {
                    Text(
                        text = when {
                            busy -> "Signing…"
                            error != null -> "Try again"
                            else -> "Sign the stake"
                        },
                        fontSize = 13.sp,
                    )
                }
                Text(
                    text = "Signing now means your wallet pays if you lose. Nothing is sent until the game ends.",
                    color = UltraVerseColors.dim,
                    fontSize = 10.sp,
                    lineHeight = 14.sp,
                )
            }
        }
        if (error != null) Refusal(error, "pvp-stake-error")
    }
}

/** The stake as both a number of base units and the unit a player thinks in. */
private fun stakeAmount(): String =
    "${GameEventSigner.STAKE_UNITS} base units = " +
        String.format(Locale.US, "%.6f", GameEventSigner.STAKE_UNITS / 1_000_000.0) + " ULTRA"

/** An address, short enough to fit on one line when it is only naming who is being waited on. */
private fun shortAddress(address: String): String =
    if (address.length == 64) "${address.take(8)}…${address.takeLast(4)}" else address

@Composable
private fun SectionLabel(text: String) {
    Text(
        text = text,
        color = UltraVerseColors.dim,
        fontSize = 11.sp,
        fontWeight = FontWeight.SemiBold,
    )
}

/** A refusal, where it happened. */
@Composable
private fun Refusal(message: String, tag: String) {
    Text(
        text = message,
        color = UltraVerseColors.unavailableStrong,
        fontSize = 11.sp,
        lineHeight = 16.sp,
        modifier = Modifier.fillMaxWidth().testTag(tag),
    )
}

/** The address, in groups of eight, so it can be read, compared and pasted. */
internal fun groupAddress(address: String): String = address.chunked(8).joinToString(" ")

/**
 * What the field keeps as a person types: digits and hex letters, plus the separators they add. It is deliberately
 * not the normalised code — a field that rewrites itself mid-typing loses the caret — and the button is enabled on
 * `MatchCode.normalize`, which is the only check that matters.
 */
private fun typo(input: String): String =
    input.filter { it.isLetterOrDigit() || it == ' ' || it == '-' }.lowercase().take(19)
