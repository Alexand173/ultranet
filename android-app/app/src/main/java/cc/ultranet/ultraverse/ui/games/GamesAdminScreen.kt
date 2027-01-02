package cc.ultranet.ultraverse.ui.games

import androidx.compose.foundation.background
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
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.Gavel
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.Savings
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import cc.ultranet.ultraverse.ui.theme.UltraVerseColors
import cc.ultranet.ultraverse.ui.tool.ToolActionRow
import cc.ultranet.ultraverse.ui.tool.ToolFact
import cc.ultranet.ultraverse.ui.tool.ToolInlineMessage
import cc.ultranet.ultraverse.ui.tool.ToolPrimaryAction
import cc.ultranet.ultraverse.ui.tool.ToolSectionLabel
import cc.ultranet.ultraverse.ui.tool.ToolStatusPill
import cc.ultranet.ultraverse.ui.tool.ToolStatusTone
import cc.ultranet.ultraverse.ui.tool.ToolTextField
import cc.ultranet.ultraverse.ui.tool.ToolTopBar
import cc.ultranet.ultraverse.ui.tool.shortAddress
import kotlinx.coroutines.launch

/**
 * The owner's actions for the built-in games: the chess identity link, then the pool deposit it unlocks.
 *
 * The order on this screen is not decoration. `pools::require_game` resolves a pool's id through the identity link,
 * so a deposit claimed under a listing that is not linked is judged under the listing — which is `record_only`, and
 * cannot reserve a reward. The claim button is therefore disabled until the link is confirmed in this session, and
 * the copy says why rather than leaving an operator to read a `NotFound`.
 *
 * Nothing here names a private key: the two actions hand a request to [GamesAdmin], which asks the wallet to sign,
 * and the wallet's keystore never leaves its own class.
 */
@Composable
internal fun GamesAdminScreen(
    admin: GamesAdmin,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    /** The address rewards and signatures belong to; null when the phone has no wallet. */
    walletAddress: String? = null,
    walletUnlocked: Boolean = false,
    chainId: Int = GamesAdmin.CHESS_CHAIN_ID,
    /**
     * Opens the referee submission. It leaves this screen because it is a different kind of act: nothing here moves
     * money or links an identity, and the submission signs a package and files it with the registry.
     */
    onOpenVerifier: () -> Unit = {},
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var outcome by remember { mutableStateOf<AdminOutcome?>(null) }
    var txHash by remember { mutableStateOf("") }
    var confirming by remember { mutableStateOf<AdminAction?>(null) }

    // The address is a key of its own: a session can only be made once the phone has a wallet, so an address that
    // arrives after the first composition reads the catalog again instead of leaving the screen on its first 401.
    LaunchedEffect(admin, chainId, walletAddress) {
        admin.load(chainId, GamesAdmin.CHESS_RUNTIME_ID, walletAddress)
    }

    val run: (suspend () -> AdminOutcome) -> Unit = { work ->
        scope.launch {
            busy = true
            outcome = work()
            busy = false
            // Both actions change what the next read returns: a link changes what the pool is judged under, and a
            // claim changes the numbers. Nothing is incremented locally.
            admin.load(chainId, GamesAdmin.CHESS_RUNTIME_ID, walletAddress)
        }
    }

    GamesAdminBody(
        roles = admin.roles,
        linkedGame = admin.linkedGame,
        walletAddress = walletAddress,
        walletUnlocked = walletUnlocked,
        busy = busy,
        outcome = outcome,
        txHash = txHash,
        onTxHashChange = {
            txHash = it
            outcome = null
        },
        onBack = onBack,
        onReload = { scope.launch { admin.load(chainId, GamesAdmin.CHESS_RUNTIME_ID, walletAddress) } },
        onLink = { confirming = AdminAction.Link },
        onClaim = { confirming = AdminAction.Claim },
        onOpenVerifier = onOpenVerifier,
        modifier = modifier,
    )

    val chess = admin.roles.games.firstOrNull { it.gameId == GamesAdmin.CHESS_LISTING_ID }
    when (confirming) {
        AdminAction.Link -> AdminConfirmDialog(
            title = "Link the chess listing?",
            body = "Your wallet signs the pair ${GamesAdmin.shortId(GamesAdmin.CHESS_LISTING_ID)} and " +
                "${GamesAdmin.shortId(GamesAdmin.CHESS_RUNTIME_ID)} on AppChain #${chess?.chainId ?: chainId}. " +
                "The service accepts this one pair, once, and only from the address that registered the listing " +
                "and still owns the chain.",
            confirmLabel = "Sign and link",
            testTag = "admin-link-confirm",
            onConfirm = {
                confirming = null
                run { admin.link() }
            },
            onDismiss = { confirming = null },
        )
        AdminAction.Claim -> AdminConfirmDialog(
            title = "Record this deposit?",
            body = "Your wallet signs the transaction hash ${txHash.trim()}. The service checks the ledger before it " +
                "believes the claim, so a transfer that did not happen is refused. This records a deposit: it " +
                "proposes no terms and enables no payout.",
            confirmLabel = "Sign and claim",
            testTag = "admin-claim-confirm",
            onConfirm = {
                confirming = null
                val game = admin.roles.games.firstOrNull { it.gameId == GamesAdmin.CHESS_LISTING_ID }
                if (game != null) run { admin.claim(game, txHash) }
            },
            onDismiss = { confirming = null },
        )
        null -> Unit
    }
}

