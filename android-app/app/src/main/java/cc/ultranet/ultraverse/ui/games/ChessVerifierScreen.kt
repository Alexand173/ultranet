package cc.ultranet.ultraverse.ui.games

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Gavel
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.tool.ToolFact
import cc.ultranet.ultraverse.ui.tool.ToolInlineMessage
import cc.ultranet.ultraverse.ui.tool.ToolPrimaryAction
import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
import cc.ultranet.ultraverse.ui.tool.ToolStatusPill
import cc.ultranet.ultraverse.ui.tool.ToolStatusTone
import cc.ultranet.ultraverse.ui.tool.ToolTopBar
import cc.ultranet.ultraverse.wallet.NativeDilithium
import cc.ultranet.ultraverse.wallet.WalletController
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * The chess referee submission, signed on this phone and filed only when its owner says so.
 *
 * The screen exists because the digest cannot be signed anywhere else: the key that owns AppChain #3 lives in this
 * phone's wallet and never leaves it. So the phone reproduces the exact bytes the service verifies — the package is
 * shipped inside the app and re-checked against itself first — shows them, takes one signature, and then asks a
 * second, separate question about handing them over.
 *
 * Three things on this screen are deliberately explicit:
 *
 * * **The digest, the nonce and the time are shown before the key is used.** A signature over 32 bytes nobody looked
 *   at is not a review, and the service will not tell the difference afterwards.
 * * **The owner check is shown as a mismatch, not hidden.** The registry accepts a submission only from the chain's
 *   current owner; a phone holding another wallet is told so before it offers a signature.
 * * **The signature is not the approval.** Filing a verifier and approving one are two different people: the owner
 *   signs, an operator with the games token approves, and only the approval makes chess pay. The screen says that in
 *   the words it uses after a successful submission, so nobody reads `201` as "chess now pays".
 */
