//! The verifier modules the platform ships, as bytes.
//!
//! Each is built from source in `adapters/` by `scripts/build-adapters.sh` and committed here. The service
//! never trusts these bytes because they are in the repository: it recomputes the SHA3-256 of whatever it is
//! given, stores it under that hash, and honours only the hash an operator approved through
//! `GamesService::platform_approve_adapter`.
//!
//! There is **no** `intranet-games adapter-register` command and no HTTP route that approves an adapter today:
//! the CLI's commands are serve, check-config, status, audit, disable, enable, payouts, payout-resolve,
//! close-day and backup, and the approval lives on the service. An earlier version of this comment named a
//! command that does not exist; `docs/runbooks/games-service.md` §5.2 carries the real procedure. A test pins
//! each hash, so a changed module cannot slip in unnoticed.

/// UltraGrid's verifier: regenerates the day's puzzle from the chain, the date and the anchor root, then
/// replays the answer on it. Source: `adapters/grid-verifier`, which includes `src/ultragrid/mod.rs`.
pub const GRID_VERIFIER: &[u8] = include_bytes!("adapters/grid-verifier.wasm");

/// The ABI version each module declares, passed to `--adapter-version` when one is approved.
pub const GRID_ADAPTER_VERSION: u32 = 1;

/// UltraChess's verifier: replays a canonical `chess/v1` game with the same referee the intake uses, and reports the
/// plies it replayed and a digest over the final position. Source: `adapters/chess-referee`, which includes
/// `src/chess/mod.rs`.
pub const CHESS_REFEREE: &[u8] = include_bytes!("adapters/chess-referee.wasm");

/// The ABI version the Chess referee declares.
pub const CHESS_REFEREE_VERSION: u32 = 1;

/// Approves a verifier module for a game from its bytes: the module is validated as the runtime would validate it, its
/// SHA3-256 is taken, and the approval is recorded on the store.
///
/// This is the whole of the CLI's `approve-adapter` and the whole of the E2E test's approval step, so the two cannot
/// do different things. The bytes are checked **before** anything is written: a file the runtime would refuse can
/// never become a game's approved verifier, and the hash that gets recorded is the hash of a module that was accepted.
pub fn approve_module(
    store: &crate::games::store::GamesStore,
    game_id: &str,
    module: &[u8],
    adapter_version: u32,
    operator: &str,
    now: u64,
) -> Result<(crate::games::catalog::CatalogGame, [u8; 32]), crate::games::pools::PoolError> {
    let compiled = crate::games::adapter::AdapterModule::compile(
        module,
        crate::games::adapter::RuntimeLimits::default(),
    )
    .map_err(|error| {
        crate::games::pools::PoolError::Invalid(format!(
            "the module is not one the runtime accepts: {error}"
        ))
    })?;
    let hash = compiled.hash();
    let game = store.approve_adapter(game_id, &hash, adapter_version, operator, now)?;
    Ok((game, hash))
}
