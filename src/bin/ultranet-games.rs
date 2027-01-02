//! `ultranet-games` — the Games Reward Service: checks answers, records wins and pays rewards. It holds
//! the payout key and **no chain owner's key**; days are anchored by asking the Records Service
//! (`ultranet-records`). Third-party games and the generic records API are served by that other process.
//!
//! ```text
//! ultranet-games serve            run the API, the payout worker and the daily anchor
//! ultranet-games check-config     validate the environment and credentials; no network, no listener
//! ultranet-games status           the state, the totals, the open payouts and the recent days
//! ultranet-games audit            re-derive every balance; exits 1 on any disagreement
//! ultranet-games pool-audit       every pool, its policy, the freeze state and the owed totals
//! ultranet-games pools-unfreeze --reason "..." --operator <64-hex>
//!                                 lift a freeze, once the wallet covers everything owed
//! ultranet-games catalog-history --game <grid|chess|32-hex id> [--action <a>] [--limit <n>]
//!                                 the catalog's audit history; read-only, needs no session
//! ultranet-games disable [--accepting] [--paying] --reason "..."     (no flag = both)
//! ultranet-games enable  [--accepting] [--paying]                    (no flag = both)
//! ultranet-games payouts          list unfinished payouts
//! ultranet-games payout-resolve --id <id> (--confirmed | --failed) --note "..."
//! ultranet-games close-day --game grid|chess --date YYYY-MM-DD    (asks the Records Service to anchor)
//! ultranet-games backup --to /var/backups/ultranet-games/games-YYYYMMDD.db
//!
//! ultranet-games checkpoint-policy --game <id> --chain <id> --threshold <n> --interval <seconds> [--disable]
//! ultranet-games checkpoint-list [--game <id>]
//! ultranet-games checkpoint-build                 one pass: build, submit, settle
//! ultranet-games checkpoint-resolve --game <id> --number <n> --not-submitted --note "..."
//! ```
//!
//! Only `serve`, `check-config` and `close-day` read credentials or touch the network. The rest open
//! the database and nothing else, so an operator can inspect or pause a service that is misbehaving
//! without giving the tool any key.

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::watch;
use zeroize::Zeroizing;
use UltraNet::{
    faucet::{
        node_client::{NodeApi, NodeClient},
        signer::FaucetSigner,
    },
    games::{
        adapters,
        anchor::{Anchorer, RemoteAnchorer},
        api,
        chain::HttpChain,
        config::GamesConfig,
        hosting::Prober,
        identity,
        report,
        rules::format_units,
        service::{system_clock, GamesService},
        shadow::GAMES_GRID_SHADOW_CAPABLE,
        store::GamesStore,
    },
};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    let args: Vec<String> = env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("serve");
    let result = match command {
        "serve" => serve().await,
        "check-config" => check_config(),
        "status" => status(),
        "audit" => audit(),
        "catalog-history" => catalog_history(&args[1..]),
        "disable" => set_switches(&args[1..], false),
        "enable" => set_switches(&args[1..], true),
        "payouts" => payouts(),
        "payout-resolve" => payout_resolve(&args[1..]),
        "close-day" => close_day(&args[1..]).await,
        "backup" => backup(&args[1..]),
        "verifier-list" => verifier_list(),
        "verifier-approve" => verifier_approve(&args[1..]),
        "verifier-revoke" => verifier_revoke(&args[1..]),
        "pool-audit" => pool_audit().await,
        "pools-freeze" => pools_freeze(&args[1..]).await,
        "pools-unfreeze" => pools_unfreeze(&args[1..]).await,
        "checkpoint-policy" => checkpoint_policy(&args[1..]),
        "checkpoint-list" => checkpoint_list(&args[1..]),
        "checkpoint-build" => checkpoint_build().await,
        "checkpoint-resolve" => checkpoint_resolve(&args[1..]),
        _ => Err("use serve, check-config, status, audit, pool-audit, catalog-history, disable, enable, \
                  payouts, payout-resolve, pools-freeze, pools-unfreeze, close-day, backup, verifier-list, \
                  verifier-approve, verifier-revoke, checkpoint-policy, checkpoint-list, checkpoint-build or \
                  checkpoint-resolve"
            .into()),
    };
    if let Err(error) = result {
        eprintln!("ultranet-games: {error}");
        std::process::exit(1);
    }
}

/// The verifier registry, as an operator sees it: what was submitted, what is approved, what was revoked and
/// by whom. No module bytes and no secrets — a hash, a class, a status and the people involved.
fn verifier_list() -> Result<(), String> {
    let store = open_store()?;
    let all = store.verifiers_all().map_err(|error| error.to_string())?;
    if all.is_empty() {
        println!("no verifier has been submitted on this service");
        return Ok(());
    }
    for verifier in all {
        let approval = match (verifier.approved_by.as_deref(), verifier.approved_at) {
            (Some(by), Some(at)) => format!("  approved by {by} at {at}"),
            _ => String::new(),
        };
        let revocation = match (verifier.revoked_reason.as_deref(), verifier.revoked_at) {
            (Some(reason), Some(at)) => format!("  revoked at {at}: {reason}"),
            _ => String::new(),
        };
        println!(
            "{}  game {}  v{}  {}  {}\n  module {}\n  vectors {}\n  submitted by {}{}{}",
            verifier.verifier_id,
            verifier.game_id,
            verifier.version,
            verifier.class.as_str(),
            verifier.status.as_str(),
            hex::encode(verifier.module_hash),
            hex::encode(verifier.test_vectors_hash),
            verifier.submitted_by,
            approval,
            revocation,
        );
    }
    Ok(())
}