@Composable
internal fun ChessVerifierScreen(
    controller: WalletController,
    gamesApi: UltraNetGamesApi,
    onBack: () -> Unit,
    onOpenWallet: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    // The hash the service uses: native SHA3-256, the same primitive the signature is made over.
    val sha3: (ByteArray) -> ByteArray = remember { { input -> NativeDilithium.sha3_256(input) } }

    var referee by remember { mutableStateOf<RefereePackage?>(null) }
    var prepared by remember { mutableStateOf<VerifierRequest?>(null) }
    var signed by remember { mutableStateOf<SignOutcome.Signed?>(null) }
    var outcome by remember { mutableStateOf<SubmitOutcome?>(null) }
    var note by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var confirming by remember { mutableStateOf<VerifierAction?>(null) }
    var clock by remember { mutableStateOf(System.currentTimeMillis() / 1000L) }

    val flow = remember(controller) {
        ChessVerifierFlow(
            walletAddress = { controller.state.storedWallet?.address },
            publicKeyHex = { controller.state.storedWallet?.publicKeyHex },
            signDigest = { digest -> controller.signDigest(digest) },
            submitRequest = { body -> gamesApi.submitVerifier(body) },
            nowSeconds = { System.currentTimeMillis() / 1000L },
            // 16 bytes of lowercase hex, the shape `catalog::check_nonce` accepts.
            newNonce = { cc.ultranet.ultraverse.wallet.AdminProofSigner.freshNonce() },
            sha3 = sha3,
            verify = { publicKey, message, signature -> NativeDilithium.verify(publicKey, message, signature) },
        )
    }

    // Read the package once, off the main thread: it is 24 vectors and its own integrity check.
    LaunchedEffect(Unit) {
        referee = withContext(Dispatchers.IO) { readRefereePackage(context.assets, sha3) }
    }

    // Prepare as soon as there is something to prepare, so the digest on screen is one this phone is ready to sign
    // rather than one it builds at the moment of the tap (which would leave the person nothing to have reviewed).
    LaunchedEffect(referee) {
        val loaded = referee as? RefereePackage.Loaded ?: return@LaunchedEffect
        when (val answer = flow.prepare(loaded.submission)) {
            is PrepareOutcome.Ready -> {
                prepared = answer.request
                signed = null
                outcome = null
                note = null
            }
            is PrepareOutcome.Refused -> {
                prepared = null
                note = answer.message
            }
        }
    }

    // The window the service will judge the timestamp against, counted down rather than discovered on a 401.
    LaunchedEffect(prepared, signed) {
        if (prepared == null || signed != null) return@LaunchedEffect
        while (true) {
            clock = System.currentTimeMillis() / 1000L
            delay(1_000)
        }
    }

    val secondsLeft = prepared?.let { VERIFIER_PROOF_WINDOW_SECONDS - (clock - it.timestamp) }

    fun prepareAgain() {
        val loaded = referee as? RefereePackage.Loaded ?: return
        scope.launch {
            busy = true
            when (val answer = flow.prepare(loaded.submission)) {
                is PrepareOutcome.Ready -> {
                    prepared = answer.request
                    signed = null
                    outcome = null
                    note = null
                }
                is PrepareOutcome.Refused -> note = answer.message
            }
            busy = false
        }
    }

    fun sign() {
        val request = prepared ?: return
        scope.launch {
            busy = true
            when (val answer = flow.sign(request)) {
                is SignOutcome.Signed -> {
                    signed = answer
                    outcome = null
                    note = null
                    controller.recordInteraction()
                }
                is SignOutcome.NothingSigned -> {
                    signed = null
                    note = answer.message
                }
            }
            busy = false
        }
    }

    fun submit() {
        val attempt = signed ?: return
        scope.launch {
            busy = true
            outcome = flow.submit(attempt)
            busy = false
        }
    }

    ChessVerifierBody(
        packageState = referee,
        prepared = prepared,
        signed = signed,
        outcome = outcome,
        note = note,
        walletAddress = controller.state.storedWallet?.address,
        walletUnlocked = controller.state.unlocked,
        busy = busy,
        secondsLeft = secondsLeft,
        expired = prepared != null && signed == null && secondsLeft != null && secondsLeft <= 0,
        onSign = { confirming = VerifierAction.Sign },
        onSubmit = { confirming = VerifierAction.Submit },
        onRefresh = { prepareAgain() },
        onOpenWallet = onOpenWallet,
        onBack = onBack,
        modifier = modifier,
    )

    when (confirming) {
        // Signing is one decision. It is described as signing and nothing else, because it sends nothing.
        VerifierAction.Sign -> ConfirmDialog(
            title = "Sign the referee submission?",
            body = "The wallet signs the 32-byte digest shown above. That digest covers the module hash, the limits, " +
                "the ${(prepared?.submission?.vectors?.size ?: 0)} test vectors and a nonce that expires in " +
                "$VERIFIER_PROOF_WINDOW_SECONDS seconds. Nothing is sent to the service by this step.",
            confirmLabel = "Sign",
            testTag = "verifier-sign-confirm",
            onConfirm = {
                confirming = null
                sign()
            },
            onDismiss = { confirming = null },
        )
        // Filing is a different decision, taken after the signature exists and can be read.
        VerifierAction.Submit -> ConfirmDialog(
            title = "File this verifier with the service?",
            body = "The service files verifier version ${prepared?.submission?.version ?: 0} for chess under " +
                "${shortHex(CHESS_VERIFIER_GAME_ID)}. Filing is not approval: until an operator with the games " +
                "token approves this module and its vectors, chess stays record-only and pays nothing. A second " +
                "submission of the same version is refused, not repeated.",
            confirmLabel = "File it",
            testTag = "verifier-submit-confirm",
            onConfirm = {
                confirming = null
                submit()
            },
            onDismiss = { confirming = null },
        )
        null -> Unit
    }
}

private enum class VerifierAction { Sign, Submit }

/**
 * The screen without a wallet, a coroutine or a key — every state it can be in, reachable in a UI test.
 */