private enum class AdminAction { Link, Claim }

/**
 * The screen without a wallet or a coroutine, so every state it can be in is reachable in a UI test.
 */
@Composable
internal fun GamesAdminBody(
    roles: AdminRoles,
    linkedGame: String?,
    walletAddress: String?,
    walletUnlocked: Boolean,
    busy: Boolean,
    outcome: AdminOutcome?,
    txHash: String,
    onTxHashChange: (String) -> Unit,
    onBack: () -> Unit,
    onReload: () -> Unit,
    onLink: () -> Unit,
    onClaim: () -> Unit,
    onOpenVerifier: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val chess = roles.games.firstOrNull { it.gameId == GamesAdmin.CHESS_LISTING_ID }
    val linked = chess != null && linkedGame == chess.gameId
    val hashIssue = GamesAdmin.hashProblem(txHash)

    Column(modifier = modifier.fillMaxSize().background(UltraVerseColors.background)) {
        ToolTopBar(title = "Administration", subtitle = "Games", onBack = onBack)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp),
        ) {
            if (walletAddress == null) {
                ToolInlineMessage(
                    title = "No wallet",
                    text = "These actions are signed by the wallet that owns the chain and registered the listing. " +
                        "Create or restore one first.",
                )
                return@Column
            }

            RolesCard(roles = roles, chessRegisteredBy = chess?.createdBy)

            Spacer(Modifier.height(12.dp))
            PoolCard(roles = roles)

            Spacer(Modifier.height(12.dp))
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
                    .padding(14.dp)
                    .testTag("admin-actions"),
            ) {
                ToolSectionLabel("OWNER ACTIONS", color = UltraVerseColors.cyan)
                Spacer(Modifier.height(4.dp))
                Text(
                    text = "A listing's pool is judged under its runtime, so the link comes before the deposit.",
                    color = UltraVerseColors.muted,
                    fontSize = 12.sp,
                    lineHeight = 17.sp,
                )

                Spacer(Modifier.height(12.dp))
                ToolPrimaryAction(
                    label = when {
                        chess == null -> "Link the chess listing"
                        linked -> "Linked in this session"
                        else -> "Link the chess listing"
                    },
                    onClick = onLink,
                    enabled = chess != null && !linked && walletUnlocked && !busy,
                    busy = busy,
                    icon = Icons.Outlined.Link,
                    modifier = Modifier.testTag("admin-link"),
                )
                // Three different stories end with no chess row on screen, and only one of them is about the catalog
                // holding nothing. A 401 is the service not knowing who is asking; a failed read is a read that did
                // not happen. Neither is evidence that the listing is absent, so neither may say so.
                //
                // The sentence about the session itself lives in one place — the message at the foot, which is the one
                // with an action beside it. Here the note says only what that means for this listing.
                val linkNote = when {
                    chess == null && !walletUnlocked ->
                        "Unlock the wallet: the session that reads the catalog is signed with its key."
                    chess == null && roles.catalogNeedsSignIn ->
                        "Signing in is what reads the catalog, so this app cannot tell whether the listing exists."
                    chess == null && roles.catalogProblem != null ->
                        "The catalog could not be read, so this app cannot tell whether the listing exists."
                    chess == null -> "Your catalog holds no Chess listing, so there is nothing to link."
                    linked -> "The service confirmed the link. A deposit can be recorded now."
                    !walletUnlocked -> "Unlock the wallet: the link is signed with its key."
                    roles.chainOwner == null -> "The chain's owner could not be read, so this wallet cannot be checked."
                    else -> null
                }
                if (linkNote != null) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = linkNote,
                        color = UltraVerseColors.dim,
                        fontSize = 11.sp,
                        lineHeight = 16.sp,
                        modifier = Modifier.testTag("admin-link-note"),
                    )
                }

                Spacer(Modifier.height(18.dp))
                ToolSectionLabel("RECORD A DEPOSIT", color = UltraVerseColors.cyan)
                Spacer(Modifier.height(6.dp))
                ToolTextField(
                    label = "L1 transaction hash",
                    value = txHash,
                    onValueChange = onTxHashChange,
                    placeholder = "64 lowercase hex characters",
                    // Once the deposit is otherwise signable, the field says what it is waiting for; an empty one
                    // asks for the hash rather than leaving the operator with a placeholder and no rule.
                    supporting = if (linked && hashIssue != null) hashIssue else {
                        "The claim signs this hash, not the transfer."
                    },
                    isError = linked && txHash.isNotEmpty() && hashIssue != null,
                    testTag = "admin-tx-hash",
                )
                Spacer(Modifier.height(10.dp))
                ToolPrimaryAction(
                    label = "Sign and claim",
                    onClick = onClaim,
                    enabled = chess != null && linked && walletUnlocked && !busy && hashIssue == null,
                    busy = busy,
                    icon = Icons.Outlined.Savings,
                    modifier = Modifier.testTag("admin-claim"),
                )
                if (!linked) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        // "Link the listing first" is an instruction only when the listing is known to be unlinked.
                        // An unread listing is not an unlinked one, so it is told to reload instead.
                        text = if (chess == null && roles.catalogProblem != null) {
                            "The listing could not be read, so this app cannot tell whether the link exists. " +
                                "Reload before signing."
                        } else {
                            "Link the listing first: a claim filed before the link is judged under the listing."
                        },
                        color = UltraVerseColors.dim,
                        fontSize = 11.sp,
                        lineHeight = 16.sp,
                        modifier = Modifier.testTag("admin-claim-note"),
                    )
                }
            }

            // The referee is a separate act from the two above: it signs the module this build runs and files it
            // with the registry, where an operator approves it. Filing is not approval, so it is not offered here as
            // if it were one of the owner's money actions.
            Spacer(Modifier.height(12.dp))
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
                    .padding(vertical = 4.dp)
                    .testTag("admin-verifier-card"),
            ) {
                Text(
                    text = "REFEREE",
                    color = UltraVerseColors.cyan,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = 0.8.sp,
                    modifier = Modifier.padding(start = 16.dp, top = 10.dp),
                )
                ToolActionRow(
                    title = "Chess referee submission",
                    description = "Sign the version 2 referee this build runs, then file it for approval.",
                    icon = Icons.Outlined.Gavel,
                    onClick = onOpenVerifier,
                    modifier = Modifier.testTag("admin-open-verifier"),
                )
            }

            if (outcome != null) {
                Spacer(Modifier.height(12.dp))
                OutcomeBlock(outcome)
            } else if (roles.problem != null) {
                Spacer(Modifier.height(12.dp))
                // A wallet with no session is not a broken owner view: nothing was refused and nothing was misread.
                // Only a read that actually failed earns the error tone.
                ToolInlineMessage(
                    text = roles.problem,
                    isError = !roles.catalogNeedsSignIn,
                    title = if (roles.catalogNeedsSignIn) "Not signed in" else "The owner's view is incomplete",
                )
                TextButton(onClick = onReload) {
                    // Both branches re-read everything; this one also retries the session, which is the only thing
                    // standing between the wallet and its own catalog.
                    Text(
                        text = if (roles.catalogNeedsSignIn) "Try signing in again" else "Reload",
                        color = UltraVerseColors.cyan,
                        fontSize = 12.sp,
                    )
                }
            }

            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