/// Approve one version, given the module's exact bytes on disk.
///
/// The bytes are read from a file rather than trusted from the row: this command is the operator's half of
/// the rule that the approved module is the module the service can actually run. The operator's address is
/// supplied here because this program runs on the host, with the host's own authority — there is no HTTP body
/// to trust and no second authorization path; the store still refuses an approver who is the submitter.
fn verifier_approve(args: &[String]) -> Result<(), String> {
    let id = flag(args, "--id").ok_or("verifier-approve needs --id <verifier id>")?;
    let module_path =
        flag(args, "--module").ok_or("verifier-approve needs --module <path to the exact module bytes>")?;
    let operator = flag(args, "--operator").ok_or("verifier-approve needs --operator <approver address>")?;
    if operator.len() != 64 || !operator.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("--operator must be a 64-character hex address".into());
    }
    let module = std::fs::read(&module_path).map_err(|error| format!("{module_path}: {error}"))?;
    if module.is_empty() {
        return Err(format!("{module_path} is empty"));
    }
    let store = open_store()?;
    let approved = store
        .verifier_approve(&id, &module, &operator, now_unix())
        .map_err(|error| error.to_string())?;
    println!(
        "approved {} for game {} at version {}; the game is now offered under {}",
        approved.verifier_id, approved.game_id, approved.version, approved.verifier_id
    );
    Ok(())
}

/// Revoke one approved version, with the reason that will be shown on the row for as long as it exists.
fn verifier_revoke(args: &[String]) -> Result<(), String> {
    let id = flag(args, "--id").ok_or("verifier-revoke needs --id <verifier id>")?;
    let reason = flag(args, "--reason").ok_or("verifier-revoke needs --reason <why>")?;
    if reason.trim().is_empty() {
        return Err("--reason must say why the verifier is being revoked".into());
    }
    let store = open_store()?;
    let revoked = store.verifier_revoke(&id, &reason, now_unix()).map_err(|error| error.to_string())?;
    println!("revoked {} for game {}", revoked.verifier_id, revoked.game_id);
    Ok(())
}

/// Write a game's checkpoint policy.
///
/// Threshold and interval are required arguments: this service holds no default for either, so a policy — and
/// therefore what gets anchored — is only ever something an operator said out loud.
fn checkpoint_policy(args: &[String]) -> Result<(), String> {
    let game = flag(args, "--game").ok_or("checkpoint-policy needs --game <name or catalog id>")?;
    let chain: u32 = flag(args, "--chain")
        .ok_or("checkpoint-policy needs --chain <appchain id>")?
        .parse()
        .map_err(|_| "--chain must be an AppChain id".to_string())?;
    let threshold: u64 = flag(args, "--threshold")
        .ok_or("checkpoint-policy needs --threshold <evidence count>")?
        .parse()
        .map_err(|_| "--threshold must be an unsigned integer".to_string())?;
    let interval: u64 = flag(args, "--interval")
        .ok_or("checkpoint-policy needs --interval <seconds>")?
        .parse()
        .map_err(|_| "--interval must be an unsigned integer".to_string())?;
    let enabled = !has(args, "--disable");
    let store = open_store()?;
    if !store.checkpoint_game_known(&game).map_err(|error| error.to_string())? {
        return Err(format!(
            "no results and no catalog entry for {game:?}: a policy for a name nobody has played would \
             checkpoint nothing, silently"
        ));
    }
    let policy = store
        .set_checkpoint_policy(&game, chain, enabled, threshold, interval, now_unix())
        .map_err(|error| error.to_string())?;
    println!(
        "{}: checkpoints {} on AppChain #{} · threshold {} evidence · interval {}s · policy v{}",
        policy.game_id,
        if policy.enabled { "ENABLED" } else { "disabled" },
        policy.chain_id,
        policy.evidence_threshold,
        policy.max_interval_seconds,
        policy.policy_version
    );
    Ok(())
}

/// The checkpoints, and what the ledger has confirmed. No evidence contents: this is a scheduling view.
fn checkpoint_list(args: &[String]) -> Result<(), String> {
    let store = open_store()?;
    let games: Vec<String> = match flag(args, "--game") {
        Some(game) => vec![game],
        None => store
            .checkpoint_policies(false)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|policy| policy.game_id)
            .collect(),
    };
    if games.is_empty() {
        println!("no checkpoint policy has been written on this service");
        return Ok(());
    }
    for game in games {
        match store.checkpoint_policy(&game).map_err(|error| error.to_string())? {
            Some(policy) => println!(
                "{}  {}  chain #{}  threshold {}  interval {}s  policy v{}  last #{}",
                policy.game_id,
                if policy.enabled { "enabled" } else { "DISABLED" },
                policy.chain_id,
                policy.evidence_threshold,
                policy.max_interval_seconds,
                policy.policy_version,
                policy.last_checkpoint_number
            ),
            None => println!("{game}  no policy"),
        }
        for checkpoint in store.checkpoints_for_game(&game).map_err(|error| error.to_string())? {
            println!(
                "  #{:<3} {:>10}  {} records  ids {}-{}  root {}{}{}",
                checkpoint.checkpoint_number,
                checkpoint.status.as_str(),
                checkpoint.evidence_count,
                checkpoint.first_evidence_id,
                checkpoint.last_evidence_id,
                hex::encode(checkpoint.checkpoint_root),
                checkpoint
                    .anchor_tx
                    .as_deref()
                    .map(|hash| format!("  tx {hash}"))
                    .unwrap_or_default(),
                checkpoint
                    .last_error
                    .as_deref()
                    .map(|error| format!("  ({error})"))
                    .unwrap_or_default(),
            );
        }
    }
    Ok(())
}

