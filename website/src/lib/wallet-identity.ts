/**
 * The identity of the unlocked key, kept as a value rather than read off a ref during render.
 *
 * The provider used to build its context value with `walletAddress: materialRef.current?.address`. A ref is not
 * reactive: that address refreshed only because some *other* state happened to change in the same update. A
 * second unlock while the provider was already `unlocked` changed the ref and nothing else — `setSessionState`
 * was called with the value it already held, so React skipped the render, the memo did not recompute, and the
 * page kept reporting the previous wallet while the key underneath was the new one. A challenge was then
 * requested for one address and signed with another.
 *
 * An identity is a plain value whose revision always advances, so two unlocks are never the same object even
 * when they are the same key. Stored in state, that is what makes React re-render and every consumer — the
 * displayed address, the wallet session, a cached read — see the key that is actually unlocked.
 */

export interface WalletIdentity {
  /** The address of the key currently held in memory. */
  readonly address: string;
  /** Advances on every unlock, so two unlocks of the same key are still two different identities. */
  readonly revision: number;
}

/** The identity after `address` is unlocked. Always a new value, even when the address is unchanged. */
export function identityAfterUnlock(previous: WalletIdentity | null, address: string): WalletIdentity {
  return { address, revision: (previous?.revision ?? 0) + 1 };
}