@Composable
internal fun ChessVerifierBody(
    packageState: RefereePackage?,
    prepared: VerifierRequest?,
    signed: SignOutcome.Signed?,
    outcome: SubmitOutcome?,
    note: String?,
    walletAddress: String?,
    walletUnlocked: Boolean,
    busy: Boolean,
    secondsLeft: Long?,
    expired: Boolean,
    onSign: () -> Unit,
    onSubmit: () -> Unit,
    onRefresh: () -> Unit,
    onOpenWallet: () -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val clipboard = LocalClipboardManager.current
    val submission = prepared?.submission ?: (packageState as? RefereePackage.Loaded)?.submission
    val isOwner = walletAddress != null && walletAddress == CHESS_CHAIN_OWNER

    Column(modifier = modifier.fillMaxSize().background(UltraVerseColors.background)) {
        ToolTopBar(
            title = "Chess referee",
            subtitle = "Verifier v${submission?.version ?: 2} · AppChain #$CHESS_VERIFIER_CHAIN_ID",
            onBack = onBack,
        )
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp),
        ) {
            when {
                packageState == null -> ToolInlineMessage(
                    text = "Reading the referee package this build ships…",
                    modifier = Modifier.testTag("verifier-loading"),
                )
                packageState is RefereePackage.Broken -> ToolInlineMessage(
                    text = packageState.reason,
                    isError = true,
                    title = "The referee package does not hold together",
                    modifier = Modifier.testTag("verifier-broken"),
                )
                else -> Unit
            }

            if (submission != null) {
                RefereeCard(submission)
                Spacer(Modifier.height(12.dp))
                SignerCard(walletAddress, isOwner, walletUnlocked, onOpenWallet)
                Spacer(Modifier.height(12.dp))
                DigestCard(
                    prepared = prepared,
                    secondsLeft = secondsLeft,
                    expired = expired,
                    onCopy = { clipboard.setText(AnnotatedString(it)) },
                )

                if (note != null) {
                    Spacer(Modifier.height(12.dp))
                    ToolInlineMessage(
                        text = note,
                        title = "Nothing was signed",
                        modifier = Modifier.testTag("verifier-note"),
                    )
                }

                Spacer(Modifier.height(14.dp))
                // One button at a time. The next step appears only when the previous one produced something.
                if (signed == null) {
                    ToolPrimaryAction(
                        label = if (expired) "Sign a fresh request" else "Sign the submission",
                        onClick = if (expired) onRefresh else onSign,
                        enabled = isOwner && walletUnlocked && prepared != null && !busy && !expired,
                        busy = busy,
                        icon = Icons.Outlined.Key,
                        modifier = Modifier.testTag("verifier-sign"),
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = when {
                            !walletUnlocked -> "Unlock the wallet: the signature is made with its key."
                            !isOwner -> "Only the owner of AppChain #$CHESS_VERIFIER_CHAIN_ID can sign this."
                            expired -> "The ${VERIFIER_PROOF_WINDOW_SECONDS}-second window closed. Sign a fresh request."
                            else -> "This signs the digest above. It does not send it."
                        },
                        color = UltraVerseColors.dim,
                        fontSize = 11.sp,
                        lineHeight = 16.sp,
                        modifier = Modifier.testTag("verifier-sign-note"),
                    )
                } else {
                    SignedCard(signed, onCopy = { clipboard.setText(AnnotatedString(it)) })
                    Spacer(Modifier.height(12.dp))
                    ToolPrimaryAction(
                        label = "File it with the service",
                        onClick = onSubmit,
                        enabled = outcome !is SubmitOutcome.Accepted && !busy,
                        busy = busy,
                        icon = Icons.Outlined.Gavel,
                        modifier = Modifier.testTag("verifier-submit"),
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = "Filing is not approval. An operator with the games token approves the module and " +
                            "runs its vectors; until then chess records results and pays nothing.",
                        color = UltraVerseColors.dim,
                        fontSize = 11.sp,
                        lineHeight = 16.sp,
                        modifier = Modifier.testTag("verifier-submit-note"),
                    )
                }

                if (outcome != null) {
                    Spacer(Modifier.height(12.dp))
                    OutcomeBlock(outcome, onCopy = { clipboard.setText(AnnotatedString(it)) })
                }
            }
            Spacer(Modifier.height(18.dp))
        }
    }
}