/// One checkpoint pass, run by hand. The same code the worker calls on its tick.
async fn checkpoint_build() -> Result<(), String> {
    let config = GamesConfig::from_env()?;
    let service = build_service(&config)?;
    let report = service.run_checkpoint_pass().await.map_err(|error| error.to_string())?;
    for (game, number) in &report.built {
        println!("built      {game} #{number}");
    }
    for (game, number) in &report.submitted {
        println!("submitted  {game} #{number}");
    }
    for (game, number) in &report.confirmed {
        println!("confirmed  {game} #{number}");
    }
    for (game, error) in &report.errors {
        println!("PROBLEM    {game}: {error}");
    }
    if report.built.is_empty()
        && report.submitted.is_empty()
        && report.confirmed.is_empty()
        && report.errors.is_empty()
    {
        println!("nothing was due");
    }
    Ok(())
}

/// Release a checkpoint the service could not settle.
///
/// Only `--not-submitted` exists. There is deliberately no "mark it confirmed": confirmation is a fact about
/// the ledger, and an operator's word is not one. This command says "nothing was sent", which returns the
/// checkpoint to `built` so the worker may try again — the same distinction `registry_anchor.rs` draws.
fn checkpoint_resolve(args: &[String]) -> Result<(), String> {
    let game = flag(args, "--game").ok_or("checkpoint-resolve needs --game")?;
    let number: u64 = flag(args, "--number")
        .ok_or("checkpoint-resolve needs --number")?
        .parse()
        .map_err(|_| "--number must be an integer".to_string())?;
    let note = flag(args, "--note").ok_or("checkpoint-resolve needs --note: say what you checked")?;
    if !has(args, "--not-submitted") {
        return Err(
            "choose --not-submitted: it is the only resolution an operator may make, because only the ledger \
             may confirm a checkpoint"
                .into(),
        );
    }
    let store = open_store()?;
    let checkpoint = store
        .checkpoint_by_number(&game, number)
        .map_err(|error| error.to_string())?
        .ok_or("no such checkpoint")?;
    println!(
        "{} #{} · {} · {} records · ids {}-{} · root {}",
        checkpoint.game_id,
        checkpoint.checkpoint_number,
        checkpoint.status.as_str(),
        checkpoint.evidence_count,
        checkpoint.first_evidence_id,
        checkpoint.last_evidence_id,
        hex::encode(checkpoint.checkpoint_root)
    );
    let released = store
        .mark_checkpoint_resubmittable(
            &checkpoint.checkpoint_id,
            &format!("operator: {note}"),
            now_unix(),
        )
        .map_err(|error| error.to_string())?;
    if released {
        println!("released: the next pass may submit it again");
    } else {
        println!("nothing to release: it is {}", checkpoint.status.as_str());
    }
    Ok(())
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// The database path without the full configuration, so inspecting a service never needs its secrets.
fn db_path() -> PathBuf {
    PathBuf::from(
        env::var("GAMES_DB_PATH").unwrap_or_else(|_| "/var/lib/ultranet-games/games.db".into()),
    )
}

fn open_store() -> Result<GamesStore, String> {
    let path = db_path();
    if !path.exists() {
        return Err(format!(
            "no database at {}; set GAMES_DB_PATH",
            path.display()
        ));
    }
    GamesStore::open(&path).map_err(|e| e.to_string())
}

fn read_secret(path: &Path, minimum: usize) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut bytes =
        fs::read(path).map_err(|e| format!("cannot read credential {}: {e}", path.display()))?;
    while matches!(bytes.last(), Some(b'\n' | b'\r')) {
        bytes.pop();
    }
    if bytes.len() < minimum {
        return Err(format!(
            "credential {} is too short (needs {minimum} bytes)",
            path.display()
        ));
    }
    Ok(Zeroizing::new(bytes))
}

/// The payout signer reuses the faucet's key type, whose errors say "faucet signer". An operator
/// reading the journal needs the name of *this* service's credential and the address it must match.
fn payout_signer_error(config: &GamesConfig, error: &str) -> String {
    format!(
        "the payout signer credential {} does not load for {}: {error}",
        config
            .credential_path(&config.payout_signer_credential)
            .display(),
        config.service.payout_address
    )
}

