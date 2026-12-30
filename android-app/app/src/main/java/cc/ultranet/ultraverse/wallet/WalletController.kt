package cc.ultranet.ultraverse.wallet

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import cc.ultranet.ultraverse.data.AppChainGateway
import cc.ultranet.ultraverse.data.AppChainOutcome
import cc.ultranet.ultraverse.data.ConfiguredAppChainGateway
import cc.ultranet.ultraverse.data.ValidatorProposalPayload
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import java.io.IOException
import java.util.Locale

/**
 * One signature over a game message: the address it proves, the key that made it, and the signature.
 *
 * There is no field for "who I say I am" — the address is derived from the key, so a client cannot claim a
 * wallet it holds no key for, and the service derives it again rather than believing this one.
 */
internal data class SignedGameMessage(
    val address: String,
    val publicKeyHex: String,
    val signatureHex: String,
)

internal class WalletController(
    context: Context,
    private val api: WalletApi = UltraNetWalletApi(),
    // An interface rather than the concrete client, so the AppChain write path can be driven by a
    // fake. The default implementation re-reads the configured node on every call, so pointing the
    // app at another node takes effect without rebuilding this controller.
    private val appChainApi: AppChainGateway = ConfiguredAppChainGateway(context),
    // A proof is valid for five minutes around the *service's* clock, and an operator reading a confirmation on
    // this screen can take longer than that. So the nonce and the timestamp are generated inside the signing call
    // rather than handed in by the screen, where they would be captured when the form opened.
    private val nonceSource: () -> String = AdminProofSigner::freshNonce,
    private val clockSeconds: () -> Long = { System.currentTimeMillis() / 1000L },
) {
    private val appContext = context.applicationContext
    private val store = EncryptedWalletStore(appContext)
    private val balanceHistory = BalanceHistoryStore(appContext)

    var state by mutableStateOf(WalletUiState())
        private set

    private var activeSeed: ByteArray? = null
    private var operationGeneration: Long = 0
    private val idleSession = IdleSession()

    /**
     * A submission that has left the controller and has not come back yet.
     *
     * Deliberately **not** part of [WalletUiState]: `lock()` resets the UI flags, and this guard has
     * to survive that. With the guard in the state, a lock plus a prompt unlock would clear it while
     * the request was still on the wire, and a second tap would put a second copy of the same signed
     * transfer on the network (D-5D §3.3: "`lock()` must not reset the in-flight guard").
     */
    @Volatile
    private var submissionInFlight = false

    /**
     * The same guard for the AppChain write path. It is set only around the network call, so a second
     * tap during a submission is refused instead of producing a second transaction with the same
     * effect — which is the failure mode that has no refund attached to it.
     */
    @Volatile
    private var appChainSubmissionInFlight = false

    suspend fun initialize() = runBusy {
        try {
            val stored = withContext(Dispatchers.IO) { store.load() }
            val observations = withContext(Dispatchers.IO) { balanceHistory.load() }
            state = state.copy(
                initialized = true,
                storageError = false,
                storedWallet = stored,
                unlocked = false,
                balanceHistory = observations,
                error = null,
            )
        } catch (error: Exception) {
            state = state.copy(initialized = true, storageError = true, storedWallet = null, unlocked = false, error = error.message ?: "Unable to read the local wallet store.")
        }
    }

    suspend fun createWallet(phrase: String, password: CharArray, replaceExisting: Boolean = false) = runBusy {
        var seed: ByteArray? = null
        try {
            val generation = operationGeneration
            check(!state.storageError) { "The stored wallet data is unreadable. This app will not replace it automatically." }
            check(state.unresolvedTransfer == null) { "Resolve the previous signed transfer before replacing this wallet." }
            val derivedSeed = withContext(Dispatchers.Default) { WalletCrypto.deriveSeed(appContext, phrase) }
            seed = derivedSeed
            assertGeneration(generation)
            val createdAt = System.currentTimeMillis()
            val identity = withContext(Dispatchers.Default) { WalletCrypto.deriveIdentity(derivedSeed, createdAt) }
            val oldWallet = state.storedWallet
            if (oldWallet != null && !replaceExisting) {
                throw IllegalStateException("This device already has a wallet. Restore its phrase, or explicitly confirm a new wallet replacement.")
            }
            val encrypted = withContext(Dispatchers.Default) { WalletCrypto.encryptSeed(derivedSeed, password, identity.address) }
            assertGeneration(generation)
            val record = StoredWallet(
                version = WALLET_VERSION,
                address = identity.address,
                publicKeyHex = identity.publicKeyHex,
                createdAtMillis = identity.createdAtMillis,
                updatedAtMillis = System.currentTimeMillis(),
                encryptedSeedBase64 = android.util.Base64.encodeToString(encrypted.ciphertext, android.util.Base64.NO_WRAP),
                saltBase64 = android.util.Base64.encodeToString(encrypted.salt, android.util.Base64.NO_WRAP),
                ivBase64 = android.util.Base64.encodeToString(encrypted.iv, android.util.Base64.NO_WRAP),
                iterations = encrypted.iterations,
            )
            encrypted.ciphertext.fill(0)
            encrypted.salt.fill(0)
            encrypted.iv.fill(0)
            assertGeneration(generation)
            withContext(Dispatchers.IO) { store.save(record, allowDifferentWalletReplacement = replaceExisting) }
            if (generation != operationGeneration) {
                state = state.copy(storedWallet = record, unlocked = false, account = null, history = emptyList())
                return@runBusy
            }
            activateSeed(derivedSeed, record)
            seed = null
            refreshAccount()
            state = state.copy(notice = "Wallet created. Your recovery phrase remains the only way to restore it on another device.")
        } finally {
            password.fill('\u0000')
            seed?.fill(0)
        }
    }

    suspend fun restoreWallet(phrase: String, password: CharArray) = runBusy {
        var seed: ByteArray? = null
        try {
            val generation = operationGeneration
            check(!state.storageError) { "The stored wallet data is unreadable. This app will not replace it automatically." }
            check(state.unresolvedTransfer == null) { "Resolve the previous signed transfer before restoring this wallet." }
            val existing = state.storedWallet
            val derivedSeed = withContext(Dispatchers.Default) { WalletCrypto.deriveSeed(appContext, phrase) }
            seed = derivedSeed
            assertGeneration(generation)
            val identity = withContext(Dispatchers.Default) { WalletCrypto.deriveIdentity(derivedSeed, existing?.createdAtMillis ?: System.currentTimeMillis()) }
            if (existing != null && (identity.address != existing.address || identity.publicKeyHex != existing.publicKeyHex)) {
                throw IllegalArgumentException("That recovery phrase belongs to a different wallet. This device's stored wallet was left unchanged.")
            }
            val encrypted = withContext(Dispatchers.Default) { WalletCrypto.encryptSeed(derivedSeed, password, identity.address) }
            assertGeneration(generation)
            val record = StoredWallet(
                version = WALLET_VERSION,
                address = identity.address,
                publicKeyHex = identity.publicKeyHex,
                createdAtMillis = identity.createdAtMillis,
                updatedAtMillis = System.currentTimeMillis(),
                encryptedSeedBase64 = android.util.Base64.encodeToString(encrypted.ciphertext, android.util.Base64.NO_WRAP),
                saltBase64 = android.util.Base64.encodeToString(encrypted.salt, android.util.Base64.NO_WRAP),
                ivBase64 = android.util.Base64.encodeToString(encrypted.iv, android.util.Base64.NO_WRAP),
                iterations = encrypted.iterations,
            )
            encrypted.ciphertext.fill(0)
            encrypted.salt.fill(0)
            encrypted.iv.fill(0)
            assertGeneration(generation)
            withContext(Dispatchers.IO) { store.save(record) }
            if (generation != operationGeneration) {
                state = state.copy(storedWallet = record, unlocked = false, account = null, history = emptyList())
                return@runBusy
            }
            activateSeed(derivedSeed, record)
            seed = null
            refreshAccount()
            state = state.copy(notice = "Wallet restored with the matching UltraNet address.")
        } finally {
            password.fill('\u0000')
            seed?.fill(0)
        }
    }

    suspend fun unlock(password: CharArray) = runBusy {
        var seed: ByteArray? = null
        try {
            val generation = operationGeneration
            val wallet = state.storedWallet ?: throw IllegalStateException("No local wallet is stored on this device.")
            val derivedSeed = withContext(Dispatchers.Default) { WalletCrypto.decryptSeed(wallet, password) }
            seed = derivedSeed
            assertGeneration(generation)
            val identity = withContext(Dispatchers.Default) { WalletCrypto.deriveIdentity(derivedSeed, wallet.createdAtMillis) }
            assertGeneration(generation)
            if (identity.address != wallet.address || identity.publicKeyHex != wallet.publicKeyHex) {
                throw IllegalArgumentException("The stored wallet identity does not match its encrypted key material.")
            }
            activateSeed(derivedSeed, wallet)
            seed = null
            refreshAccount()
            state = state.copy(notice = null)
        } finally {
            password.fill('\u0000')
            seed?.fill(0)
        }
    }

    fun startNewTransfer() {
        check(state.unresolvedTransfer == null) { "Resolve the previous signed transfer before creating another." }
        state = state.copy(feeEstimate = null, recipientInput = "", amountInput = "", lastTransaction = null, error = null, notice = null)
    }

    fun updateRecipient(value: String) {
        state = state.copy(recipientInput = value, feeEstimate = null, error = null)
    }

    fun updateAmount(value: String) {
        state = state.copy(amountInput = value, feeEstimate = null, error = null)
    }

    suspend fun refreshAccount() {
        val address = state.storedWallet?.address ?: return
        state = state.copy(
            isRefreshing = true,
            account = null,
            history = emptyList(),
            historyAvailable = false,
            historyComplete = false,
            error = null,
        )
        try {
            val (accountResult, historyResult) = coroutineScope {
                val account = async(Dispatchers.IO) { api.account(address) }
                val history = async(Dispatchers.IO) { api.history(address, 100) }
                account.await() to runCatching { history.await() }
            }
            val history = historyResult.getOrElse { emptyList() }
            // Only a balance the node actually returned becomes a sample; failures leave a gap.
            val observations = withContext(Dispatchers.IO) {
                balanceHistory.record(
                    BalanceObservation(atMillis = System.currentTimeMillis(), balanceBaseUnits = accountResult.balanceBaseUnits),
                )
            }
            state = state.copy(
                account = accountResult,
                balanceHistory = observations,
                history = history,
                historyAvailable = historyResult.isSuccess,
                historyComplete = historyResult.isSuccess && history.size < 100,
                isRefreshing = false,
                error = historyResult.exceptionOrNull()?.message,
            )
        } catch (error: CancellationException) {
            state = state.copy(isRefreshing = false)
            throw error
        } catch (error: Exception) {
            state = state.copy(isRefreshing = false, historyAvailable = false, historyComplete = false, error = error.message ?: "Unable to read the UltraNet account.")
        }
    }

    suspend fun estimateTransfer(recipientInput: String, amountInput: String) = runBusy {
        val recipient = normalizeAddress(recipientInput)
        require(recipient.matches(ADDRESS_PATTERN)) { "Enter a 64-character lowercase hexadecimal recipient address." }
        val amount = parseUltraAmount(amountInput)
        val estimate = withContext(Dispatchers.IO) { api.estimate(recipient, amount) }
        check(normalizeAddress(state.recipientInput) == recipient && parseUltraAmount(state.amountInput) == amount) {
            "The transfer details changed while the fee was loading. Request a new fee estimate."
        }
        val account = state.account ?: throw IllegalStateException("Refresh the account before preparing a transfer.")
        check(state.historyAvailable && state.historyComplete) { "Refresh transaction history before sending so all pending spend is accounted for." }
        require(estimate.totalBaseUnits <= availableBalance(account, state.history)) { "Amount and fee exceed your available balance after pending sends." }
        state = state.copy(feeEstimate = estimate, recipientInput = recipient, error = null)
    }

    suspend fun submitTransfer(): TransactionRecord? {
        val decision = SubmissionGate.decide(
            unlocked = state.unlocked,
            hasSignedTransfer = state.unresolvedTransfer != null,
            isSubmitting = state.isSubmitting || submissionInFlight,
        )
        if (decision !is SubmissionGate.Decision.Proceed) {
            if (decision is SubmissionGate.Decision.Refused) state = state.copy(error = decision.reason)
            return null
        }
        val transfer = state.unresolvedTransfer ?: return null
        val generation = operationGeneration
        submissionInFlight = true
        state = state.copy(isSubmitting = true, error = null)
        return try {
            val record = withContext(Dispatchers.IO) { api.submit(transfer) }
            transfer.wipeTransient()
            if (generation != operationGeneration) {
                // The wallet locked while this request was in flight. The node's answer stands and
                // the value is no longer stranded, but a locked session must not present it as a
                // live result, and nothing here may re-submit it.
                state = state.copy(isSubmitting = false, unresolvedTransfer = null, lastTransaction = record)
                return record
            }
            state = state.copy(
                isSubmitting = false,
                unresolvedTransfer = null,
                lastTransaction = record,
                notice = if (record.status == TransactionStatus.Pending) "Accepted by the node. Confirmation depends on a block." else null,
            )
            refreshAccount()
            record
        } catch (error: WalletHttpException) {
            val unresolved = if (error.statusCode == 408 || error.statusCode == 409 || error.statusCode == 425 || error.statusCode == 429 || error.statusCode >= 500) transfer else null
            if (unresolved == null) transfer.wipeTransient()
            state = state.copy(isSubmitting = false, unresolvedTransfer = unresolved, error = error.message)
            null
        } catch (error: IOException) {
            state = state.copy(
                isSubmitting = false,
                unresolvedTransfer = transfer,
                error = "The response was interrupted. Check the wallet history, then retry only this identical signed transfer.",
            )
            null
        } catch (error: Exception) {
            state = state.copy(
                isSubmitting = false,
                unresolvedTransfer = transfer,
                error = error.message ?: "The response could not be verified. Check transaction history before retrying this same request.",
            )
            null
        } finally {
            // Released here rather than in each branch: every path out of the request is a path where
            // the wire is free again, including the one where a lock landed mid-flight.
            submissionInFlight = false
        }
    }

    suspend fun prepareTransfer(): SignedTransfer? {
        state = state.copy(isBusy = true, error = null)
        return try {
            check(activeSeed != null) { "The wallet is locked. Unlock it before signing." }
            check(state.unresolvedTransfer == null) { "Resolve the previous signed transfer before creating another." }
            val account = state.account ?: throw IllegalStateException("Refresh the account before preparing a transfer.")
            check(state.historyAvailable && state.historyComplete) { "Refresh transaction history before sending so all pending spend is accounted for." }
            val estimate = state.feeEstimate ?: throw IllegalStateException("Get a network fee estimate before signing.")
            val recipient = normalizeAddress(state.recipientInput)
            val amount = parseUltraAmount(state.amountInput)
            require(estimate.recipient == recipient && estimate.amountBaseUnits == amount) { "The transfer changed after its fee was estimated. Review the current details again." }
            require(estimate.totalBaseUnits <= availableBalance(account, state.history)) { "Amount and fee exceed your available balance after pending sends." }
            val generation = operationGeneration
            val seed = activeSeed?.copyOf() ?: throw IllegalStateException("The wallet is locked.")
            val transfer = try {
                withContext(Dispatchers.Default) {
                    TransactionSigner.sign(
                    seed = seed,
                    publicKeyHex = state.storedWallet?.publicKeyHex ?: error("The local wallet is missing."),
                    sender = account.address,
                    recipient = recipient,
                    amount = amount,
                    fee = estimate.feeBaseUnits,
                    nonce = account.nonce,
                    timestamp = System.currentTimeMillis() / 1000L,
                    gasLimit = estimate.gasLimit,
                    gasPrice = estimate.gasPrice,
                    )
                }
            } finally {
                seed.fill(0)
            }
            if (generation != operationGeneration) {
                transfer.wipeTransient()
                throw IllegalStateException("The wallet was locked before the transfer could be prepared.")
            }
            state = state.copy(unresolvedTransfer = transfer, error = null, lastTransaction = null)
            transfer
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "Unable to sign the transfer locally.")
            null
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    /**
     * Signs one PvP stake: the transfer this wallet pays if it loses, and the binding over that transfer's bytes.
     *
     * Two signatures from one key, made in one pass so the seed is copied, used and wiped once. The transfer is
     * signed first by [TransactionSigner] — the same mechanism, and the same nullifier discipline, as any other
     * transfer — and then [GameEventSigner.stakeDigest] is signed over a digest that includes SHA3-256 of exactly
     * those transfer bytes. A service that swapped in a costlier transfer with the same recipient and amount
     * would have nothing whose hash it could reproduce, so it could not send it.
     *
     * The nonce and the deadline arrive fixed by the caller ([MatchStakeRequest]) and are never regenerated here.
     * The returned [MatchStakePayload] is every byte the stake will ever send: retrying it after an interrupted
     * answer resends the same transfer and the same signature, which is what keeps one match to one authority.
     *
     * Nothing leaves this class except the payload: the seed, the transient transfer fields and the digest are
     * all wiped, and a wallet that locked mid-signing returns `null` rather than a signature that outlived its
     * authorisation.
     */
    /**
     * The terms one stake is signed over: the node's nonce, the node's fee schedule, and the node's clock.
     *
     * The clock is the point of this method. A transfer's timestamp and deadline decide whether the node will
     * accept it later, so they are read from the node's own answer (the `Date` header of the account call this
     * makes anyway) rather than from the phone. A phone whose clock is wrong cannot spend a signature on a
     * transfer nobody will take, and the caller gets null instead of a plausible-looking timestamp.
     *
     * Null means "no terms": the wallet is missing, the node did not answer, or the node sent no clock.
     */
    suspend fun stakeTerms(payee: String): PvpStakeTerms? {
        val payer = state.storedWallet?.address ?: return null
        return try {
            withContext(Dispatchers.IO) {
                // The account call refreshes the node clock as a side effect of its own answer.
                val snapshot = api.account(payer)
                val estimate = api.estimate(payee, GameEventSigner.STAKE_UNITS)
                stakeTermsOf(
                    snapshot = snapshot,
                    estimate = estimate,
                    serverNowSeconds = api.serverTimeSeconds(),
                    lifetimeSeconds = STAKE_LIFETIME_SECONDS,
                )
            }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            // A node that cannot say what the terms are has not said the stake may be signed.
            state = state.copy(error = error.message ?: "Unable to read the node's terms for a stake.")
            null
        }
    }

    suspend fun signMatchStake(request: MatchStakeRequest): MatchStakePayload? {
        state = state.copy(isBusy = true, error = null)
        return try {
            check(activeSeed != null) { "Unlock the local wallet before staking a match." }
            request.problem()?.let { throw IllegalArgumentException(it) }
            // The stored wallet is enough: a stake is signed for a match, not submitted to the node now, so
            // nothing here needs the account (or a fresh nonce from it) — the caller fixed those already.
            val wallet = state.storedWallet ?: throw IllegalStateException("The local wallet is missing.")
            val publicKeyHex = wallet.publicKeyHex
            val generation = operationGeneration
            val seed = activeSeed?.copyOf() ?: throw IllegalStateException("The wallet is locked.")
            val payload = try {
                withContext(Dispatchers.Default) {
                    val transfer = TransactionSigner.sign(
                        seed = seed,
                        publicKeyHex = publicKeyHex,
                        sender = wallet.address,
                        recipient = request.payee,
                        amount = request.amountUnits,
                        fee = request.fee,
                        nonce = request.transferNonce,
                        timestamp = request.transferTimestamp,
                        gasLimit = request.gasLimit,
                        gasPrice = request.gasPrice,
                    )
                    try {
                        val envelope = MatchStake.envelopeBytes(transfer)
                        val envelopeHash = try {
                            NativeDilithium.sha3_256(envelope)
                        } finally {
                            envelope.fill(0)
                        }
                        try {
                            val digest = GameEventSigner.stakeDigest(
                                matchId = request.matchId,
                                payer = request.payer,
                                payee = request.payee,
                                amountUnits = request.amountUnits,
                                nonce = request.nonce,
                                expiresAt = request.expiresAt,
                                envelopeHash = envelopeHash,
                            )
                            val signature = try {
                                NativeDilithium.sign(seed, digest)
                            } finally {
                                digest.fill(0)
                            }
                            val publicKey = NativeDilithium.publicKey(seed)
                            try {
                                MatchStake.payloadOf(
                                    request = request,
                                    transfer = transfer,
                                    envelopeHash = envelopeHash,
                                    publicKeyHex = GameEventSigner.toHex(publicKey),
                                    signatureHex = GameEventSigner.toHex(signature),
                                )
                            } finally {
                                publicKey.fill(0)
                                signature.fill(0)
                            }
                        } finally {
                            envelopeHash.fill(0)
                        }
                    } finally {
                        transfer.wipeTransient()
                    }
                }
            } finally {
                seed.fill(0)
            }
            if (generation != operationGeneration) {
                throw IllegalStateException("The wallet was locked before the stake could be signed.")
            }
            recordInteraction()
            payload
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "Unable to sign the stake locally.")
            null
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    /**
     * Signs a validator join proposal locally. It carries zero value, so it deliberately does not
     * touch the fee estimate or the unresolved-transfer guard that protects value transfers.
     */
    /**
     * Signs exactly the bytes given — the games service's challenge digest — with the wallet's own key, and nothing
     * else. This is the only place outside a transaction where the seed is used, so it follows the same rules: a
     * locked wallet signs nothing (`null`), the seed is wiped afterwards, and neither the seed nor the private key
     * ever leaves this class.
     *
     * The digest is signed **as given**. The service has already hashed what it wants signed; hashing again here
     * would produce a signature it cannot verify.
     */
    fun signDigest(digest: ByteArray): ByteArray? {
        if (digest.isEmpty()) return null
        // The same generation check every other signer in this class makes: a wallet that locked while the signature
        // was being produced must not hand one out. Returning it would outlive the authorisation it was made under.
        val generation = operationGeneration
        val seed = activeSeed?.copyOf() ?: return null
        val signature = try {
            NativeDilithium.sign(seed, digest)
        } catch (_: Throwable) {
            null
        } finally {
            seed.fill(0)
        }
        if (generation != operationGeneration) {
            signature?.fill(0)
            return null
        }
        return signature
    }

    suspend fun signValidatorProposal(alias: String, proposalPublicKeyHex: String): ValidatorProposalPayload? {
        state = state.copy(isBusy = true, error = null)
        return try {
            check(activeSeed != null) { "Unlock the local wallet before signing a validator application." }
            val account = state.account ?: throw IllegalStateException("Refresh the account before signing a validator application.")
            val normalizedKey = ValidatorProposalSigner.normalizePublicKey(proposalPublicKeyHex)
            ValidatorProposalSigner.validatePublicKey(normalizedKey)?.let { throw IllegalArgumentException(it) }
            val generation = operationGeneration
            val seed = activeSeed?.copyOf() ?: throw IllegalStateException("The wallet is locked.")
            val proposal = try {
                withContext(Dispatchers.Default) {
                    ValidatorProposalSigner.sign(
                        seed = seed,
                        sender = account.address,
                        proposalPublicKeyHex = normalizedKey,
                        metadata = alias,
                        nonce = account.nonce,
                        timestamp = System.currentTimeMillis() / 1000L,
                    )
                }
            } finally {
                seed.fill(0)
            }
            if (generation != operationGeneration) {
                proposal.wipe()
                throw IllegalStateException("The wallet was locked before the application could be signed.")
            }
            proposal
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "Unable to sign the validator application locally.")
            null
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    /**
     * Registers an AppChain as an L1 transaction signed by this wallet. Registration is permanent,
     * costs the registration fee, and makes the signing address the chain's owner.
     */
    suspend fun registerAppChain(name: String, reviewedFeeBaseUnits: Long? = null): AppChainOutcome =
        signAppChain(AppChainOperation.Register(name.trim()), reviewedFeeBaseUnits)

    /**
     * Anchors a state root for a chain this wallet owns. The game server submits the same transaction
     * on a schedule; this path exists for a manual anchor and for verifying the flow end to end.
     */
    suspend fun anchorAppChain(
        chainId: Int,
        stateRootHex: String,
        reviewedFeeBaseUnits: Long? = null,
    ): AppChainOutcome =
        signAppChain(AppChainOperation.Anchor(chainId, stateRootHex.trim().lowercase()), reviewedFeeBaseUnits)

    /**
     * Hands an AppChain to another address. Signed by the current owner and irreversible: the old
     * owner loses the right to anchor immediately, so the screen has to say so plainly.
     */
    suspend fun transferAppChainOwnership(
        chainId: Int,
        newOwnerHex: String,
        reviewedFeeBaseUnits: Long? = null,
    ): AppChainOutcome =
        signAppChain(
            AppChainOperation.TransferOwner(chainId, newOwnerHex.trim().lowercase()),
            reviewedFeeBaseUnits,
        )

    /**
     * The one place an AppChain transaction is signed and submitted.
     *
     * An AppChain transaction carries no amount, so a failure cannot strand value the way an
     * interrupted transfer can — but it can strand *intent*. If the node accepted the transaction and
     * the answer was lost, signing again would put a second transaction with the same effect on the
     * network (a second registration, a duplicate anchor). So an unknown outcome is recorded and must
     * be reconciled against the account's nonce before another signature is offered, and a submission
     * already on the wire is never duplicated by a second tap.
     */
    private suspend fun signAppChain(
        operation: AppChainOperation,
        reviewedFeeBaseUnits: Long?,
    ): AppChainOutcome {
        if (appChainSubmissionInFlight) {
            return AppChainOutcome.Rejected("This AppChain transaction is already being submitted.")
        }
        state = state.copy(isBusy = true, error = null)
        idleSession.record(System.currentTimeMillis())
        try {
            check(activeSeed != null) { "Unlock the local wallet before signing an AppChain transaction." }
            check(state.unresolvedAppChain == null) {
                "Reconcile the previous AppChain transaction first: the node may already have it."
            }
            val account = state.account
                ?: throw IllegalStateException("Refresh the account before signing an AppChain transaction.")
            // The node advertises the envelope version it accepts and what it charges. Sign those rather
            // than literals: a signature over a version the node does not accept can never be included, and
            // a fee other than the one shown on the review screen is not the fee the owner agreed to.
            val terms = withContext(Dispatchers.IO) { appChainApi.appChainLedger().terms }
            val version = AppChainSigner.requireSupportedVersion(terms.version)
            val fee = AppChainSigner.feeFor(operation, terms)
            AppChainSigner.requireFeeUnchanged(reviewedFeeBaseUnits, fee)
            if (account.balanceBaseUnits < fee) {
                throw IllegalStateException(
                    "This transaction costs ${ultraLabel(fee)} \$ULTRA and the wallet holds " +
                        "${ultraLabel(account.balanceBaseUnits)} \$ULTRA.",
                )
            }
            val generation = operationGeneration
            val seed = activeSeed?.copyOf() ?: throw IllegalStateException("The wallet is locked.")
            val signed = try {
                withContext(Dispatchers.Default) {
                    AppChainSigner.sign(
                        seed = seed,
                        sender = account.address,
                        nonce = account.nonce,
                        timestamp = System.currentTimeMillis() / 1000L,
                        operation = operation,
                        version = version,
                        feeBaseUnits = fee,
                    )
                }
            } finally {
                seed.fill(0)
            }
            try {
                if (generation != operationGeneration) {
                    throw IllegalStateException("The wallet was locked before the transaction could be submitted.")
                }
                appChainSubmissionInFlight = true
                val submission = try {
                    withContext(Dispatchers.IO) { appChainApi.submitAppChain(signed) }
                } catch (error: Exception) {
                    if (error is CancellationException) throw error
                    when (AppChainFailure.classify(error)) {
                        // The node may have it. Keep the identity, say so plainly, and offer
                        // reconciliation — never a retry.
                        AppChainSubmissionState.Uncertain -> {
                            val message = error.message ?: "The submission was interrupted."
                            state = state.copy(
                                unresolvedAppChain = UnresolvedAppChainTransaction(
                                    operation = operation,
                                    sender = account.address,
                                    nonce = account.nonce,
                                    submittedAtMillis = System.currentTimeMillis(),
                                    failure = message,
                                ),
                                error = null,
                            )
                            return AppChainOutcome.Uncertain(message = message, nonce = account.nonce)
                        }

                        // The node considered it and refused it: nothing is pending.
                        AppChainSubmissionState.Rejected -> {
                            val message = error.message ?: "The node rejected the AppChain transaction."
                            state = state.copy(error = message)
                            return AppChainOutcome.Rejected(message)
                        }

                        // Only a 2xx produces this, and a 2xx is returned as a value, not thrown.
                        AppChainSubmissionState.Accepted -> throw error
                    }
                } finally {
                    appChainSubmissionInFlight = false
                }
                refreshAccount()
                return AppChainOutcome.Accepted(
                    txHash = submission.txHash,
                    chainId = (operation as? AppChainOperation.Anchor)?.chainId,
                )
            } finally {
                signed.wipe()
            }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            // Everything else was decided before the wire — locked, unaffordable, not prepared — so it
            // is a refusal this wallet can state, not an unknown outcome.
            val message = error.message ?: "The AppChain transaction could not be prepared."
            state = state.copy(error = message)
            return AppChainOutcome.Rejected(message)
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    /**
     * Asks the node what became of an uncertain submission, and is the only way to clear one safely.
     *
     * The nonce is the whole question: if the account's nonce has moved past the one that transaction
     * used, the node included it and there is nothing to retry. If it has not moved, the transaction is
     * still unresolved — not failed — and signing again would repeat the same intent.
     */
    suspend fun reconcileAppChain(): AppChainReconciliation? {
        val unresolved = state.unresolvedAppChain ?: return null
        val address = state.storedWallet?.address ?: return null
        return try {
            val account = withContext(Dispatchers.IO) { api.account(address) }
            state = state.copy(account = account)
            when (AppChainReconciler.judge(unresolved.nonce, account.nonce)) {
                AppChainReconciliation.Landed -> {
                    state = state.copy(
                        unresolvedAppChain = null,
                        error = null,
                        notice = "The node already included that transaction on nonce ${unresolved.nonce}. It will not be sent again.",
                    )
                    AppChainReconciliation.Landed
                }

                AppChainReconciliation.StillPending -> {
                    state = state.copy(
                        error = "The node has not included it and the account nonce is still ${account.nonce}. " +
                            "Signing again now would send a second transaction with the same intent.",
                    )
                    AppChainReconciliation.StillPending
                }
            }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "The node could not be reached to reconcile this transaction.")
            null
        }
    }

    /**
     * Gives up on an uncertain submission — after refreshing the nonce, never before.
     *
     * If the refresh shows the transaction landed, it is resolved instead of discarded: discarding a
     * transaction the node already has would be the one outcome this must never produce.
     */
    suspend fun discardUnresolvedAppChain(): AppChainReconciliation? {
        val unresolved = state.unresolvedAppChain ?: return null
        val address = state.storedWallet?.address ?: return null
        return try {
            val account = withContext(Dispatchers.IO) { api.account(address) }
            state = state.copy(account = account)
            if (AppChainReconciler.judge(unresolved.nonce, account.nonce) == AppChainReconciliation.Landed) {
                state = state.copy(
                    unresolvedAppChain = null,
                    error = null,
                    notice = "The node had already included that transaction (nonce ${unresolved.nonce}). Nothing was discarded.",
                )
                return AppChainReconciliation.Landed
            }
            state = state.copy(
                unresolvedAppChain = null,
                error = null,
                notice = "Discarded an unresolved submission on nonce ${unresolved.nonce}. " +
                    "The node has not included it, so the next signature uses nonce ${account.nonce}.",
            )
            AppChainReconciliation.StillPending
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "The node could not be reached, so nothing was discarded.")
            null
        }
    }

    private fun ultraLabel(baseUnits: Long): String =
        String.format(Locale.US, "%.6f", baseUnits.toDouble() / ULTRA_BASE_UNITS.toDouble())

    suspend fun checkPendingOutcome(): TransactionRecord? {

        val wallet = state.storedWallet ?: return null
        val pending = state.unresolvedTransfer ?: return state.lastTransaction
        state = state.copy(isRefreshing = true, error = null)
        return try {
            val records = withContext(Dispatchers.IO) { api.history(wallet.address, 100) }
            val match = records.firstOrNull {
                it.sender == pending.sender && it.recipient == pending.recipient && it.nonce == pending.nonce &&
                    it.amountBaseUnits == pending.amount && it.feeBaseUnits == pending.fee
            }
            state = if (match != null) {
                pending.wipeTransient()
                state.copy(isRefreshing = false, history = records, historyAvailable = true, historyComplete = records.size < 100, unresolvedTransfer = null, lastTransaction = match, error = null)
            } else {
                state.copy(isRefreshing = false, history = records, historyAvailable = true, historyComplete = records.size < 100, error = "No matching transaction appears in node history yet. You can retry only the identical signed request.")
            }
            match
        } catch (error: Exception) {
            state = state.copy(isRefreshing = false, error = error.message ?: "Unable to check transaction history.")
            null
        }
    }

    suspend fun checkTransactionStatus(): TransactionRecord? {
        val hash = state.lastTransaction?.hash ?: return checkPendingOutcome()
        return try {
            val record = withContext(Dispatchers.IO) { api.transactionStatus(hash) }
            state = state.copy(lastTransaction = record, error = null)
            record
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "Unable to check transaction status.")
            null
        }
    }

    /**
     * Signs one game message — a match declaration or a game event — with the wallet's own key.
     *
     * The caller builds the canonical bytes (`GameEventSigner`), because those are a protocol that has to
     * match the node byte for byte and a JVM test can check them without this controller. This method only
     * hashes and signs: the seed is copied, used and zeroed here, and never leaves the controller. The
     * digest is wiped too, since nothing outside needs it — the proof is the signature.
     *
     * Nothing is sent and nothing is recorded: the caller decides whether the submission happens.
     */
    suspend fun signGameMessage(preimage: ByteArray): SignedGameMessage? {
        state = state.copy(isBusy = true, error = null)
        return try {
            check(activeSeed != null) { "Unlock the local wallet before signing a game result." }
            val generation = operationGeneration
            val seed = activeSeed?.copyOf() ?: throw IllegalStateException("The wallet is locked.")
            val signed = try {
                withContext(Dispatchers.Default) {
                    val digest = NativeDilithium.sha3_256(preimage)
                    try {
                        val publicKey = NativeDilithium.publicKey(seed)
                        val signature = NativeDilithium.sign(seed, digest)
                        try {
                            // The address is derived from this key, exactly as `deriveIdentity` does: it is
                            // the same thing the node computes, so the app never claims an identity it does
                            // not hold the key for.
                            val addressDigest = NativeDilithium.sha3_256(publicKey)
                            try {
                                SignedGameMessage(
                                    address = GameEventSigner.toHex(addressDigest),
                                    publicKeyHex = GameEventSigner.toHex(publicKey),
                                    signatureHex = GameEventSigner.toHex(signature),
                                )
                            } finally {
                                addressDigest.fill(0)
                            }
                        } finally {
                            signature.fill(0)
                            publicKey.fill(0)
                        }
                    } finally {
                        digest.fill(0)
                    }
                }
            } finally {
                seed.fill(0)
                preimage.fill(0)
            }
            if (generation != operationGeneration) {
                throw IllegalStateException("The wallet was locked before the result could be signed.")
            }
            recordInteraction()
            signed
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "Unable to sign the game result locally.")
            null
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    /**
     * Signs a `pool-fund` claim: a transfer to the games payout address already happened, and this is the chain
     * owner saying so. The service reads the ledger before it believes the claim, so a signature authorises a
     * statement rather than a payment — and it enables no payout.
     *
     * [chainOwner] is the address `/api/appchain/overview` reported for the chain, read immediately before this
     * call. Checking it here costs no round trip and names the reason; the service checks the ledger itself, and
     * answers `ProofInvalid` for a wrong owner, a stale timestamp and a malformed nonce alike.
     *
     * The nonce and the timestamp are generated here and returned inside the proof, so the body the caller builds
     * carries the values that were signed and cannot be older than this call.
     */
    suspend fun signPoolFundingProof(request: PoolFundingRequest, chainOwner: String): PoolFundingProof? {
        state = state.copy(isBusy = true, error = null)
        return try {
            check(activeSeed != null) { "Unlock the local wallet before signing the claim." }
            val generation = operationGeneration
            // Trimmed, not lowercased: an uppercase hash is a different string than the one the ledger holds, and
            // rewriting it would hide the paste that produced it.
            val claim = request.copy(txHash = request.txHash.trim())
            val nonce = nonceSource()
            val timestamp = clockSeconds()
            val preimage = AdminProofSigner.poolFundingPreimage(claim, nonce, timestamp)
            val proof = try {
                withVerifiedOwner(
                    chainOwner = chainOwner,
                    listingOwner = null,
                    chainLabel = "AppChain #${claim.chainId}",
                    subject = "record this deposit",
                ) { seed, publicKeyHex ->
                    val digest = AdminProofSigner.digest(preimage)
                    try {
                        val signature = NativeDilithium.sign(seed, digest)
                        try {
                            PoolFundingProof(
                                chainId = claim.chainId,
                                gameId = claim.gameId,
                                txHash = claim.txHash,
                                nonce = nonce,
                                timestamp = timestamp,
                                publicKeyHex = publicKeyHex,
                                signatureHex = GameEventSigner.toHex(signature),
                            )
                        } finally {
                            signature.fill(0)
                        }
                    } finally {
                        digest.fill(0)
                    }
                }
            } finally {
                preimage.fill(0)
            }
            if (generation != operationGeneration) {
                throw IllegalStateException("The wallet was locked before the deposit could be signed.")
            }
            recordInteraction()
            proof
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "The deposit claim could not be signed locally.")
            null
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    /**
     * Signs the link from the chess listing to its built-in runtime.
     *
     * The service requires two roles of the signing address, and both are checked here before a signature exists:
     * [chainOwner], the ledger's current owner, and [listingOwner], the address that registered the listing. They
     * are one wallet today. A refusal here says which of the two this wallet is not; the service's answer is a
     * single `Forbidden` naming one of them, and the other would have to be guessed.
     */
    suspend fun signGameIdentityProof(
        request: GameIdentityRequest,
        chainOwner: String,
        listingOwner: String,
    ): GameIdentityProof? {
        state = state.copy(isBusy = true, error = null)
        return try {
            check(activeSeed != null) { "Unlock the local wallet before signing the link." }
            val generation = operationGeneration
            val nonce = nonceSource()
            val timestamp = clockSeconds()
            val preimage = AdminProofSigner.gameIdentityPreimage(request, nonce, timestamp)
            val proof = try {
                withVerifiedOwner(
                    chainOwner = chainOwner,
                    listingOwner = listingOwner,
                    chainLabel = "AppChain #${request.chainId}",
                    subject = "link this listing",
                ) { seed, publicKeyHex ->
                    val digest = AdminProofSigner.digest(preimage)
                    try {
                        val signature = NativeDilithium.sign(seed, digest)
                        try {
                            GameIdentityProof(
                                chainId = request.chainId,
                                listingId = request.listingId,
                                runtimeId = request.runtimeId,
                                nonce = nonce,
                                timestamp = timestamp,
                                publicKeyHex = publicKeyHex,
                                signatureHex = GameEventSigner.toHex(signature),
                            )
                        } finally {
                            signature.fill(0)
                        }
                    } finally {
                        digest.fill(0)
                    }
                }
            } finally {
                preimage.fill(0)
            }
            if (generation != operationGeneration) {
                throw IllegalStateException("The wallet was locked before the link could be signed.")
            }
            recordInteraction()
            proof
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "The identity link could not be signed locally.")
            null
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    /**
     * The one place an administrative proof's key use happens: the seed is copied, the address is derived from it,
     * the service's two roles are checked against that address, the caller signs, and every buffer is wiped. It
     * throws; the caller records the message into [state] and answers null, as every other signer here does.
     *
     * Nothing is sent and nothing is recorded — the caller decides whether a submission happens.
     */
    private suspend fun <T> withVerifiedOwner(
        chainOwner: String,
        listingOwner: String?,
        chainLabel: String,
        subject: String,
        block: suspend (seed: ByteArray, publicKeyHex: String) -> T,
    ): T {
        val seed = activeSeed?.copyOf() ?: throw IllegalStateException("The wallet is locked.")
        return try {
            withContext(Dispatchers.Default) {
                val publicKey = NativeDilithium.publicKey(seed)
                try {
                    val publicKeyHex = GameEventSigner.toHex(publicKey)
                    // The address is derived from the key, exactly as the node derives it: the app never claims an
                    // identity it holds no key for, and the service derives it again rather than believing this.
                    val addressBytes = NativeDilithium.sha3_256(publicKey)
                    val address = try {
                        GameEventSigner.toHex(addressBytes)
                    } finally {
                        addressBytes.fill(0)
                    }
                    AdminProofSigner.requireOwnerRoles(address, chainOwner, listingOwner, chainLabel, subject)
                    block(seed, publicKeyHex)
                } finally {
                    publicKey.fill(0)
                }
            }
        } finally {
            seed.fill(0)
        }
    }

    /**
     * Records that the owner used the wallet. Called on navigation and on every signing path, so an
     * unlocked session that does nothing for [IdleSession.timeoutMillis] locks itself rather than
     * holding the seed in memory indefinitely.
     */
    fun recordInteraction() {
        if (state.unlocked) idleSession.record(System.currentTimeMillis())
    }

    /**
     * Locks the wallet if it has been unlocked and unused for the idle timeout. Returns true when it
     * locked, so a caller can tell "still unlocked" from "locked just now".
     */
    fun lockIfIdle(nowMillis: Long = System.currentTimeMillis()): Boolean {
        if (!state.unlocked) {
            idleSession.clear()
            return false
        }
        if (idleSession.elapsedMillis(nowMillis) == null) {
            // First poll after unlocking: start the clock rather than reporting an ancient session.
            idleSession.record(nowMillis)
            return false
        }
        if (!idleSession.shouldLock(nowMillis)) return false
        lock()
        return true
    }

    fun lock() {
        operationGeneration++
        idleSession.clear()
        activeSeed?.fill(0)
        activeSeed = null
        state = state.copy(
            unlocked = false,
            sessionEpoch = state.sessionEpoch + 1,
            feeEstimate = null,
            recipientInput = "",
            amountInput = "",
            isBusy = false,
            isSubmitting = false,
            notice = null,
        )
    }

    /**
     * The screen went off while the app was still started. Lock now rather than waiting for `ON_STOP`,
     * and drop the idle clock so a stale session cannot be resumed by the score on the way back.
     */
    fun onScreenOff() {
        if (state.unlocked) {
            lock()
        } else {
            idleSession.clear()
        }
    }

    fun dismissNotice() { state = state.copy(notice = null) }
    fun clearError() { state = state.copy(error = null) }

    private fun assertGeneration(expected: Long) {
        check(expected == operationGeneration) { "The wallet was locked before this operation completed." }
    }

    private fun activateSeed(seed: ByteArray, wallet: StoredWallet) {
        activeSeed?.fill(0)
        activeSeed = seed
        state = state.copy(
            storedWallet = wallet,
            unlocked = true,
            account = null,
            history = emptyList(),
            historyAvailable = false,
            historyComplete = false,
            feeEstimate = null,
            recipientInput = "",
            amountInput = "",
            error = null,
        )
    }

    private suspend fun runBusy(block: suspend () -> Unit) {
        state = state.copy(isBusy = true, error = null)
        try {
            block()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            state = state.copy(error = error.message ?: "The wallet operation could not be completed.")
        } finally {
            state = state.copy(isBusy = false)
        }
    }

    private fun normalizeAddress(value: String): String = value.trim().removePrefix("0x").removePrefix("0X").lowercase(Locale.ROOT)

    private fun parseUltraAmount(value: String): Long {
        val trimmed = value.trim()
        require(trimmed.matches(Regex("^(0|[1-9][0-9]*)(\\.[0-9]{1,6})?$"))) { "Enter an amount with up to six decimal places." }
        val pieces = trimmed.split('.')
        val whole = pieces[0].toLongOrNull() ?: throw IllegalArgumentException("Amount is too large.")
        val fractional = if (pieces.size == 1) 0L else pieces[1].padEnd(ULTRA_DECIMALS, '0').toLong()
        val baseUnits = Math.addExact(Math.multiplyExact(whole, ULTRA_BASE_UNITS), fractional)
        require(baseUnits in 1..ULTRA_MAX_TRANSFER) { "Amount must be greater than zero and within the transfer limit." }
        return baseUnits
    }

    private fun availableBalance(account: AccountSnapshot, records: List<TransactionRecord>): Long {
        val pendingOutflow = records.asSequence()
            .filter { it.status == TransactionStatus.Pending && it.sender == account.address }
            .fold(0L) { total, record -> Math.addExact(total, Math.addExact(record.amountBaseUnits, record.feeBaseUnits)) }
        return (account.balanceBaseUnits - pendingOutflow).coerceAtLeast(0)
    }

    companion object {
        /** An hour is long enough to play a game and well inside the service's 24-hour ceiling. */
        const val STAKE_LIFETIME_SECONDS = 3_600L

        private val ADDRESS_PATTERN = Regex("^[0-9a-f]{64}$")
    }
}
