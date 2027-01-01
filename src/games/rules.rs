//! The rules of the games and of paying for them, as pure functions.
//!
//! Nothing here touches a database, a clock or the network, so every rule can be read, argued with
//! and tested on its own. The service applies [`decide`] inside one database transaction, so the
//! counters it reads and the reward it writes can never disagree.
//!
//! The numbers are `docs/ECONOMIC_ARCHITECTURE_V2.md` §5 (R4, R4b) applied to two games, and
//! `docs/GAMES_RULES_AND_PAYOUTS.md` explains each one. They are defaults: the operator may tighten
//! them from the environment, never silently loosen what the code enforces.

use crate::UltraBlockchain;

pub const GAME_GRID: &str = "grid";
pub const GAME_CHESS: &str = "chess";

/// The `item` a Grid day's own reward is recorded under. A level is `"0"`..`"9"`; this is the one receipt that
/// says the ten are done. It is not a level, so it is kept out of the day's results root.
pub const COMPLETION_ITEM: &str = "completion";

/// Where a game's proof comes from, which is what `/api/games/status` publishes as `verified`.
///
/// It is a property of the game, not of the deployment: no environment variable chooses it, because an
/// operator cannot make a proof exist that the code does not carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verification {
    /// The engine compiled into this binary decides the result. UltraGrid: `ultragrid::verify` re-derives
    /// the day's puzzle set from the anchor and replays the submitted answer against it, so every recorded
    /// result has a proof whether or not any registry row exists.
    ///
    /// A grid module does exist — `adapters::GRID_VERIFIER`, with its own `GRID_REGISTRY_ID` — but it is wired
    /// to the *shadow* gate, which runs a second opinion beside the engine and compares the two. That gate is
    /// not active (`shadow::GAMES_GRID_SHADOW_CAPABLE` is `false` and no producer exists), and even when it is,
    /// the engine's answer is the one recorded and paid: an approval for the grid identity can neither create
    /// nor withdraw the proof this variant names.
    NativeEngine,
    /// A WASM module judged the result, and the Verifier Registry has to have approved that module for this
    /// game's chain before its verdict counts. Ultra Chess.
    AdapterRegistry,
}

/// One game's reward terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamePolicy {
    pub game: &'static str,
    /// The AppChain this game's days are anchored to.
    pub chain_id: u32,
    /// Which source decides whether a result for this game is proved. See [`Verification`].
    pub verification: Verification,
    /// Base units credited for one rewarded win.
    pub reward_units: u64,
    /// Rewarded wins one address may collect per game per UTC day. Wins beyond it are still recorded.
    pub rewarded_per_address_per_day: u32,
    /// Rewarded wins this game may pay per UTC day, across all addresses.
    pub rewarded_per_day: u64,
    /// A game that does not pay still records every win and still anchors its day.
    pub pays: bool,
    /// The most a game's owner may promise for one Grid day. A platform ceiling, not an amount: the money a
    /// completion reserves comes from the approved pool policy, and this is what that policy may not exceed.
    /// Only Grid reads it today — its day pays once, for ten boards.
    pub completion_ceiling_units: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub grid: GamePolicy,
    pub chess: GamePolicy,
    /// Rewarded wins across every game per UTC day: the backstop whatever the number of games.
    pub rewarded_global_per_day: u64,
    /// Rewarded wins per client per UTC day. A flood limit, not an anti-farm rule: many phones share
    /// one carrier address, so this is deliberately far above the per-address limit.
    pub rewarded_per_client_per_day: u32,
    /// The smallest balance that may be withdrawn. The whole balance is paid, never a part.
    pub withdraw_min_units: u64,
    /// The most that may be queued for withdrawal per UTC day: defence in depth behind the wallet's
    /// own balance, so a bug cannot empty it in a day.
    pub payout_daily_cap_units: u64,
    /// Reward only addresses that exist on the chain (a balance or a transaction). Without it an
    /// attacker could mint unlimited fresh addresses and drain the day's budget.
    pub require_chain_presence: bool,
    pub chess_min_plies: u32,
    pub chess_max_plies: u32,
    /// Held back inside the payout wallet for network fees, which it pays on top of every payout. It is
    /// part of the solvency rule: rewards are promised only against what is left after it.
    pub payout_reserve_units: u64,
}