private fun RolesCard(roles: AdminRoles, chessRegisteredBy: String?) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(14.dp)
            .testTag("admin-roles"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                imageVector = Icons.Outlined.AccountBalanceWallet,
                contentDescription = null,
                tint = UltraVerseColors.cyan,
                modifier = Modifier.padding(end = 8.dp),
            )
            ToolSectionLabel("CHAIN ROLES", color = UltraVerseColors.cyan, modifier = Modifier.weight(1f))
            if (roles.loading) Text("Reading…", color = UltraVerseColors.dim, fontSize = 11.sp)
        }
        Spacer(Modifier.height(6.dp))
        ToolFact(label = "Chain owner", value = shortAddress(roles.chainOwner))
        ToolFact(label = "Registered by", value = shortAddress(chessRegisteredBy))
        ToolFact(label = "Your wallet", value = "this device")
        Spacer(Modifier.height(8.dp))
        Row {
            ToolStatusPill(
                text = if (roles.chainOwner != null) "Owner read" else "Owner unknown",
                tone = if (roles.chainOwner != null) ToolStatusTone.POSITIVE else ToolStatusTone.NEUTRAL,
            )
            Spacer(Modifier.width(8.dp))
            ToolStatusPill(
                text = when {
                    chessRegisteredBy != null -> "Registrant read"
                    // A catalog nobody could read names no registrant. "Unknown" would blame the listing for it.
                    roles.catalogProblem != null -> "Registrant unread"
                    else -> "Registrant unknown"
                },
                tone = when {
                    chessRegisteredBy != null -> ToolStatusTone.POSITIVE
                    roles.catalogProblem != null -> ToolStatusTone.NEUTRAL
                    else -> ToolStatusTone.NEGATIVE
                },
            )
        }
    }
}

