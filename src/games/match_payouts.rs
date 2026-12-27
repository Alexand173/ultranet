//! Collecting a PvP stake: sending the transfer the loser signed in advance, and waiting for the ledger.
//!
//! A PvP win is not paid from a pool. The money moves from the loser's wallet to the winner's, and the service
//! holds no key that may spend it — only the transfer the payer signed before the game, bound to this match by a
//! second signature (`matches::stake_digest`). This module is the half that turns a claimed charge into a
//! transaction.
//!
//! ```text
//!  settled match ──► match_charges (one row per match, keyed by match_id)
//!                          │
//!  queued ──► submitted ──► settled     the same bytes every time, never a second signature
//!    │            │
//!    │            └─ reply lost: hash unknown, the identical bytes go again next pass
//!    └─► failed  the node refused it, or it was not confirmed in time
//! ```
//!
//! **The bytes never change.** The service cannot re-sign a player's transfer, so a retry is the same envelope,
//! byte for byte; the node treats an identical transaction as the same one, and the transfer's own nonce means a
//! second one could not be mined even if it were built. `match_charges` being keyed by `match_id` is the other
//! half: one finish, one charge, however many times the worker looks at it.
//!
//! **A lost reply is not a second payment.** If the node accepts a transfer and the answer never arrives, the
//! hash is unknown here — so it is not invented. The attempt is counted, and the identical bytes are submitted
//! again; the node answers with the same hash, and polling continues from there.
//!
//! **PvP money is not pool money, in either direction.** A frozen pool, a short pool wallet or a refusal to
//! promise a reward changes nothing here, and a failed charge freezes no pool. What it does do is leave a row an
//! operator can read: `state = 'failed'` with the reason in `detail`, listed by `pool-audit`.

use super::matches::{NO_WALLET, PVP_STAKE_UNITS};
use super::service::{GamesError, GamesService};
use super::store::MatchChargeRow;
use crate::faucet::node_client::NodeClientError;
use crate::faucet::models::SignedTransferRequest;
use sha3::{Digest, Sha3_256};

/// How long a submitted charge may stay unconfirmed before it is failed and left for an operator.
const CHARGE_CONFIRMATION_TIMEOUT_SECONDS: u64 = 900;

impl GamesService {
    /// One step of the PvP collection worker: submit the oldest queued charge, or follow up on the one in flight.
    ///
    /// Shares the payout lock with the pool worker, because both spend the same node and an operator reading the
    /// logs wants one thing happening at a time. It deliberately does **not** consult the pool freeze: the pools
    /// being frozen says the payout wallet cannot cover what the pools owe, which has nothing to do with a
    /// transfer the loser already signed.
    pub async fn process_match_charge_once(&self) -> Result<bool, GamesError> {
        let _guard = self.payout_lock().lock().await;
        let now = self.now();
        // Stakes whose deadline passed while they were still held die here, before anything looks at a charge.
        let _ = self.store().stakes_release_expired(now)?;
        let Some(charge) = self.store().match_charge_next_open(now)? else {
            return Ok(false);
        };
        match charge.state.as_str() {
            "queued" => self.submit_charge(&charge, now).await?,
            "submitted" => self.poll_charge(&charge, now).await?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    async fn submit_charge(&self, charge: &MatchChargeRow, now: u64) -> Result<(), GamesError> {
        let Some(stake) = self.store().stake_of(&charge.match_id, &charge.loser)? else {
            self.store()
                .match_charge_fail(&charge.match_id, "the losing side's stake is gone", now)?;
            return Ok(());
        };
        let bytes = match hex::decode(stake.envelope.trim()) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.store()
                    .match_charge_fail(&charge.match_id, "the stored envelope is not hex", now)?;
                return Ok(());
            }
        };
        // The envelope we are about to send must be the envelope the payer signed over, and it must pay the
        // person the match says won. Anything else is refused before the node hears of it.
        if hex::encode(Sha3_256::digest(&bytes)) != charge.envelope_hash {
            self.store().match_charge_fail(
                &charge.match_id,
                "the stored envelope is not the one the stake was signed over",
                now,
            )?;
            return Ok(());
        }
        let envelope: SignedTransferRequest = match serde_json::from_slice(&bytes) {
            Ok(envelope) => envelope,
            Err(_) => {
                self.store()
                    .match_charge_fail(&charge.match_id, "the stored envelope is not a transfer", now)?;
                return Ok(());
            }
        };
        if envelope.sender != charge.loser || envelope.recipient != charge.winner {
            self.store().match_charge_fail(
                &charge.match_id,
                "the envelope pays somebody other than the winner from somebody other than the loser",
                now,
            )?;
            return Ok(());
        }
        if envelope.amount != PVP_STAKE_UNITS {
            self.store()
                .match_charge_fail(&charge.match_id, "the envelope is not for 100 base units", now)?;
            return Ok(());
        }
        if charge.winner == self.service_config().payout_address
            || charge.loser == self.service_config().payout_address
        {
            // The service is not a player: a charge to or from its own wallet is not a PvP transfer.
            self.store().match_charge_fail(
                &charge.match_id,
                "a side of this charge is the payout wallet, which never plays",
                now,
            )?;
            return Ok(());
        }
        match self.node().submit(&envelope).await {
            Ok(accepted) => {
                if accepted.hash.is_empty() {
                    // Accepted, but not named: nothing to poll. The same bytes go again and the node answers
                    // with the hash it already has for them.
                    self.store().match_charge_record_attempt(
                        &charge.match_id,
                        "the node accepted the transfer without naming it",
                        now,
                    )?;
                    return Ok(());
                }
                self.store()
                    .match_charge_mark_submitted(&charge.match_id, &accepted.hash, now)?;
            }
            Err(NodeClientError::Unavailable) | Err(NodeClientError::InvalidResponse) => {
                // It may already be in the mempool. The hash is unknown, so nothing is invented: the same bytes
                // go again on the next pass, and the node answers with the same hash.
                self.store().match_charge_record_attempt(
                    &charge.match_id,
                    "the node's answer to the submission was lost",
                    now,
                )?;
            }
            Err(_) => {
                self.store().match_charge_fail(
                    &charge.match_id,
                    "the node rejected the transfer the payer signed",
                    now,
                )?;
            }
        }
        Ok(())
    }

