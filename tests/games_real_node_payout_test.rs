// ============================================================
// REHEARSAL — ten Grid levels become one reservation from the Grid pool, on a real (throwaway) node
// ============================================================
//
// What this is: the repository's real blockchain and real API server, bound to a local port on a scratch
// database, the real Games service reading the chain over HTTP, and the real pool ledger. No `FakeNode`, no
// `FakeChain`, no `FakeChain`: the deposit is a transfer the node validates and mines, the policy is the
// platform's own decision, and the reservation is written against that funded pool.
//
// What it is not: production. Every key is generated in this process and thrown away; the chain has one
// block's worth of history and no peers.
//
// The rule this rehearsal holds is the one M4 introduced: a Grid level is worth nothing on its own, and the
// ten of them are worth **one** reservation from the game's own pool — the approved policy's amount, once,
// with the legacy balance untouched. The payout worker's behaviour under lost replies is not this test's
// subject; `games_pool_payout_real_node_test.rs` covers it on the same kind of node.

use chrono::Utc;
use parking_lot::RwLock;
use serde_json::Value;
use sha3::{Digest, Sha3_256};
use std::sync::Arc;
use std::time::Duration;
use UltraNet::api::{appchain_request_to_transaction, AppChainOperation, AppChainTxRequest};
use UltraNet::appchain::ledger::{APPCHAIN_REGISTER_FEE, APPCHAIN_TX_VERSION};
use UltraNet::faucet::node_client::{NodeApi, NodeClient};
use UltraNet::faucet::signer::FaucetSigner;
use UltraNet::games::catalog::admin_digest;
use UltraNet::games::chain::HttpChain;
use UltraNet::games::identity::GRID_REGISTRY_ID;
use UltraNet::games::operator::OperatorIdentity;
use UltraNet::games::pools::PolicyTerms;
use UltraNet::games::rules::{GAME_GRID, Policy};
use UltraNet::games::service::{
    system_clock, AdminProof, GamesService, GridAnswerRequest, ServiceConfig, TurnInput,
};
use UltraNet::games::store::GamesStore;
use UltraNet::{api, storage::Storage, ultragrid, QuantumKeyPair, UltraBlockchain, UltraWallet};

/// The operator token this rehearsal decides as. A secret of the length a deployment requires, generated here
/// and thrown away with the rest of the rehearsal's keys.
const REHEARSAL_OPERATOR_TOKEN: &str = "rehearsal-operator-token-0123456789abcdef";

async fn get_json(url: &str) -> Value {
    reqwest::get(url).await.expect("node answers").json().await.expect("json body")
}

async fn balance(base: &str, address: &str) -> u64 {
    get_json(&format!("{base}/api/account/{address}")).await["data"]["balance_base_units"]
        .as_u64()
        .expect("balance")
}

async fn nonce(base: &str, address: &str) -> u64 {
    get_json(&format!("{base}/api/account/{address}")).await["data"]["nonce"]
        .as_u64()
        .expect("nonce")
}

fn address_of(keys: &QuantumKeyPair) -> String {
    FaucetSigner::from_keypair_for_tests(keys.clone())
        .expect("a wallet address")
        .address()
        .to_string()
}

fn client_request(keys: &QuantumKeyPair, nonce: u64, fee: u64, operation: AppChainOperation) -> AppChainTxRequest {
    let sender = address_of(keys);
    let mut hasher = Sha3_256::new();
    hasher.update(sender.as_bytes());
    hasher.update(nonce.to_le_bytes());
    let nullifier = hasher.finalize().to_vec();
    let mut request = AppChainTxRequest {
        sender,
        sender_public_key: keys.public_key.clone(),
        nonce,
        timestamp: Utc::now().timestamp() as u64,
        nullifier,
        fee,
        signature: vec![],
        version: APPCHAIN_TX_VERSION,
        operation,
    };
    let tx = appchain_request_to_transaction(&request).expect("well-formed request");
    request.signature = keys.sign(&UltraBlockchain::create_transaction_message_for(&tx));
    request
}

