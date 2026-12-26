package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.AppChainAnchorRecord
import cc.ultranet.ultraverse.data.AppChainGateway
import cc.ultranet.ultraverse.data.AppChainLedger
import cc.ultranet.ultraverse.data.AppChainSubmission
import cc.ultranet.ultraverse.data.AppChainTerms
import cc.ultranet.ultraverse.wallet.AccountSnapshot
import cc.ultranet.ultraverse.wallet.FeeEstimate
import cc.ultranet.ultraverse.wallet.SignedAppChainTransaction
import cc.ultranet.ultraverse.wallet.SignedTransfer
import cc.ultranet.ultraverse.wallet.TransactionRecord
import cc.ultranet.ultraverse.wallet.ULTRA_DECIMALS
import cc.ultranet.ultraverse.wallet.ULTRA_GAS_LIMIT
import cc.ultranet.ultraverse.wallet.ULTRA_GAS_PRICE
import cc.ultranet.ultraverse.wallet.WalletApi

/**
 * Doubles for the PvP lobby tests: a node that never answers, and an AppChain gateway that refuses to make
 * believe. Declaring a match and staking it are signed statements, so neither test may touch the node — if the
 * controller tries, the failure says so rather than quietly reading a stub balance.
 */
internal class PvpSilentWalletApi : WalletApi {
    override fun account(address: String) = AccountSnapshot(
        address = address,
        balanceBaseUnits = 0,
        nonce = 0,
        decimals = ULTRA_DECIMALS,
        updatedAt = 0,
    )

    override fun history(address: String, limit: Int): List<TransactionRecord> = emptyList()

    override fun estimate(recipient: String, amount: Long) =
        FeeEstimate(recipient, amount, 10, ULTRA_GAS_LIMIT, ULTRA_GAS_PRICE, amount + 10)

    override fun submit(transfer: SignedTransfer): TransactionRecord =
        throw AssertionError("a declaration or a stake must not submit a transfer")

    override fun transactionStatus(hash: String): TransactionRecord =
        throw AssertionError("a declaration or a stake does not poll the node")

    /**
     * The node's clock, standing in for the `Date` header.
     *
     * Returning null here — the interface's default, meaning "the node sent no date" — made a stake's deadline
     * `1970 + an hour`, and the service refused it as expired. A double still has to answer the questions the real
     * node answers, and the time is one of them.
     */
    override fun serverTimeSeconds(): Long = System.currentTimeMillis() / 1_000L
}

internal object PvpUnusedGateway : AppChainGateway {
    override suspend fun appChainLedger(): AppChainLedger = AppChainLedger(
        terms = AppChainTerms(
            version = 5,
            recipient = "appchain",
            registerFeeBaseUnits = 10_000L,
            anchorFeeBaseUnits = 1_000L,
            transferFeeBaseUnits = 1_000L,
            activationHeight = 0L,
        ),
        chains = emptyList(),
    )

    override suspend fun appChainAnchors(chainId: Int, limit: Int, from: Long): List<AppChainAnchorRecord> =
        emptyList()

    override suspend fun submitAppChain(tx: SignedAppChainTransaction): AppChainSubmission =
        throw AssertionError("a stake is not an AppChain transaction")
}