/** What the signature is over: the module, the limits, the vectors, and the two schemas it declares. */
@Composable
private fun RefereeCard(submission: RefereeSubmission) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(14.dp)
            .testTag("verifier-referee"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.Gavel, contentDescription = null, tint = UltraVerseColors.cyan)
            Spacer(Modifier.width(10.dp))
            Text("THE REFEREE", color = UltraVerseColors.cyan, fontSize = 11.sp, fontWeight = FontWeight.Bold)
        }
        Spacer(Modifier.height(8.dp))
        ToolFact(label = "Game", value = shortHex(submission.gameId))
        ToolFact(label = "Version", value = submission.version.toString())
        ToolFact(label = "Module", value = shortHex(submission.moduleHashHex))
        ToolFact(label = "Class", value = submission.verifierClass)
        ToolFact(label = "Reads", value = submission.inputSchema)
        ToolFact(label = "Answers", value = submission.outputSchema)
        ToolFact(
            label = "Limits",
            value = "${submission.fuel} fuel · ${submission.memoryPages} pages · " +
                "${submission.maxInputBytes} B in · ${submission.maxRunMs} ms",
        )
        ToolFact(label = "Vectors", value = submission.vectors.size.toString())
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            ToolStatusPill(
                text = "${submission.vectors.size} vectors re-checked",
                tone = ToolStatusTone.POSITIVE,
                modifier = Modifier.testTag("verifier-vectors-pill"),
            )
            Spacer(Modifier.width(8.dp))
            Text(
                text = "Every vector's bytes were hashed and matched against the package's own claims.",
                color = UltraVerseColors.muted,
                fontSize = 11.sp,
                lineHeight = 15.sp,
            )
        }
    }
}

/** Who is signing, and whether that wallet is the address the chain accepts. */
@Composable
private fun SignerCard(
    walletAddress: String?,
    isOwner: Boolean,
    walletUnlocked: Boolean,
    onOpenWallet: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(14.dp)
            .testTag("verifier-owner"),
    ) {
        ToolSectionLabel("SIGNER", color = UltraVerseColors.cyan)
        Spacer(Modifier.height(6.dp))
        ToolFact(label = "This wallet", value = walletAddress?.let { shortHex(it) } ?: "none")
        ToolFact(label = "Chain owner", value = shortHex(CHESS_CHAIN_OWNER))
        Spacer(Modifier.height(6.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            ToolStatusPill(
                text = when {
                    walletAddress == null -> "no wallet"
                    isOwner && walletUnlocked -> "owner, unlocked"
                    isOwner -> "owner, locked"
                    else -> "not the owner"
                },
                tone = when {
                    isOwner && walletUnlocked -> ToolStatusTone.POSITIVE
                    isOwner -> ToolStatusTone.NEUTRAL
                    else -> ToolStatusTone.NEGATIVE
                },
                modifier = Modifier.testTag("verifier-owner-pill"),
            )
            Spacer(Modifier.width(8.dp))
            if (!isOwner) {
                TextButton(onClick = onOpenWallet, modifier = Modifier.testTag("verifier-open-wallet")) {
                    Text("Open wallet", color = UltraVerseColors.cyan, fontSize = 12.sp)
                }
            }
        }
    }
}

/** The bytes the key signs. Shown in full: a digest reviewed by prefix is a digest not reviewed. */
@Composable
private fun DigestCard(
    prepared: VerifierRequest?,
    secondsLeft: Long?,
    expired: Boolean,
    onCopy: (String) -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(14.dp)
            .testTag("verifier-digest"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            ToolSectionLabel("THE DIGEST", color = UltraVerseColors.cyan)
            Spacer(Modifier.weight(1f))
            if (prepared != null) {
                ToolStatusPill(
                    text = when {
                        expired -> "expired"
                        secondsLeft == null -> "fresh"
                        else -> "$secondsLeft s left"
                    },
                    tone = when {
                        expired -> ToolStatusTone.NEGATIVE
                        secondsLeft != null && secondsLeft < 60 -> ToolStatusTone.NEUTRAL
                        else -> ToolStatusTone.POSITIVE
                    },
                    modifier = Modifier.testTag("verifier-window"),
                )
            }
        }
        Spacer(Modifier.height(8.dp))
        Text(
            text = prepared?.digestHex ?: "—",
            color = UltraVerseColors.ink,
            fontFamily = FontFamily.Monospace,
            fontSize = 12.sp,
            lineHeight = 18.sp,
            modifier = Modifier.testTag("verifier-digest-value"),
        )
        if (prepared != null) {
            Spacer(Modifier.height(8.dp))
            ToolFact(label = "Nonce", value = prepared.nonce)
            ToolFact(label = "Signed at", value = utcTime(prepared.timestamp))
            TextButton(
                onClick = { onCopy(prepared.digestHex) },
                modifier = Modifier.testTag("verifier-copy-digest"),
            ) {
                Icon(
                    Icons.Outlined.ContentCopy,
                    contentDescription = "Copy the digest",
                    tint = UltraVerseColors.cyan,
                    modifier = Modifier.height(16.dp),
                )
                Spacer(Modifier.width(6.dp))
                Text("Copy digest", color = UltraVerseColors.cyan, fontSize = 12.sp)
            }
        }
    }
}

