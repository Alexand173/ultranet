package cc.ultranet.ultraverse.wallet

/**
 * The terms a stake is signed over, as the server states them — never as the phone computes them.
 *
 * A stake commits to a transfer with a timestamp and a deadline, and the node is what later decides whether that
 * transfer is still usable. A phone whose clock is five minutes fast would otherwise sign a transfer the node
 * considers stale before it is ever sent, and a phone whose clock is slow would sign one that outlives its
 * authorisation. So the base time is read from the node's own answer and travels here; the phone's clock is not
 * consulted, and the local check below is a courtesy that names an obviously dead term, not a proof of validity.
 */
internal data class PvpStakeTerms(
    /** The wallet's account nonce, from the node. */
    val accountNonce: Long,
    val fee: Long,
    val gasLimit: Long,
    val gasPrice: Long,
    /** The node's clock, in seconds, when these terms were read. The only `now` a stake may use. */
    val serverNowSeconds: Long,
    /** How long the transfer stays usable, from the server's clock. */
    val lifetimeSeconds: Long,
)

/**
 * The terms for one stake, or null when the node did not supply a clock.
 *
 * A missing clock is not a reason to fall back to the phone's: a timestamp nobody authoritative agreed to is a
 * transfer that may be refused on arrival, and signing one spends an authority for nothing.
 */
internal fun stakeTermsOf(
    snapshot: AccountSnapshot,
    estimate: FeeEstimate,
    serverNowSeconds: Long?,
    lifetimeSeconds: Long,
): PvpStakeTerms? {
    val now = serverNowSeconds ?: return null
    if (now <= 0L || lifetimeSeconds <= 0L) return null
    if (snapshot.nonce < 0L || estimate.feeBaseUnits < 0L || estimate.gasLimit <= 0L || estimate.gasPrice <= 0L) return null
    if (estimate.amountBaseUnits != GameEventSigner.STAKE_UNITS) return null
    return PvpStakeTerms(
        accountNonce = snapshot.nonce,
        fee = estimate.feeBaseUnits,
        gasLimit = estimate.gasLimit,
        gasPrice = estimate.gasPrice,
        serverNowSeconds = now,
        lifetimeSeconds = lifetimeSeconds,
    )
}