impl Policy {
    /// V2's standard parameters, with Grid's 10-unit test reward (R4b).
    ///
    /// **Chess is record-only here on purpose.** Its results are reported by the phone and the server
    /// cannot verify them (§2.2 of `GAMES_RULES_AND_PAYOUTS.md`), so paying for them is an opt-in that
    /// has to be written down, never a default: a configuration file missing one line must not be able
    /// to start paying for wins nobody proved. `GAMES_CHESS_PAYS=true` is the only thing that turns it
    /// on, and the rules review (§6, P1) records why it is off.
    ///
    /// **Chess has no default chain.** Which AppChain anchors chess is a deployment fact (Ultra Chess is
    /// #3; #2 is the Registry), so the caller must name it. A default here once pointed chess at the
    /// Registry's chain id; `GamesConfig` now refuses to start without `GAMES_CHESS_CHAIN_ID`.
    pub fn standard(chess_chain_id: u32) -> Policy {
        Policy {
            grid: GamePolicy {
                game: GAME_GRID,
                chain_id: 1,
                // UltraGrid's recorded answers are decided by the engine in this binary. The grid module that
                // exists serves the shadow gate, which only compares a second opinion against it.
                verification: Verification::NativeEngine,
                // A level does not pay. The day pays once, for all ten, from the game's own pool — which is why
                // the amount here is zero and the completion's amount comes from the approved policy instead.
                reward_units: 0,
                // After the change one "rewarded" row a day for Grid is the completion, and there is one of them.
                rewarded_per_address_per_day: 1,
                rewarded_per_day: 2_000,
                pays: true,
                completion_ceiling_units: 30,
            },
            chess: GamePolicy {
                game: GAME_CHESS,
                chain_id: chess_chain_id,
                // The referee's verdict counts only once the registry has approved that module on this chain.
                verification: Verification::AdapterRegistry,
                reward_units: 100,
                // Ten a day: the approved economic decision, and exactly `MAX_REWARDED_PER_ADDRESS_PER_DAY`, so it
                // is the most this figure may be. A pool-paid game is limited by its approved pool policy rather
                // than by this number (`decide` answers an AdapterRegistry game before the counters), so this is
                // what the status output and the legacy balance path report — it has to agree with the policy.
                rewarded_per_address_per_day: 10,
                // Twenty a day, not 200: the approved game-wide limit is 2,000 base units, and at 100 units a win
                // that is twenty rewards. The 200 was the review's ceiling for a game nobody could verify (§6, P1);
                // with a verifier and a funded pool as the binding limit, this states the decided number instead of
                // ten times it. Note what twenty means: two players who each take their ten exhaust the day.
                rewarded_per_day: 20,
                pays: false,
                // Nothing: chess pays per result, so it has no completion to bound.
                completion_ceiling_units: 0,
            },
            rewarded_global_per_day: 20_000,
            rewarded_per_client_per_day: 30,
            withdraw_min_units: 100,
            payout_daily_cap_units: 200_000,
            require_chain_presence: true,
            chess_min_plies: 10,
            chess_max_plies: 600,
            payout_reserve_units: 1_000,
        }
    }

    /// The same rules with chess paying. Used by tests of the paid path, and it is the shape an
    /// operator takes on the day P1 is revisited — one function call, so the fact that it was a
    /// deliberate choice is in the code that chose it.
    pub fn with_chess_paying(mut self) -> Policy {
        self.chess.pays = true;
        self
    }

    pub fn game(&self, game: &str) -> Option<&GamePolicy> {
        match game {
            GAME_GRID => Some(&self.grid),
            GAME_CHESS => Some(&self.chess),
            _ => None,
        }
    }
}

/// What has already been rewarded today, read inside the same transaction that writes the new win.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub address_in_game: u32,
    pub game: u64,
    pub global: u64,
    pub client: u32,
}

/// What the payout wallet can cover, read at the moment a reward is decided.
///
/// A balance is a promise. The service never credits one it could not pay: a reward is granted only if
/// everything already owed, plus this reward, plus a reserve for fees, still fits inside the payout
/// wallet. Without this the daily ceilings (which are rates) could outrun a small pool, and players
/// would see money they could not withdraw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Solvency {
    /// The payout wallet's balance on the chain, in base units.
    pub pool_units: u64,
    /// Credited and not yet paid, across every address (reserved payouts included).
    pub outstanding_units: u64,
    /// Held back for network fees, which the wallet pays on top of every payout.
    pub reserve_units: u64,
}