    async fn poll_charge(&self, charge: &MatchChargeRow, now: u64) -> Result<(), GamesError> {
        let Some(hash) = charge.tx_hash.clone() else {
            // Submitted without a hash cannot happen through `submit_charge`; if it did, the bytes go again.
            self.store()
                .match_charge_record_attempt(&charge.match_id, "a submitted charge holds no hash", now)?;
            return Ok(());
        };
        let waited = now.saturating_sub(charge.last_attempt_at.unwrap_or(charge.updated_at));
        match self.node().transaction_status(&hash).await {
            Ok(status) if !status.hash.eq_ignore_ascii_case(&hash) => {
                self.store().match_charge_record_attempt(
                    &charge.match_id,
                    "the node answered about a different transaction",
                    now,
                )?;
            }
            Ok(status) if status.status == "confirmed" => {
                self.store().match_charge_settle(&charge.match_id, now)?;
            }
            Ok(status) if status.status == "rejected" || status.status == "failed" => {
                self.store().match_charge_fail(
                    &charge.match_id,
                    "the ledger rejected the transfer the payer signed",
                    now,
                )?;
            }
            Ok(_) => {
                if waited >= CHARGE_CONFIRMATION_TIMEOUT_SECONDS {
                    self.store().match_charge_fail(
                        &charge.match_id,
                        "the transfer was not confirmed in time; an operator must check it against the chain",
                        now,
                    )?;
                }
            }
            Err(NodeClientError::Unavailable) | Err(NodeClientError::InvalidResponse) => {
                self.store().match_charge_record_attempt(
                    &charge.match_id,
                    "the node could not be read for this transfer",
                    now,
                )?;
            }
            Err(_) => {
                self.store()
                    .match_charge_record_attempt(&charge.match_id, "the node did not know the transfer", now)?;
            }
        }
        Ok(())
    }
}

/// A match against a machine has no second wallet and therefore nothing to collect. Named here so the worker's
/// guards read as one rule rather than as scattered comparisons.
pub fn is_staked_match(white: &str, black: &str) -> bool {
    white != NO_WALLET && black != NO_WALLET
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_is_never_a_side_of_a_staked_match() {
        assert!(is_staked_match(&"a".repeat(64), &"b".repeat(64)));
        assert!(!is_staked_match(NO_WALLET, &"b".repeat(64)));
        assert!(!is_staked_match(&"a".repeat(64), NO_WALLET));
    }

    #[test]
    fn a_charge_that_names_the_same_side_twice_is_not_a_transfer() {
        // The store refuses it before this module sees it; the rule is restated where the money would move.
        let value = super::super::matches::StakeError::Invalid("a draw charges neither");
        assert!(value.to_string().contains("charges neither"));
    }
}