/** The signature, in full length but abbreviated on screen, with both values copyable. */
@Composable
private fun SignedCard(signed: SignOutcome.Signed, onCopy: (String) -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(14.dp)
            .testTag("verifier-signature"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            ToolSectionLabel("SIGNED, NOT SENT", color = UltraVerseColors.cyan)
            Spacer(Modifier.weight(1f))
            ToolStatusPill(text = "ready to file", tone = ToolStatusTone.POSITIVE)
        }
        Spacer(Modifier.height(8.dp))
        ToolFact(label = "Public key", value = shortHex(signed.publicKeyHex))
        ToolFact(label = "Signature", value = shortHex(signed.signatureHex))
        Row {
            TextButton(
                onClick = { onCopy(signed.publicKeyHex) },
                modifier = Modifier.testTag("verifier-copy-key"),
            ) {
                Text("Copy key", color = UltraVerseColors.cyan, fontSize = 12.sp)
            }
            TextButton(
                onClick = { onCopy(signed.signatureHex) },
                modifier = Modifier.testTag("verifier-copy-signature"),
            ) {
                Text("Copy signature", color = UltraVerseColors.cyan, fontSize = 12.sp)
            }
        }
    }
}

@Composable
private fun OutcomeBlock(outcome: SubmitOutcome, onCopy: (String) -> Unit) {
    when (outcome) {
        is SubmitOutcome.Accepted -> Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
                .border(1.dp, UltraVerseColors.supported.copy(alpha = 0.4f), RoundedCornerShape(16.dp))
                .padding(14.dp)
                .testTag("verifier-outcome"),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.CheckCircle, contentDescription = null, tint = UltraVerseColors.supported)
                Spacer(Modifier.width(10.dp))
                Text(
                    text = "Filed as ${outcome.status}",
                    color = UltraVerseColors.supported,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            Spacer(Modifier.height(8.dp))
            ToolFact(label = "Verifier", value = shortHex(outcome.verifierId))
            TextButton(
                onClick = { onCopy(outcome.verifierId) },
                modifier = Modifier.testTag("verifier-copy-id"),
            ) {
                Text("Copy verifier id", color = UltraVerseColors.cyan, fontSize = 12.sp)
            }
            Text(
                text = "Next: an operator approves this id with the module's bytes. The owner's signature filed it; " +
                    "it did not approve it, and chess pays nothing until the approval exists.",
                color = UltraVerseColors.muted,
                fontSize = 12.sp,
                lineHeight = 17.sp,
            )
        }
        is SubmitOutcome.Refused -> ToolInlineMessage(
            text = "${outcome.message} (${outcome.code})",
            isError = true,
            title = "The service refused it",
            modifier = Modifier.testTag("verifier-outcome"),
        )
        // Signed and sent, but no answer. The verifier may exist now, so the next step is to look — not to sign a
        // second submission, which the registry would refuse as a duplicate version.
        is SubmitOutcome.Unsent -> ToolInlineMessage(
            text = "${outcome.message} The request may have reached the service. Read the verifier back before " +
                "signing again: a second submission of the same version is refused, not repeated.",
            isError = true,
            title = "Outcome unknown",
            modifier = Modifier.testTag("verifier-outcome"),
        )
        is SubmitOutcome.NothingSent -> ToolInlineMessage(
            text = outcome.message,
            title = "Nothing was sent",
            modifier = Modifier.testTag("verifier-outcome"),
        )
    }
}

@Composable
private fun ConfirmDialog(
    title: String,
    body: String,
    confirmLabel: String,
    testTag: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(body) },
        confirmButton = {
            TextButton(onClick = onConfirm, modifier = Modifier.testTag(testTag)) { Text(confirmLabel) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

/** The first ten and last eight characters: enough to recognise a value, too little to confuse two of them. */
private fun shortHex(value: String): String =
    if (value.length <= 22) value else "${value.take(10)}…${value.takeLast(8)}"

/** A timestamp as the service reads it: UTC seconds, printed as a time a person can compare with a clock. */
private fun utcTime(seconds: Long): String {
    val format = SimpleDateFormat("HH:mm:ss 'UTC'", Locale.US)
    format.timeZone = TimeZone.getTimeZone("UTC")
    return format.format(Date(seconds * 1_000L))
}