/// The Games Reward Service must not hold the chain owner's key. Refusing to start when one is in its
/// credentials directory turns a separation of duties from a convention into a check.
fn refuse_foreign_credentials(config: &GamesConfig) -> Result<(), String> {
    let present = config.foreign_credentials_present();
    if present.is_empty() {
        return Ok(());
    }
    Err(format!(
        "this service must not hold the chain owner's key, but found: {}. Those belong to ultranet-records; remove them from this unit's credentials",
        present
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

fn build_service(config: &GamesConfig) -> Result<Arc<GamesService>, String> {
    refuse_foreign_credentials(config)?;
    let store = GamesStore::open(&config.db_path).map_err(|e| e.to_string())?;
    let signer = FaucetSigner::load(
        &config.credential_path(&config.payout_signer_credential),
        &config.service.payout_address,
    )
    .map_err(|e| payout_signer_error(config, &e.to_string()))?;
    let abuse_key = read_secret(&config.credential_path(&config.abuse_key_credential), 32)?;
    let node =
        Arc::new(NodeClient::new(config.node_api_base_url.clone()).map_err(|e| e.to_string())?);
    let chain = Arc::new(HttpChain::new(&config.node_api_base_url).map_err(|e| e.to_string())?);
    let anchorer: Option<Arc<dyn Anchorer>> = match config.anchor.as_ref() {
        None => None,
        Some(anchor) => {
            let secret = read_secret(
                &config.credential_path(&anchor.credential),
                UltraNet::games::peer::MIN_SECRET_BYTES,
            )?;
            Some(Arc::new(RemoteAnchorer::new(
                &anchor.records_url,
                secret.to_vec(),
                Duration::from_secs(anchor.timeout_seconds),
            )?) as Arc<dyn Anchorer>)
        }
    };
    let service = GamesService::new(
        store,
        config.policy.clone(),
        config.service.clone(),
        chain,
        node,
        Some(Arc::new(signer)),
        anchorer,
        abuse_key.to_vec(),
        system_clock(),
    );
    // Owner-hosted availability. The prober is optional by configuration, and the master key is optional
    // even when the prober runs: without it the platform still asks, but cannot prove that it did, and an
    // owner's own report is refused rather than trusted on a header anyone could send.
    if !config.hosting_enabled {
        tracing::warn!(
            "GAMES_PROBE_ENABLED is off: owner-hosted endpoints keep the last status they were given, and \
             /internal/v1/game/{{id}}/availability does not exist"
        );
        return Ok(Arc::new(service));
    }
    let probe_key = {
        let path = config.credential_path(&config.probe_key_credential);
        if path.exists() {
            Some(Arc::new(read_secret(&path, UltraNet::games::peer::MIN_SECRET_BYTES)?))
        } else {
            tracing::warn!(
                credential = %config.probe_key_credential,
                "no probe master key: owner-hosted probes are unsigned, and /internal/v1/game/{{id}}/availability does not exist"
            );
            None
        }
    };
    let prober = Arc::new(Prober::new(config.service.hosting.clone(), system_clock()));
    Ok(Arc::new(service.with_hosting(prober, probe_key)))
}

/// Refuse to start on a chain the ledger does not know. A definite "not registered" stops at once; a node
/// that cannot be read yet (it may still be starting) is retried for a short, bounded time, then refused:
/// serving with chains nobody could confirm is how a game ends up anchored to someone else's chain.
async fn verify_chains_at_start(service: &GamesService) -> Result<(), String> {
    use UltraNet::games::service::GamesError;
    const ATTEMPTS: u32 = 6;
    for attempt in 1..=ATTEMPTS {
        match service.verify_game_chains().await {
            Ok(()) => return Ok(()),
            Err(GamesError::ChainUnavailable) if attempt < ATTEMPTS => {
                tracing::warn!(attempt, "the node's ledger could not be read to check the game chains; retrying");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Err(GamesError::ChainUnavailable) => {
                return Err("the ledger could not be read, so the configured game chains were not confirmed; not starting".into())
            }
            Err(other) => return Err(other.to_string()),
        }
    }
    Ok(())
}

/// Report the two-key shadow gate, once, at startup.
///
/// One event per start and none per request: the gate is decided here, and the value it produces is what a
/// producer would hold, so a requested-but-inactive shadow cannot produce a line for every submission. A
/// journal line is not a delivered notification — nothing in this service pages anyone — and the runbook says
/// where an operator looks.
///
/// A refusal is ordinary: players are unaffected, the built-in verifier remains authoritative, and this
/// function returns `()` so there is nothing a caller could have made conditional on the answer.
fn report_shadow_gate(service: &GamesService, requested: bool) {
    let gate = service.shadow_gate(requested);
    if !gate.worth_reporting() {
        return;
    }
    let (verifier_id, verifier_version, module_hash) = match gate.verifier.as_ref() {
        None => ("none".to_string(), 0, String::new()),
        Some(verifier) => (
            verifier.verifier_id.clone(),
            verifier.version,
            hex::encode(verifier.module_hash),
        ),
    };
    // The field list is written once and the level is chosen by the caller: `tracing` needs a constant level,
    // and a refusal must be an `error` when it is critical without becoming three copies of the same line.
    macro_rules! emit {
        ($level:expr) => {
            tracing::event!(
                $level,
                event = "games.grid.shadow_gate",
                requested = gate.requested,
                capable = gate.capable,
                active = gate.active,
                reason = %gate.reason.code(),
                game_id = "grid",
                registry_game_id = UltraNet::games::identity::GRID_REGISTRY_ID,
                verifier_id = %verifier_id,
                verifier_version,
                module_hash = %module_hash,
                detail = %gate.detail.as_deref().unwrap_or(""),
                action = if gate.active {
                    "shadow_execution_active"
                } else {
                    "shadow_execution_disabled"
                },
                player_impact = "none",
                "{}",
                gate.reason.sentence()
            )
        };
    }
    if gate.active {
        emit!(tracing::Level::INFO);
    } else if gate.reason.is_critical() {
        emit!(tracing::Level::ERROR);
    } else {
        emit!(tracing::Level::WARN);
    }
}

async fn serve() -> Result<(), String> {
    let config = GamesConfig::from_env()?;
    let service = build_service(&config)?;
    verify_chains_at_start(&service).await?;
    report_shadow_gate(&service, config.grid_shadow);
    if !config.policy.chess.pays {
        tracing::warn!(
            "chess is configured as record-only: wins are recorded and anchored but not paid"
        );
    }
    if config.anchor.is_none() {
        tracing::warn!("GAMES_RECORDS_URL is not set: days will not be anchored automatically");
    }
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let worker = tokio::spawn(service.clone().run_worker(shutdown_rx.clone()));
    if config.cors_origins.is_empty() {
        tracing::info!(
            bind = %config.bind,
            "ultranet-games listening; no cross-origin reader is allowed (same-origin deployment)"
        );
    } else {
        tracing::info!(
            bind = %config.bind,
            origins = %config.cors_origins.join(", "),
            "ultranet-games listening; the public catalog is readable from these origins, and only these"
        );
    }

    let result = tokio::select! {
        result = api::run_server(service, config.bind, config.cors_origins.clone(), config.operator_token.clone(), shutdown_rx) => result.map_err(|e| e.to_string()),
        _ = tokio::signal::ctrl_c() => Ok(()),
        _ = UltraNet::platform::terminate() => Ok(()),
    };
    let _ = shutdown_tx.send(true);
    // Let an in-flight payout step finish rather than cutting it off between signing and saving.
    let _ = tokio::time::timeout(Duration::from_secs(20), worker).await;
    result
}

fn check_config() -> Result<(), String> {
    let config = GamesConfig::from_env()?;
    println!("UltraNet games configuration is valid.");
    println!("Bind address:      {}", config.bind);
    println!("Database:          {}", config.db_path.display());
    println!("Node API:          {}", config.node_api_base_url);
    println!("Payout address:    {}", config.service.payout_address);
    let game = |g: &UltraNet::games::rules::GamePolicy| {
        format!(
            "{} units per win, {} per address per day, {} per day, {}, chain #{}",
            g.reward_units,
            g.rewarded_per_address_per_day,
            g.rewarded_per_day,
            if g.pays { "paying" } else { "RECORD ONLY" },
            g.chain_id
        )
    };
    // The numbers below are the deployment's ceilings, not what a game pays: a pool-paid game pays the amount and
    // the daily limit in its approved reward policy (`game_reward_policies`), and `GET /api/games/status` reports
    // those. Printing them as if they were the payout is how this banner said "10 units per win, 3 per address per
    // day" for a Grid day the ledger was paying 30 units for, once.
    println!("Configured ceilings per game (what pays is each game's approved pool policy):");
    println!("UltraGrid:         {}", game(&config.policy.grid));
    println!("Ultra Chess:       {}", game(&config.policy.chess));
    println!(
        "Withdraw minimum:  {} units ({} $ULTRA), daily payout cap {} units",
        config.policy.withdraw_min_units,
        format_units(config.policy.withdraw_min_units),
        config.policy.payout_daily_cap_units
    );
    println!(
        "Chain presence:    {}",
        if config.policy.require_chain_presence {
            "required"
        } else {
            "NOT required"
        }
    );
    println!(
        "Anchored games:    {}",
        config.service.anchor_games.join(", ")
    );
    println!(
        "Cross-origin read: {}",
        if config.cors_origins.is_empty() {
            "nobody (same-origin deployment)".to_string()
        } else {
            config.cors_origins.join(", ")
        }
    );

    // The two-key gate, shown as a build fact and a request. Neither alone reaches shadow execution, and a
    // request without them both can never execute a shadow judgement.
    println!(
        "Grid shadow:       capable={}, requested={}{}",
        GAMES_GRID_SHADOW_CAPABLE,
        config.grid_shadow,
        if GAMES_GRID_SHADOW_CAPABLE && config.grid_shadow {
            " (both keys on; an approved verifier and a producer are still required)"
        } else {
            " (inactive: both keys must be on, and this binary still has no producer)"
        }
    );

    // Credentials are checked for presence and shape, never printed.
    FaucetSigner::load(
        &config.credential_path(&config.payout_signer_credential),
        &config.service.payout_address,
    )
    .map_err(|e| payout_signer_error(&config, &e.to_string()))?;
    println!("Payout signer:     loaded, address matches");
    read_secret(&config.credential_path(&config.abuse_key_credential), 32)?;
    println!("Abuse key:         present");
    refuse_foreign_credentials(&config)?;
    println!("Owner key:         not held here (correct)");
    match &config.anchor {
        None => println!("Anchoring:         DISABLED (GAMES_RECORDS_URL not set)"),
        Some(anchor) => {
            read_secret(
                &config.credential_path(&anchor.credential),
                UltraNet::games::peer::MIN_SECRET_BYTES,
            )?;
            println!(
                "Anchoring:         through the Records Service at {} (peer secret present)",
                anchor.records_url
            );
        }
    }
    Ok(())
}

fn status() -> Result<(), String> {
    let store = open_store()?;
    let state = store.state().map_err(|e| e.to_string())?;
    println!("accepting results: {}", state.accepting);
    println!("paying out:        {}", state.paying);
    if let Some(reason) = &state.reason {
        println!("last reason:       {reason}");
    }
    let (credited, paid, reserved) = store.totals().map_err(|e| e.to_string())?;
    println!(
        "credited {} · paid {} · reserved {} · still owed {} (base units)",
        credited,
        paid,
        reserved,
        credited.saturating_sub(paid)
    );
    let open = store.open_payouts().map_err(|e| e.to_string())?;
    println!("open payouts:      {}", open.len());
    Ok(())
}

fn audit() -> Result<(), String> {
    let report = open_store()?.audit().map_err(|e| e.to_string())?;
    if report.ok() {
        println!("audit ok: every balance is explained by wins and payouts");
        return Ok(());
    }
    for issue in &report.issues {
        println!("PROBLEM: {issue}");
    }
    std::process::exit(1);
}

/// Every pool, what it holds, what it promised, and the two questions that come first when a reward did not
/// arrive: is anything frozen, and do the books still add up.
///
/// Read-only, like `audit` and `status`: it opens the database, and asks the node about the payout wallet only
/// when it is told where the wallet is. It moves nothing.
/// Enough of an address to tell two wallets apart on one line. Addresses are 64 lowercase hex characters, so
/// slicing is safe; anything shorter is left alone rather than panicking on a row that should not exist.
fn short_address(address: &str) -> String {
    if address.len() <= 14 || !address.is_ascii() {
        return address.to_string();
    }
    format!("{}…{}", &address[..10], &address[address.len() - 4..])
}

async fn pool_audit() -> Result<(), String> {
    let store = open_store()?;
    match store.pools_frozen().map_err(|e| e.to_string())? {
        Some(reason) => println!("frozen: yes — {reason}"),
        None => println!("frozen: no"),
    }
    let now = now_unix();
    let pools = store.pools_all().map_err(|e| e.to_string())?;
    if pools.is_empty() {
        println!("no pool has been funded, so nothing can be promised");
    }
    for pool in &pools {
        println!(
            "{}  funded {}  reserved {}  paid {}  withdrawn {}  available {}",
            pool.game_id,
            format_units(pool.funded),
            format_units(pool.reserved),
            format_units(pool.paid),
            format_units(pool.withdrawn),
            format_units(pool.available),
        );
        match store.policy_active(&pool.game_id, now).map_err(|e| e.to_string())? {
            Some(policy) => println!(
                "  policy v{}: {} for [{}], per player/day {}, per game/day {}, effective from {}",
                policy.version,
                format_units(policy.reward_units),
                policy.eligible_outcomes,
                policy.per_player_per_day,
                policy.per_game_per_day,
                policy.effective_from,
            ),
            None => println!("  policy: none active, so nothing in this pool can be promised"),
        }
    }
    let legacy = store.legacy_owed_total().map_err(|e| e.to_string())?;
    let pools_owed = store.pool_unspent_total().map_err(|e| e.to_string())?;
    let in_flight = store.pool_in_flight_total().map_err(|e| e.to_string())?;
    println!(
        "owed: {} from the older balances and {} from the pools ({} in flight)",
        format_units(legacy),
        format_units(pools_owed),
        format_units(in_flight),
    );
    if let Ok((address, balance)) = payout_wallet_balance().await {
        let holdings = balance.saturating_add(in_flight);
        let owed = legacy.saturating_add(pools_owed);
        println!(
            "wallet {address}: holds {} against {} owed{}",
            format_units(balance),
            format_units(owed),
            if holdings < owed { " — SHORT, rewards will not be signed" } else { "" },
        );
    }
    // A decided PvP match owes the loser's own signed transfer, which is not pool money: it never enters a
    // reservation, it is not counted against a policy, and it freezes nothing. It is listed here because this
    // is where an operator already looks, and its four states are kept apart on purpose — `queued` and
    // `submitted` are the worker's, `settled` is done, and `failed` is the one that needs a person. A failure
    // changes no pool number and does not affect this command's exit code, which stays about the pools' books.
    let charges = store.match_charge_counts().map_err(|e| e.to_string())?;
    let open_charges = store.match_charges_open().map_err(|e| e.to_string())?;
    if !charges.any() {
        println!("PvP charges: none — no staked match has been decided");
    } else {
        println!(
            "PvP charges: {} queued, {} submitted, {} settled, {} failed",
            charges.queued, charges.submitted, charges.settled, charges.failed,
        );
        for charge in &open_charges {
            let attempts = match charge.attempts {
                1 => "1 attempt".to_string(),
                other => format!("{other} attempts"),
            };
            let tried = match charge.last_attempt_at {
                Some(at) => format!("last tried {at}"),
                None => "never tried".to_string(),
            };
            println!(
                "  {:<9} {}  {} → {}  {}  {attempts}, {tried}",
                charge.state,
                charge.match_id,
                short_address(&charge.loser),
                short_address(&charge.winner),
                format_units(charge.amount_units),
            );
            if let Some(detail) = &charge.detail {
                println!("            {detail}");
            }
        }
        if charges.failed > 0 {
            println!(
                "  {} failed charge(s): the transfer may still be in the chain's mempool; check it before \
                 assuming the winner was not paid",
                charges.failed
            );
        }
    }
    let issues = store.pool_audit().map_err(|e| e.to_string())?;
    if issues.is_empty() {
        println!("books: every pool is explained by its deposits, credits and withdrawals");
        return Ok(());
    }
    for issue in &issues {
        println!("PROBLEM: {issue}");
    }
    std::process::exit(1);
}

/// Stop the pools harder than a payment pause: a freeze refuses the reservation itself, so no new obligation is
/// created, and the worker signs nothing. It is the operator's answer to "this must not move until I have looked".
///
/// The reason is required and the operator is echoed, but `pool_state` holds only `frozen` and `reason`, so unlike
/// `pools-unfreeze` the actor is not written into the audit — the incident record must carry the command instead.
async fn pools_freeze(args: &[String]) -> Result<(), String> {
    let reason = flag(args, "--reason").ok_or("pools-freeze needs --reason \"why payments must stop\"")?;
    let operator = flag(args, "--operator").ok_or("pools-freeze needs --operator <64-hex address>")?;
    let store = open_store()?;
    if let Some(previous) = store.pools_frozen().map_err(|e| e.to_string())? {
        return Err(format!("the pools are already frozen ({previous}); nothing was changed"));
    }
    store
        .pools_set_frozen(true, Some(&reason))
        .map_err(|e| e.to_string())?;
    println!("froze the pools: {reason}");
    println!(
        "recorded as pools-freeze by {operator}; no credit is reserved and no payout is signed until an operator \
         runs pools-unfreeze"
    );
    Ok(())
}

/// Lift a freeze, deliberately and on the record.
///
/// The freeze itself is automatic: the worker and the solvency check set it without being asked, and nothing
/// they do can be argued with. Clearing it is a person's decision, so the reason is required, the address that
/// made it is written into the audit, and the wallet must actually cover what is owed — including the transfers
/// already in flight. A shortfall is refused here rather than discovered later by a worker that would sign a
/// transfer the wallet cannot pay for.
async fn pools_unfreeze(args: &[String]) -> Result<(), String> {
    let reason = flag(args, "--reason").ok_or("pools-unfreeze needs --reason \"why it is safe now\"")?;
    let operator = flag(args, "--operator").ok_or("pools-unfreeze needs --operator <64-hex address>")?;
    let store = open_store()?;
    if store.pools_frozen().map_err(|e| e.to_string())?.is_none() {
        return Err("the pools are not frozen; there is nothing to undo".into());
    }
    let owed = store
        .legacy_owed_total()
        .map_err(|e| e.to_string())?
        .checked_add(store.pool_unspent_total().map_err(|e| e.to_string())?)
        .ok_or("the owed totals do not fit in a u64; the books are not readable")?;
    let in_flight = store.pool_in_flight_total().map_err(|e| e.to_string())?;
    let (address, balance) = payout_wallet_balance().await?;
    let holdings = balance.saturating_add(in_flight);
    if holdings < owed {
        return Err(format!(
            "the payout wallet {address} holds {} and {} is owed ({} short); unfreezing would let the worker \
             sign a transfer the wallet cannot cover — fund the wallet first",
            format_units(balance),
            format_units(owed),
            format_units(owed - holdings),
        ));
    }
    store
        .pools_unfreeze(&reason, &operator, now_unix())
        .map_err(|e| e.to_string())?;
    println!(
        "unfroze the pools: {} held against {} owed; recorded as pools-unfreeze by {operator}",
        format_units(holdings),
        format_units(owed),
    );
    println!("the payout worker resumes on its next pass");
    Ok(())
}

/// The wallet the pools are paid from as the node reports it now: `GAMES_PAYOUT_ADDRESS` on
/// `GAMES_NODE_API_BASE_URL`. Read-only; nothing is signed here.
async fn payout_wallet_balance() -> Result<(String, u64), String> {
    let address = env::var("GAMES_PAYOUT_ADDRESS").map_err(|_| {
        "GAMES_PAYOUT_ADDRESS is not set, so the wallet to check is not named".to_string()
    })?;
    let base = env::var("GAMES_NODE_API_BASE_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8081".into());
    let node = NodeClient::new(base.clone()).map_err(|e| format!("{base}: {e}"))?;
    let account = node
        .account(&address)
        .await
        .map_err(|e| format!("the node at {base} could not be asked about {address}: {e}"))?;
    let balance = account
        .balance_base_units()
        .ok_or_else(|| format!("the node reported a balance for {address} this service cannot read"))?;
    Ok((address, balance))
}

/// The catalog's audit history for one game, as the operator reads it on the host.
///
/// `GET /api/games/catalog/{id}/history` answers only the chain's owner, and there is no operator token for it;
/// this command is the host's own authority, the same way `verifier-approve --operator` is. It opens the
/// database and reads. It does not write: the one thing that moves a native engine's identity is
/// `ensure_builtin_game`, which only `serve` calls, at start, where the move is recorded.
fn catalog_history(args: &[String]) -> Result<(), String> {
    let selector =
        flag(args, "--game").ok_or("catalog-history needs --game <grid|chess|32-character id>")?;
    let game_id = identity::registry_game_id(&selector)
        .ok_or_else(|| {
            format!("{selector:?} is not a game: use grid, chess, or a 32-character lowercase hex id")
        })?
        .to_string();
    let action = flag(args, "--action");
    let limit = match flag(args, "--limit") {
        None => None,
        Some(value) => match value.parse::<usize>() {
            Ok(0) | Err(_) => return Err("--limit must be a positive number of entries".into()),
            Ok(parsed) => Some(parsed),
        },
    };

    let store = open_store()?;
    let mut entries = store.catalog_history(&game_id).map_err(|e| e.to_string())?;
    if let Some(action) = action.as_deref() {
        entries.retain(|entry| entry.action == action);
    }
    if let Some(limit) = limit {
        if entries.len() > limit {
            entries.drain(..entries.len() - limit);
        }
    }
    let row = store.catalog_game(&game_id).map_err(|e| e.to_string())?;
    if row.is_none() && entries.is_empty() {
        return Err(format!(
            "no catalog row and no history for {game_id}: nothing has been written for this game"
        ));
    }

    println!(
        "read-only: {} audit entr{} for {game_id}",
        entries.len(),
        if entries.len() == 1 { "y" } else { "ies" }
    );
    for entry in &entries {
        println!("{}", report::audit_line(entry));
        if let Some((from, to)) = report::refresh_detail(entry) {
            println!("        judge identity: {from} -> {to}");
        }
    }

    // Grid's judge is compiled into this binary, so the identity it would present is a fact about the file the
    // operator just installed — the one value the history alone cannot show.
    if game_id == identity::GRID_REGISTRY_ID {
        let binary = hex::encode(adapters::native_engine_ref(
            adapters::GRID_ENGINE_DOMAIN,
            adapters::GRID_ENGINE_REVISION,
        ));
        for line in report::identity_block(
            adapters::GRID_ENGINE_REVISION,
            &binary,
            row.as_ref().and_then(|game| game.adapter_ref.as_deref()),
        ) {
            println!("{line}");
        }
    }
    Ok(())
}

fn set_switches(args: &[String], value: bool) -> Result<(), String> {
    let store = open_store()?;
    let both = !has(args, "--accepting") && !has(args, "--paying");
    let accepting = (both || has(args, "--accepting")).then_some(value);
    let paying = (both || has(args, "--paying")).then_some(value);
    let reason = if value {
        None
    } else {
        Some(
            flag(args, "--reason")
                .ok_or("disabling needs --reason \"why\" so the next person knows")?,
        )
    };
    let now = UltraNet::auth::now_seconds();
    store
        .set_state(accepting, paying, reason.as_deref(), now)
        .map_err(|e| e.to_string())?;
    let state = store.state().map_err(|e| e.to_string())?;
    println!(
        "accepting results: {} · paying out: {}",
        state.accepting, state.paying
    );
    Ok(())
}

/// A consistent snapshot of the database, readable only by its owner. Works while the service runs.
fn backup(args: &[String]) -> Result<(), String> {
    let destination = PathBuf::from(flag(args, "--to").ok_or("--to <new file> is required")?);
    let store = open_store()?;
    store.backup_to(&destination).map_err(|e| e.to_string())?;
    let owner_only = UltraNet::platform::restrict_to_owner(&destination).map_err(|e| e.to_string())?;
    // A backup nobody has checked is a hope, not a backup: open the copy and audit it.
    let copy = GamesStore::open(&destination).map_err(|e| e.to_string())?;
    let report = copy.audit().map_err(|e| e.to_string())?;
    println!(
        "backup written to {} ({})",
        destination.display(),
        UltraNet::platform::describe_owner_only(owner_only)
    );
    if report.ok() {
        println!("the copy opens and passes the audit");
        Ok(())
    } else {
        for issue in &report.issues {
            println!("PROBLEM in the copy: {issue}");
        }
        Err("the backup was written but it does not pass the audit; the live database has the same problem".into())
    }
}

fn payouts() -> Result<(), String> {
    let store = open_store()?;
    let open = store.open_payouts().map_err(|e| e.to_string())?;
    if open.is_empty() {
        println!("no unfinished payouts");
    }
    for payout in open {
        println!(
            "{}  {}  {} units  {}  attempts {}  hash {}  {}",
            payout.id,
            payout.address,
            payout.amount_units,
            payout.state.code(),
            payout.attempts,
            payout.tx_hash.as_deref().unwrap_or("-"),
            payout.last_error.as_deref().unwrap_or("")
        );
    }
    Ok(())
}

fn payout_resolve(args: &[String]) -> Result<(), String> {
    let id = flag(args, "--id").ok_or("--id is required")?;
    let note =
        flag(args, "--note").ok_or("--note is required: say what you checked on the chain")?;
    let confirmed = match (has(args, "--confirmed"), has(args, "--failed")) {
        (true, false) => true,
        (false, true) => false,
        _ => return Err("choose exactly one of --confirmed or --failed".into()),
    };
    let store = open_store()?;
    let payout = store
        .payout(&id)
        .map_err(|e| e.to_string())?
        .ok_or("no such payout")?;
    println!(
        "payout {} · {} units to {} · state {} · hash {}",
        payout.id,
        payout.amount_units,
        payout.address,
        payout.state.code(),
        payout.tx_hash.as_deref().unwrap_or("-")
    );
    println!(
        "marking it {}. Only do this after looking the hash up on the chain: {} means the player's balance {}.",
        if confirmed { "CONFIRMED" } else { "FAILED" },
        if confirmed { "confirmed" } else { "failed" },
        if confirmed { "is paid and cannot be paid again" } else { "is released and can be withdrawn again" }
    );
    store
        .settle_payout(
            &id,
            confirmed,
            Some(&format!("operator: {note}")),
            UltraNet::auth::now_seconds(),
        )
        .map_err(|e| e.to_string())?;
    println!("done");
    Ok(())
}

async fn close_day(args: &[String]) -> Result<(), String> {
    let game = flag(args, "--game").ok_or("--game grid|chess is required")?;
    let date = flag(args, "--date").ok_or("--date YYYY-MM-DD is required")?;
    let config = GamesConfig::from_env()?;
    let service = build_service(&config)?;
    let row = service
        .close_and_anchor(&game, &date)
        .await
        .map_err(|e| e.to_string())?;
    println!("{} {} -> {}", row.game, row.day, row.state);
    if let Some(root) = &row.day_root {
        println!("day root:    {}", hex::encode(root));
    }
    if let Some(tx) = &row.anchor_tx {
        println!("anchor tx:   {tx}");
    }
    if let Some(error) = &row.last_error {
        println!("last error:  {error}");
    }
    Ok(())
}
