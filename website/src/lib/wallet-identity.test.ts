import { describe, expect, it } from "vitest";
import { identityAfterUnlock } from "@/lib/wallet-identity";

/**
 * The provider's one job with identity: after an unlock, the value a consumer reads must be the key that is
 * unlocked. There is no jsdom here, so this asserts the value transition the render depends on — a new object
 * on every unlock — rather than the DOM. The defect this pins was exactly a transition that produced no new
 * value: swapping the key while the provider was already unlocked left the address behind.
 */

const WALLET_A = "a".repeat(64);
const WALLET_B = "b".repeat(64);

describe("the unlocked identity", () => {
  it("carries the address of the key that was unlocked", () => {
    expect(identityAfterUnlock(null, WALLET_A).address).toBe(WALLET_A);
  });

  it("is a new value on every unlock, even of the same key, so anything keyed on it recomputes", () => {
    const first = identityAfterUnlock(null, WALLET_A);
    const again = identityAfterUnlock(first, WALLET_A);
    expect(again).not.toBe(first);
    expect(again.address).toBe(first.address);
    expect(again.revision).toBe(first.revision + 1);
  });

  it("follows the key when the wallet is swapped while the provider stays unlocked", () => {
    const unlockedA = identityAfterUnlock(null, WALLET_A);
    const swappedToB = identityAfterUnlock(unlockedA, WALLET_B);
    expect(swappedToB.address).toBe(WALLET_B);
    expect(swappedToB).not.toBe(unlockedA);
  });

  it("follows the swap back, so returning to the first wallet is not a stale value either", () => {
    const a = identityAfterUnlock(null, WALLET_A);
    const b = identityAfterUnlock(a, WALLET_B);
    const backToA = identityAfterUnlock(b, WALLET_A);
    expect(backToA.address).toBe(WALLET_A);
    expect(backToA).not.toBe(b);
    expect(backToA.revision).toBe(3);
  });

  it("starts every identity chain at revision 1, never 0", () => {
    expect(identityAfterUnlock(null, WALLET_A).revision).toBe(1);
  });
});