async fn submit_appchain(base: &str, keys: &QuantumKeyPair, fee: u64, operation: AppChainOperation) {
    let request = client_request(keys, nonce(base, &address_of(keys)).await, fee, operation);
    let reply: Value = reqwest::Client::new()
        .post(format!("{base}/api/appchain/tx"))
        .json(&request)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reply["success"], true, "{reply}");
}

/// A real L1 transfer signed by `keys`, submitted to the node. Returns its hash.
async fn transfer(base: &str, node: &NodeClient, keys: &QuantumKeyPair, to: &str, amount: u64) -> String {
    let signer = FaucetSigner::from_keypair_for_tests(keys.clone()).unwrap();
    let fee = UltraBlockchain::minimum_transfer_fee(amount);
    let (envelope, _) = signer
        .sign_transfer(to, amount, fee, nonce(base, &address_of(keys)).await, Utc::now().timestamp() as u64)
        .unwrap();
    node.submit(&envelope).await.expect("the node accepts the transfer").hash
}

fn proof(service: &GamesService, keys: &QuantumKeyPair, action: &str, chain: u32, game_id: &str, name: &str) -> AdminProof {
    let mut fresh = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
    let nonce = hex::encode(fresh);
    let timestamp = service.now();
    let digest = admin_digest(action, chain, game_id, name, "", "", &nonce, timestamp);
    AdminProof { nonce, timestamp, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ten_grid_levels_reserve_the_policys_amount_once_from_the_grid_pool() {
    // ---- a throwaway node, on a scratch database, on a local port ------------------------------
    std::env::set_var("ULTRANET_APPCHAIN_ACTIVATION_HEIGHT", "0");
    let scratch = std::env::temp_dir().join(format!("games-real-node-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let base = format!("http://127.0.0.1:{port}");
    std::env::set_var("ULTRANET_API_BIND", format!("127.0.0.1:{port}"));
    std::env::set_var("ULTRANET_CORS_ORIGINS", &base);
    std::env::set_var("ULTRANET_ADMIN_TOKEN", "rehearsal-token-never-used-outside-this-process");
    std::env::set_var("ULTRANET_DB_PATH", &scratch);

    let payout_keys = QuantumKeyPair::generate();
    let signer = FaucetSigner::from_keypair_for_tests(payout_keys.clone()).expect("payout signer");
    let payout_address = signer.address().to_string();
    let owner = QuantumKeyPair::generate();
    let owner_address = address_of(&owner);
    let player = UltraWallet::new();
    const PAYOUT_FUNDING: u64 = 10_000_000;
    const PLAYER_START: u64 = 1_000_000;
    const OWNER_START: u64 = 5_000_000;

    let storage = Arc::new(Storage::new(scratch.to_str().unwrap()).expect("scratch storage"));
    storage.save_state(&payout_address, PAYOUT_FUNDING).unwrap();
    storage.save_state(&player.address, PLAYER_START).unwrap();
    storage.save_state(&owner_address, OWNER_START).unwrap();
    let blockchain = Arc::new(RwLock::new(UltraBlockchain::with_storage(storage)));
    // The API server's future is not `Send`, so it gets its own thread and its own actix runtime.
    let served = blockchain.clone();
    std::thread::spawn(move || {
        let _ = actix_web::rt::System::new().block_on(api::run_server(served));
    });
    let mut up = false;
    for _ in 0..100 {
        if reqwest::get(format!("{base}/api/stats")).await.map(|r| r.status().is_success()).unwrap_or(false) {
            up = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(up, "the rehearsal node did not come up");
    let node = NodeClient::new(base.clone()).unwrap();

    // ---- 1. the owner registers the AppChain Grid's policy names -------------------------------
    // A pool's money is the chain owner's to promise (`authorize_digest`), so the Grid row must name a chain
    // this test can be the owner of. That chain is discovered from the ledger, never assumed.
    submit_appchain(&base, &owner, APPCHAIN_REGISTER_FEE, AppChainOperation::Register { name: "Grid Chain".into() }).await;
    blockchain.write().mine_block().expect("a block");
    let ledger = get_json(&format!("{base}/api/appchain/ledger")).await;
    let grid_chain = ledger["chains"]
        .as_array()
        .unwrap()
        .iter()
        .find(|chain| chain["owner"] == owner_address)
        .expect("the owner's chain")["id"]
        .as_u64()
        .unwrap() as u32;

    // ---- 2. the real Games service, with Grid's policy on that chain ---------------------------
    let mut policy = Policy::standard(3);
    policy.grid.chain_id = grid_chain;
    // Grid pays nothing per level. The shipped policy is what the test uses, not a copy of it.
    assert_eq!(policy.grid.reward_units, 0, "a level is worth nothing by policy");
    let service = GamesService::new(
        GamesStore::open(std::path::Path::new(":memory:")).unwrap(),
        policy.clone(),
        ServiceConfig::new(payout_address.clone()),
        Arc::new(HttpChain::new(&base).unwrap()),
        Arc::new(node.clone()),
        Some(Arc::new(signer)),
        None,
        b"rehearsal-abuse-key".to_vec(),
        system_clock(),
    );
    // The built-in row is what a pool refuses without: it names the chain and the engine that judges Grid.
    service.ensure_builtin_games().unwrap();
    // The platform's decision is made as the operator: the same token check a request meets, no shortcut.
    let ops = OperatorIdentity::authenticate(Some(REHEARSAL_OPERATOR_TOKEN), Some(REHEARSAL_OPERATOR_TOKEN)).unwrap();

    // ---- 3. the owner funds the pool with a real transfer, and the platform approves an amount --
    // The amount under test is the pool policy's, and the proposal uses the platform's own ceiling for a
    // finished Grid day: no figure here is invented, and nothing below repeats a literal.
    let terms = PolicyTerms {
        reward_units: policy.grid.completion_ceiling_units,
        eligible_outcomes: "win".into(),
        per_player_per_day: 1,
        per_game_per_day: 100,
        effective_from: 0,
    };
    let funding = terms.reward_units * 4;
    let deposit = transfer(&base, &node, &owner, &payout_address, funding).await;
    blockchain.write().mine_block().expect("a block");
    let claim = proof(&service, &owner, "pool-fund", grid_chain, GRID_REGISTRY_ID, &deposit);
    let pool = service.pool_fund(GRID_REGISTRY_ID, &deposit, claim).await.expect("a confirmed deposit funds the pool");
    assert_eq!(pool.funded, funding, "the node's transfer is the pool's money");

    let summary = format!(
        "{}|{}|{}|{}|{}",
        terms.reward_units, terms.eligible_outcomes, terms.per_player_per_day, terms.per_game_per_day, terms.effective_from
    );
    let claim = proof(&service, &owner, "policy-propose", grid_chain, GRID_REGISTRY_ID, &summary);
    let proposed = service.policy_propose(GRID_REGISTRY_ID, terms, claim).await.expect("an owner may propose");
    let approved = service
        .platform_decide_policy(GRID_REGISTRY_ID, proposed.version, true, &ops, "within the ceilings")
        .expect("the platform approves within the ceiling");
    let award = approved.reward_units;
    assert_eq!(award, policy.grid.completion_ceiling_units, "the approved amount is the one proposed");

    // ---- 4. ten levels: every one recorded, none of them paid ---------------------------------
    let today = service.today();
    // A v2 board belongs to the wallet that will play it, so the day is asked for as this player.
    let player_bytes = UltraNet::games::roots::address_bytes(&player.address).expect("a wallet address");
    let day = service.grid_day(&today, &player_bytes).await.expect("today's puzzles");
    let levels = ultragrid::LEVELS_PER_DAY as u8;
    let request = |level: u8| GridAnswerRequest {
        address: player.address.clone(),
        date: today.clone(),
        level,
        answer: ultragrid::generate(&day.seed, level)
            .reference
            .iter()
            .map(|t| TurnInput { cell: t.cell, turns: t.turns })
            .collect(),
    };
    let mut completion = None;
    for level in 0..levels {
        let win = service.submit_grid_answer(request(level), None).await.expect("a verified level");
        assert!(win.win && win.verified, "level {level} is a real, replayed win");
        assert_eq!(
            (win.outcome, win.reward_units),
            (Some("recorded"), 0),
            "level {level} is recorded and pays nothing on its own"
        );
        // The day pays at the moment its tenth level is recorded, so that one answer is the only one after
        // which the pool holds anything.
        let pool = service.pool(GRID_REGISTRY_ID).unwrap();
        let reserved = if level + 1 == levels { award } else { 0 };
        assert_eq!(pool.reserved, reserved, "after level {level} the pool holds {reserved}");
        assert_eq!(service.wallet(&player.address).unwrap().credited_units, 0, "after level {level} no balance moves");
        if level + 1 == levels {
            completion = win.completion.clone();
        } else {
            assert!(win.completion.is_none(), "level {level} is not the day");
        }
    }

    // ---- 5. the tenth level finishes the day: one reservation, the policy's amount ------------
    let completion = completion.expect("the tenth level finishes the day");
    assert_eq!(
        (completion.outcome, completion.units),
        ("rewarded", award),
        "the day pays the approved amount, not a per-level figure"
    );
    let pool = service.pool(GRID_REGISTRY_ID).unwrap();
    assert_eq!(pool.reserved, award, "exactly one reservation, of exactly the policy's amount");
    // A reservation is a credit. The worker is what turns it into the transfer that pays it, so one round must
    // find the day's single credit and queue its single payout — never ten, one per level.
    assert!(service.process_pool_payout_once().await.expect("a worker round finds work"));
    let payouts = service.store().pool_payouts_for(GRID_REGISTRY_ID).unwrap();
    assert_eq!(payouts.len(), 1, "one payout for the whole day, never one per level");
    assert_eq!(payouts[0].amount_units, award, "for the policy's amount");
    assert!(
        matches!(payouts[0].state.as_str(), "signed" | "submitted"),
        "the day's money is on its way, not merely reserved: {}",
        payouts[0].state
    );
    assert_eq!(
        service.store().wins_for_player_day(GAME_GRID, &today, &player.address).unwrap().len(),
        levels as usize + 1,
        "ten level receipts and the one completion receipt"
    );
    assert_eq!(
        service.store().wins_for_player_day(GAME_GRID, &today, &player.address).unwrap().iter().filter(|w| w.item == "completion").count(),
        1,
        "the day is recorded once"
    );

    // ---- 6. nothing reached the legacy balance, and nothing reached the node -------------------
    let wallet = service.wallet(&player.address).unwrap();
    assert_eq!((wallet.credited_units, wallet.paid_units, wallet.available_units), (0, 0, 0), "no legacy credit path");
    assert_eq!(balance(&base, &player.address).await, PLAYER_START, "the player's L1 balance is untouched");

    // ---- 7. a replayed tenth answer adds nothing ----------------------------------------------
    let replay = service.submit_grid_answer(request(levels - 1), None).await.expect("a resubmission");
    assert!(replay.duplicate, "the same level submitted again adds nothing");
    let replay_completion = replay.completion.expect("and the day is still the day");
    assert_eq!((replay_completion.outcome, replay_completion.units), ("rewarded", award));
    let pool = service.pool(GRID_REGISTRY_ID).unwrap();
    assert_eq!(pool.reserved, award, "a replay reserves nothing further");
    assert_eq!(service.store().pool_payouts_for(GRID_REGISTRY_ID).unwrap().len(), 1, "and queues no second payout");

    println!(
        "REAL-NODE GRID COMPLETION OK: chain {} pool funded {} reserved {} award {} payout {:?} player {} credited 0",
        grid_chain, pool.funded, pool.reserved, award, payouts[0].payout_id, player.address
    );
    let _ = std::fs::remove_dir_all(&scratch);
}