impl Solvency {
    /// Whether `reward` more can be promised without promising more than the wallet holds.
    pub fn covers(&self, reward: u64) -> bool {
        self.outstanding_units
            .checked_add(reward)
            .and_then(|owed| owed.checked_add(self.reserve_units))
            .is_some_and(|needed| needed <= self.pool_units)
    }

    /// A pool large enough that it never limits anything. For tests of the other rules only.
    #[cfg(test)]
    pub fn unlimited() -> Solvency {
        Solvency {
            pool_units: u64::MAX / 4,
            outstanding_units: 0,
            reserve_units: 0,
        }
    }
}

/// Why a win was recorded without a reward. Every one of these still counts as a win and is anchored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedReason {
    /// The game is not paying (switched off, or not yet).
    NotPaying,
    /// The address has no balance and no transaction history on the chain.
    NotOnChain,
    AddressLimit,
    ClientLimit,
    GameLimit,
    GlobalLimit,
    /// The payout wallet could not cover this reward on top of everything already owed.
    PoolLow,
    /// A Grid level, on its own. The boards are ten and the day pays once, at the end: a single level is
    /// recorded so the day can be read back, and it is worth nothing by itself.
    LevelsDoNotPay,
    /// A result for a game whose verdicts only an approved module may give, and no module judged this one.
    /// A phone's report is recorded — it is a claim about a game somebody played — and it is worth nothing.
    Unverified,
    /// A result that settles a match the two players staked. The loser's stake is the winner's payout, so the
    /// pool would be paying a second time for one game. The receipt is verified and worth nothing here, which is
    /// the difference between "nobody judged this" and "somebody already paid for it".
    MatchWasStaked,
}

impl RecordedReason {
    pub fn code(self) -> &'static str {
        match self {
            RecordedReason::NotPaying => "not_paying",
            RecordedReason::NotOnChain => "not_on_chain",
            RecordedReason::AddressLimit => "address_daily_limit",
            RecordedReason::ClientLimit => "client_daily_limit",
            RecordedReason::GameLimit => "game_daily_limit",
            RecordedReason::GlobalLimit => "global_daily_limit",
            RecordedReason::PoolLow => "pool_low",
            RecordedReason::LevelsDoNotPay => "levels_do_not_pay",
            RecordedReason::Unverified => "unverified",
            RecordedReason::MatchWasStaked => "match_staked",
        }
    }

    pub fn from_code(code: &str) -> Option<RecordedReason> {
        Some(match code {
            "not_paying" => RecordedReason::NotPaying,
            "not_on_chain" => RecordedReason::NotOnChain,
            "address_daily_limit" => RecordedReason::AddressLimit,
            "client_daily_limit" => RecordedReason::ClientLimit,
            "game_daily_limit" => RecordedReason::GameLimit,
            "global_daily_limit" => RecordedReason::GlobalLimit,
            "pool_low" => RecordedReason::PoolLow,
            "levels_do_not_pay" => RecordedReason::LevelsDoNotPay,
            "unverified" => RecordedReason::Unverified,
            "match_staked" => RecordedReason::MatchWasStaked,
            _ => return None,
        })
    }

    /// Words for the screen. They say what happened and do not apologise or promise.
    pub fn message(self) -> &'static str {
        match self {
            RecordedReason::NotPaying => "This game is not paying rewards right now. Your win is recorded.",
            RecordedReason::NotOnChain => {
                "Rewards go to addresses that exist on the chain. This address has no balance or history yet. Your win is recorded."
            }
            RecordedReason::AddressLimit => {
                "You have collected today's rewarded wins for this game. Your win is recorded."
            }
            RecordedReason::ClientLimit => "Too many rewarded wins came from this connection today. Your win is recorded.",
            RecordedReason::GameLimit => "This game has paid its rewards for today. Your win is recorded.",
            RecordedReason::GlobalLimit => "All games have paid their rewards for today. Your win is recorded.",
            RecordedReason::PoolLow => {
                "The rewards pool is low, so rewards are paused until it is topped up. Your win is recorded."
            }
            RecordedReason::LevelsDoNotPay => {
                "A level does not pay on its own: the day pays once, when all ten boards are done. This win is recorded."
            }
            RecordedReason::Unverified => {
                "This game pays only for results a verifier judged. This result was recorded without one."
            }
            RecordedReason::MatchWasStaked => {
                "This match was staked: the loser's 100 units are the winner's payout, so the pool pays nothing on top. This win is recorded."
            }
        }
    }
}