@Composable
private fun PoolCard(roles: AdminRoles) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(UltraVerseColors.surface, RoundedCornerShape(16.dp))
            .padding(14.dp)
            .testTag("admin-pool"),
    ) {
        ToolSectionLabel("REWARD POOL", color = UltraVerseColors.cyan)
        Spacer(Modifier.height(6.dp))
        val pool = roles.pool
        if (pool == null) {
            Text(
                text = "This game's pool could not be read. Nothing here is a zero balance.",
                color = UltraVerseColors.muted,
                fontSize = 13.sp,
            )
            // The service's own reason, when it gave one: a refusal and a dropped connection both leave the total
            // unknown, and an operator has to be able to tell which.
            if (roles.poolProblem != null) {
                Spacer(Modifier.height(4.dp))
                Text(
                    text = roles.poolProblem,
                    color = UltraVerseColors.dim,
                    fontSize = 11.sp,
                    lineHeight = 16.sp,
                    modifier = Modifier.testTag("admin-pool-note"),
                )
            }
            return@Column
        }
        ToolFact(label = "Funded", value = pool.funded.toString(), modifier = Modifier.testTag("admin-pool-funded"))
        ToolFact(label = "Available", value = pool.available.toString(), modifier = Modifier.testTag("admin-pool-available"))
        ToolFact(label = "Reserved", value = pool.reserved.toString())
        ToolFact(label = "Paid", value = pool.paid.toString())
        ToolFact(label = "Withdrawn", value = pool.withdrawn.toString())
        ToolFact(label = "Fees held", value = pool.feesReserved.toString())
        ToolFact(label = "Fees paid", value = pool.feesPaid.toString())
        Spacer(Modifier.height(6.dp))
        Text(
            text = "Counted in the ledger's units, as the service reports them. Available is funded − reserved − " +
                "paid − withdrawn − fees held − fees paid.",
            color = UltraVerseColors.dim,
            fontSize = 11.sp,
            lineHeight = 16.sp,
        )
    }
}

@Composable
private fun OutcomeBlock(outcome: AdminOutcome) {
    when (outcome) {
        is AdminOutcome.Done -> ToolInlineMessage(
            text = outcome.note,
            title = "Recorded",
            modifier = Modifier.testTag("admin-outcome"),
        )
        is AdminOutcome.Refused -> ToolInlineMessage(
            text = outcome.code?.let { "${outcome.message} ($it)" } ?: outcome.message,
            isError = true,
            title = "The service refused it",
            modifier = Modifier.testTag("admin-outcome"),
        )
        // Signed and sent, but the answer never arrived. The claim may have landed, so the next step is to re-read
        // the pool — not to sign again, which is why this is its own message and not "the service refused it".
        is AdminOutcome.Unsent -> ToolInlineMessage(
            text = "${outcome.message} The request may have reached the service before the connection failed. " +
                "Re-read the pool before signing again: a second claim of the same transaction hash is refused by " +
                "name rather than counted twice.",
            isError = true,
            title = "Outcome unknown",
            modifier = Modifier.testTag("admin-outcome"),
        )
        // Not an error: nothing was signed, and saying so is the point.
        is AdminOutcome.Unsigned -> ToolInlineMessage(
            text = outcome.message,
            title = "Nothing was signed",
            modifier = Modifier.testTag("admin-outcome"),
        )
    }
}

@Composable
private fun AdminConfirmDialog(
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