/// What a recorded win is, as the reward rule sees it.
///
/// Grid needs three shapes and the others need one. A level is the only result that is deliberately worth
/// nothing: it is recorded so the day can be read back and anchored, and the money for a finished day is a
/// single reservation from the game's pool ([`completion_gate`]). Everything else — a chess result, a match,
/// an event — is a result the per-result rule ([`decide`]) applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinKind {
    Level,
    Completion,
    Result,
}

/// Decide the reward for one recorded win, by what kind of win it is.
///
/// A level is answered before every other check, because it is not a question of limits or solvency: it never
/// pays, whether the day is open, whether the wallet is on chain, and whether the pool is full. A completion
/// does not come here at all — its amount is the approved policy's, and it is reserved from the pool rather
/// than credited to a balance (see `pools::reserve_in`), so asking this function about one is a programming
/// error and is rejected as such.
pub fn decide_win(
    policy: &Policy,
    game: &GamePolicy,
    counters: &Counters,
    on_chain: bool,
    solvency: &Solvency,
    kind: WinKind,
    verified: bool,
) -> Verdict {
    match kind {
        WinKind::Level => Verdict::Recorded(RecordedReason::LevelsDoNotPay),
        // A game whose verdicts only an approved module may give pays only when one gave it. The order matters:
        // a game switched off says "not paying" rather than blaming the player's result, and only a paying game
        // reaches the question of who judged it.
        WinKind::Result if game.pays && game.verification == Verification::AdapterRegistry && !verified => {
            Verdict::Recorded(RecordedReason::Unverified)
        }
        WinKind::Result => decide(policy, game, counters, on_chain, solvency),
        WinKind::Completion => {
            debug_assert!(false, "a completion is reserved from the pool, not decided here");
            Verdict::Recorded(RecordedReason::NotPaying)
        }
    }
}

/// The gates a completion must pass before the pool is asked for money.
///
/// Separate from [`decide`] because the amount is not a rule: it is the approved policy's `reward_units`, and
/// whether it can be paid is `pools::reserve_in`'s question. What is left here is everything the platform
/// decides about *who* may be paid at all — the game's switch, the address being real, the per-client flood
/// limit and the global daily backstop. The per-player and per-game daily limits are the policy's, and the
/// reservation enforces them where the money moves.
pub fn completion_gate(policy: &Policy, game: &GamePolicy, counters: &Counters, on_chain: bool) -> Result<(), RecordedReason> {
    if !game.pays {
        return Err(RecordedReason::NotPaying);
    }
    if policy.require_chain_presence && !on_chain {
        return Err(RecordedReason::NotOnChain);
    }
    if counters.client >= policy.rewarded_per_client_per_day {
        return Err(RecordedReason::ClientLimit);
    }
    if counters.global >= policy.rewarded_global_per_day {
        return Err(RecordedReason::GlobalLimit);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Rewarded { units: u64 },
    Recorded(RecordedReason),
}

/// Decide the reward for one verified win. The order is part of the rule: it fixes which reason a
/// player is told when several apply.
pub fn decide(
    policy: &Policy,
    game: &GamePolicy,
    counters: &Counters,
    on_chain: bool,
    solvency: &Solvency,
) -> Verdict {
    if !game.pays {
        return Verdict::Recorded(RecordedReason::NotPaying);
    }
    if policy.require_chain_presence && !on_chain {
        return Verdict::Recorded(RecordedReason::NotOnChain);
    }
    // A game whose results only an approved module may give pays from its own pool, and there the approved
    // policy is the only limit. The counters below are the platform's older answer to money it pays out of a
    // shared balance: a per-address cap, a per-game cap, a global backstop and a solvency test against the
    // legacy balance. Applying them here as well would refuse a win the policy allows — and would do it for a
    // balance the result never touches. `pools::reserve_in` applies the policy's own per-player and per-game
    // limits and asks the pool for the money, in the transaction that creates the promise. What the platform
    // still decides, above this point, is *who* may be paid at all.
    if game.verification == Verification::AdapterRegistry {
        return Verdict::Rewarded {
            units: game.reward_units,
        };
    }
    if counters.address_in_game >= game.rewarded_per_address_per_day {
        return Verdict::Recorded(RecordedReason::AddressLimit);
    }
    if counters.client >= policy.rewarded_per_client_per_day {
        return Verdict::Recorded(RecordedReason::ClientLimit);
    }
    if counters.game >= game.rewarded_per_day {
        return Verdict::Recorded(RecordedReason::GameLimit);
    }
    if counters.global >= policy.rewarded_global_per_day {
        return Verdict::Recorded(RecordedReason::GlobalLimit);
    }
    if !solvency.covers(game.reward_units) {
        return Verdict::Recorded(RecordedReason::PoolLow);
    }
    Verdict::Rewarded {
        units: game.reward_units,
    }
}

/// The network fee for a payout of `amount` base units: the node's own rule, so the service never
/// disagrees with it. It is paid by the payout wallet, never by the player.
pub fn payout_fee(amount_units: u64) -> u64 {
    UltraBlockchain::minimum_transfer_fee(amount_units)
}

/// `0.000010` for 10 base units: six decimals, no rounding, for logs and receipts.
pub fn format_units(units: u64) -> String {
    format!("{}.{:06}", units / 1_000_000, units % 1_000_000)
}

/// The chess chain the tests use: Ultra Chess's real identity, never the Registry's (#2).
#[cfg(test)]
pub const TEST_CHESS_CHAIN_ID: u32 = 3;

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> Policy {
        Policy::standard(TEST_CHESS_CHAIN_ID)
    }

    /// A game that pays per result — the shape the ordering and arithmetic rules below are about.
    ///
    /// Grid is no longer that shape: a level is worth nothing and the finished day pays once from the game's own
    /// pool (`completion_gate`). Testing the per-result rule against Grid's zero would only ever prove that
    /// zero is zero, so the fixture names the thing the rule is for.
    const PAID: GamePolicy = GamePolicy {
        game: GAME_GRID,
        chain_id: 1,
        verification: Verification::NativeEngine,
        reward_units: 10,
        rewarded_per_address_per_day: 3,
        rewarded_per_day: 2_000,
        pays: true,
        completion_ceiling_units: 30,
    };

    fn grid(_policy: &Policy) -> &'static GamePolicy {
        &PAID
    }

    #[test]
    fn a_fresh_on_chain_address_is_rewarded_the_games_amount() {
        let policy = policy();
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &Counters::default(),
                true,
                &Solvency::unlimited()
            ),
            Verdict::Rewarded { units: 10 }
        );
        let paying = policy.with_chess_paying();
        assert_eq!(
            decide(
                &paying,
                &paying.chess,
                &Counters::default(),
                true,
                &Solvency::unlimited()
            ),
            Verdict::Rewarded { units: 100 }
        );
    }

    #[test]
    fn chess_is_record_only_until_something_says_otherwise() {
        // The point of the default: an unconfigured installation records chess and pays nothing.
        let policy = policy();
        assert!(policy.grid.pays);
        assert!(!policy.chess.pays, "chess must be opt-in, not opt-out");
        assert_eq!(
            decide(
                &policy,
                &policy.chess,
                &Counters::default(),
                true,
                &Solvency::unlimited()
            ),
            Verdict::Recorded(RecordedReason::NotPaying)
        );
        // Turning it on is one named act, and the reward is then exactly R4's number.
        let paying = policy.with_chess_paying();
        assert!(paying.chess.pays);
        assert_eq!(
            decide(
                &paying,
                &paying.chess,
                &Counters::default(),
                true,
                &Solvency::unlimited()
            ),
            Verdict::Rewarded { units: 100 }
        );
    }

    #[test]
    fn the_standard_numbers_are_the_ones_the_architecture_ratifies() {
        let policy = policy();
        assert_eq!(
            policy.grid.reward_units, 0,
            "a level pays nothing: the day pays once, from the game's pool"
        );
        assert_eq!(
            policy.grid.rewarded_per_address_per_day, 1,
            "one finished day a day"
        );
        assert_eq!(
            policy.grid.completion_ceiling_units, 30,
            "the platform's ceiling on what one finished day may promise"
        );
        assert_eq!(policy.chess.reward_units, 100, "R4: the standard reward");
        assert_eq!(
            policy.chess.rewarded_per_address_per_day,
            crate::games::config::MAX_REWARDED_PER_ADDRESS_PER_DAY,
            "the approved ten a day, which is also the platform's ceiling on it"
        );
        assert_eq!(policy.grid.rewarded_per_day, 2_000);
        assert_eq!(
            policy.chess.rewarded_per_day, 20,
            "2,000 base units a day at 100 a win: the approved game-wide limit, not ten times it"
        );
        assert_eq!(policy.rewarded_global_per_day, 20_000);
        assert_eq!(policy.withdraw_min_units, 100);
    }

    #[test]
    fn the_third_win_is_rewarded_and_the_fourth_is_only_recorded() {
        let policy = policy();
        let counters = |n| Counters {
            address_in_game: n,
            ..Counters::default()
        };
        for already in 0..3 {
            assert!(matches!(
                decide(
                    &policy,
                    grid(&policy),
                    &counters(already),
                    true,
                    &Solvency::unlimited()
                ),
                Verdict::Rewarded { .. }
            ));
        }
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &counters(3),
                true,
                &Solvency::unlimited()
            ),
            Verdict::Recorded(RecordedReason::AddressLimit)
        );
    }

    #[test]
    fn each_cap_stops_payment_but_never_recording() {
        let policy = policy();
        let cases = [
            (
                Counters {
                    client: 30,
                    ..Counters::default()
                },
                RecordedReason::ClientLimit,
            ),
            (
                Counters {
                    game: 2_000,
                    ..Counters::default()
                },
                RecordedReason::GameLimit,
            ),
            (
                Counters {
                    global: 20_000,
                    ..Counters::default()
                },
                RecordedReason::GlobalLimit,
            ),
        ];
        for (counters, reason) in cases {
            assert_eq!(
                decide(
                    &policy,
                    grid(&policy),
                    &counters,
                    true,
                    &Solvency::unlimited()
                ),
                Verdict::Recorded(reason)
            );
        }
    }

    #[test]
    fn an_address_that_is_not_on_the_chain_is_recorded_not_paid() {
        let policy = policy();
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &Counters::default(),
                false,
                &Solvency::unlimited()
            ),
            Verdict::Recorded(RecordedReason::NotOnChain)
        );
        // Switching the gate off is an explicit operator choice, and then presence does not matter.
        let mut open = policy.clone();
        open.require_chain_presence = false;
        assert!(matches!(
            decide(
                &open,
                grid(&open),
                &Counters::default(),
                false,
                &Solvency::unlimited()
            ),
            Verdict::Rewarded { .. }
        ));
    }

    #[test]
    fn a_game_that_does_not_pay_still_records() {
        let mut policy = policy();
        policy.chess.pays = false;
        assert_eq!(
            decide(
                &policy,
                &policy.chess,
                &Counters::default(),
                true,
                &Solvency::unlimited()
            ),
            Verdict::Recorded(RecordedReason::NotPaying)
        );
        assert!(matches!(
            decide(
                &policy,
                &policy.grid,
                &Counters::default(),
                true,
                &Solvency::unlimited()
            ),
            Verdict::Rewarded { .. }
        ));
    }

    #[test]
    fn when_several_limits_apply_the_player_is_told_the_first_in_a_fixed_order() {
        let policy = policy();
        let everything = Counters {
            address_in_game: 3,
            game: 2_000,
            global: 20_000,
            client: 30,
        };
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &everything,
                true,
                &Solvency::unlimited()
            ),
            Verdict::Recorded(RecordedReason::AddressLimit)
        );
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &everything,
                false,
                &Solvency::unlimited()
            ),
            Verdict::Recorded(RecordedReason::NotOnChain)
        );
    }

    #[test]
    fn reason_codes_round_trip() {
        for reason in [
            RecordedReason::NotPaying,
            RecordedReason::NotOnChain,
            RecordedReason::AddressLimit,
            RecordedReason::ClientLimit,
            RecordedReason::GameLimit,
            RecordedReason::GlobalLimit,
            RecordedReason::PoolLow,
            RecordedReason::LevelsDoNotPay,
            RecordedReason::Unverified,
        ] {
            assert_eq!(RecordedReason::from_code(reason.code()), Some(reason));
            assert!(!reason.message().is_empty());
        }
        assert_eq!(RecordedReason::from_code("nonsense"), None);
    }

    #[test]
    fn a_level_is_never_paid_whatever_the_day_looks_like() {
        let policy = policy();
        let broke = Solvency { pool_units: 0, outstanding_units: 0, reserve_units: 0 };
        let at_limit = Counters { address_in_game: 9, ..Counters::default() };
        for (counters, on_chain, solvency) in [
            (Counters::default(), true, Solvency::unlimited()),
            (Counters::default(), false, Solvency::unlimited()),
            (Counters::default(), true, broke),
            (at_limit, true, Solvency::unlimited()),
        ] {
            assert_eq!(
                decide_win(&policy, grid(&policy), &counters, on_chain, &solvency, WinKind::Level, true),
                Verdict::Recorded(RecordedReason::LevelsDoNotPay),
                "a level pays nothing, whatever the limits or the pool say"
            );
        }
    }

    #[test]
    fn a_result_no_verifier_judged_is_recorded_and_never_paid() {
        // Chess is the game this is about: its results come from the phone, and an approved referee is what turns a
        // claim into a proof. Until one judges it, a paying chess game pays nothing — and says so.
        let paying = policy().with_chess_paying();
        let judged = |verified| {
            decide_win(
                &paying,
                &paying.chess,
                &Counters::default(),
                true,
                &Solvency::unlimited(),
                WinKind::Result,
                verified,
            )
        };
        assert_eq!(
            judged(false),
            Verdict::Recorded(RecordedReason::Unverified),
            "a reported win nobody judged is a claim, not a reward"
        );
        assert_eq!(judged(true), Verdict::Rewarded { units: 100 });

        // Switched off, the game says it is not paying rather than blaming the player's result for it.
        let closed = policy();
        assert_eq!(
            decide_win(
                &closed,
                &closed.chess,
                &Counters::default(),
                true,
                &Solvency::unlimited(),
                WinKind::Result,
                false,
            ),
            Verdict::Recorded(RecordedReason::NotPaying)
        );

        // Grid is judged by the engine in this binary, so nothing outside it can make a Grid win unverified.
        assert_eq!(
            decide_win(
                &paying,
                grid(&paying),
                &Counters::default(),
                true,
                &Solvency::unlimited(),
                WinKind::Result,
                false,
            ),
            Verdict::Rewarded { units: 10 },
            "a native engine's verdict needs nobody's approval"
        );
    }

    #[test]
    fn a_completion_is_gated_by_the_platform_before_its_pool_is_asked() {
        let policy = policy();
        let open = Counters::default();
        assert!(completion_gate(&policy, grid(&policy), &open, true).is_ok());
        assert_eq!(
            completion_gate(&policy, grid(&policy), &open, false),
            Err(RecordedReason::NotOnChain)
        );
        let mut off = policy.clone();
        off.grid.pays = false;
        // The fixture helper is a paying game by design, so this one is asked about the policy's own record.
        assert_eq!(
            completion_gate(&off, &off.grid, &open, true),
            Err(RecordedReason::NotPaying)
        );
        let busy = Counters {
            client: policy.rewarded_per_client_per_day,
            ..Counters::default()
        };
        assert_eq!(
            completion_gate(&policy, grid(&policy), &busy, true),
            Err(RecordedReason::ClientLimit)
        );
        let flood = Counters {
            global: policy.rewarded_global_per_day,
            ..Counters::default()
        };
        assert_eq!(
            completion_gate(&policy, grid(&policy), &flood, true),
            Err(RecordedReason::GlobalLimit)
        );
    }

    #[test]
    fn a_reward_is_promised_only_if_the_wallet_can_cover_everything_already_owed() {
        let policy = policy();
        let pool = |pool_units, outstanding_units| Solvency {
            pool_units,
            outstanding_units,
            reserve_units: 1_000,
        };
        // 1,100 in the wallet, 1,000 held for fees: exactly 100 units of promises fit.
        assert!(
            matches!(
                decide(
                    &policy,
                    grid(&policy),
                    &Counters::default(),
                    true,
                    &pool(1_100, 90)
                ),
                Verdict::Rewarded { units: 10 }
            ),
            "90 owed + 10 new = 100 fits"
        );
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &Counters::default(),
                true,
                &pool(1_100, 91)
            ),
            Verdict::Recorded(RecordedReason::PoolLow),
            "91 owed + 10 new = 101 does not"
        );
        // An empty wallet promises nothing, even to the first winner.
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &Counters::default(),
                true,
                &pool(0, 0)
            ),
            Verdict::Recorded(RecordedReason::PoolLow)
        );
        // A wallet smaller than the reserve alone promises nothing either.
        assert_eq!(
            decide(
                &policy,
                grid(&policy),
                &Counters::default(),
                true,
                &pool(999, 0)
            ),
            Verdict::Recorded(RecordedReason::PoolLow)
        );
    }

    #[test]
    fn a_rule_the_player_can_act_on_is_reported_before_the_pool() {
        let policy = policy();
        let broke = Solvency {
            pool_units: 0,
            outstanding_units: 0,
            reserve_units: 1_000,
        };
        let at_limit = Counters {
            address_in_game: 3,
            ..Counters::default()
        };
        assert_eq!(
            decide(&policy, grid(&policy), &at_limit, true, &broke),
            Verdict::Recorded(RecordedReason::AddressLimit)
        );
        assert_eq!(
            decide(&policy, grid(&policy), &Counters::default(), false, &broke),
            Verdict::Recorded(RecordedReason::NotOnChain)
        );
    }

    #[test]
    fn solvency_arithmetic_cannot_overflow_into_a_yes() {
        let near_max = Solvency {
            pool_units: u64::MAX,
            outstanding_units: u64::MAX,
            reserve_units: 1_000,
        };
        assert!(!near_max.covers(10));
    }

    #[test]
    fn the_payout_fee_is_the_nodes_rule() {
        // 1 % with a floor of one unit: the arithmetic in V2 §5.4.
        assert_eq!(payout_fee(100), 1);
        assert_eq!(payout_fee(99), 1);
        assert_eq!(payout_fee(1_000), 10);
        assert_eq!(payout_fee(10), 1);
    }

    #[test]
    fn units_format_with_six_decimals_and_no_rounding() {
        assert_eq!(format_units(10), "0.000010");
        assert_eq!(format_units(100), "0.000100");
        assert_eq!(format_units(1_000_000), "1.000000");
        assert_eq!(format_units(1_209_981_001), "1209.981001");
    }

    #[test]
    fn the_worst_a_single_address_can_earn_in_a_day_is_small_and_known() {
        let policy = policy();
        // One finished day, at the platform's ceiling, once — the same 30 units the three per-level rewards used
        // to produce, so the change moves when Grid pays without moving how much it can.
        let grid_max = policy.grid.completion_ceiling_units * policy.grid.rewarded_per_address_per_day as u64;
        assert_eq!(grid_max, 30);
        // As shipped an address can be credited 30 base units a day, because chess pays nothing until
        // it is turned on. Reporting a prize it would not pay would be the lie here.
        assert!(!policy.chess.pays);
        assert_eq!(format_units(grid_max), "0.000030");
        // If P1 is revisited, the ceiling on one address is 30 + 1,000 = 1,030 units and no more: ten chess wins
        // at 100 units is the approved daily limit for a player, and it is still a token sum (0.001030 `$ULTRA`).
        let paying = policy.with_chess_paying();
        let chess_max =
            paying.chess.reward_units * paying.chess.rewarded_per_address_per_day as u64;
        assert_eq!(chess_max, 1_000);
        assert_eq!(format_units(grid_max + chess_max), "0.001030");
    }

    #[test]
    fn the_games_daily_ceilings_fit_inside_the_global_one() {
        let policy = policy();
        assert!(
            policy.grid.rewarded_per_day + policy.chess.rewarded_per_day
                <= policy.rewarded_global_per_day
        );
    }
}
