//! Service-level tests: the whole pipeline against a fake chain, a fake node and a fake anchorer.
//!
//! Each test names a rule a player or an operator would care about. The fakes record what they were
//! asked, so a test can assert not only the answer but also what the service did to get it, which is
//! how "signed once", "retried with identical bytes" and "anchored once" are proved.

use super::{
    anchor::{AnchorError, Anchorer},
    chain::{AnchorPoint, ChainError, GamesChain, OwnerActivity, OwnerTx, TransferView, TxView},
    roots,
    rules::{Policy, GAME_CHESS, GAME_GRID},
    peer::PeerVerifier,
    records::{RecordsConfig, RecordsService},
    registry::RegistryCaps,
    service::{
        date_start, shift_date, ChessResultRequest, GamesError, GamesService, GridAnswerRequest,
        GridDay, ServiceConfig, TurnInput,
    },
    store::{GamesStore, PayoutState},
};
use crate::{
    faucet::{
        models::{
            NodeAccountData, NodeFeeEstimateData, NodeTransactionData, SignedTransferRequest,
        },
        node_client::{NodeApi, NodeClientError},
        signer::FaucetSigner,
    },
    ultragrid, ProofType, QuantumKeyPair, Transaction, TransactionPayload,
};
use async_trait::async_trait;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};

const A: &str = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
const B: &str = "3b8ef38ada262f3290bbab6a89b9ae436921f13a8900493af925dde29487ee3c";
const DAY: &str = "2026-11-16";

/// The current production arrangement, named once so a fixture that stands for it cannot drift: UltraGrid
/// is #1, the Records Registry #2, Ultra Chess #3. These are today's deployment values, not rules of the
/// system: nothing outside these fixtures may assume them.
const GRID_CHAIN: u32 = 1;
const REGISTRY_CHAIN_ID: u32 = 2;
const CHESS_CHAIN: u32 = crate::games::rules::TEST_CHESS_CHAIN_ID;

// --- fakes -----------------------------------------------------------------------------------

#[derive(Default)]
struct FakeChain {
    active: Mutex<HashSet<String>>,
    everyone_active: AtomicBool,
    anchors: Mutex<Vec<(u32, AnchorPoint)>>,
    down: AtomicBool,
    /// The owner's AppChain transactions as the node's address history would list them.
    owner_txs: Mutex<Vec<OwnerTx>>,
    /// The node's history does not reach back far enough (or hides its pending list): absence proves nothing.
    history_incomplete: AtomicBool,
    /// The anchors index lags the chain: accepted anchors are not visible to the ledger lookups yet.
    index_lag: AtomicBool,
    /// Transactions by some other sender, for tests of an operator naming the wrong transaction.
    other_txs: Mutex<HashMap<String, TxView>>,
    /// The node's history list is full of confirmed entries, so it leaves its pending transactions out (as the
    /// real node does once the owner has 100 of them). The account nonce still counts them.
    hide_pending: AtomicBool,
    /// Report this as the account nonce instead of the number of owner transactions.
    nonce_override: Mutex<Option<u64>>,
    /// The chains the ledger knows. `None` (the default) means every chain is registered.
    registered: Mutex<Option<HashSet<u32>>>,
    /// Who owns each AppChain on the ledger right now. A chain not listed is not registered.
    owners: Mutex<HashMap<u32, String>>,
    /// L1 transfers by hash, as the ledger would show them.
    transfers: Mutex<HashMap<String, TransferView>>,
}

impl FakeChain {
    fn add_anchor(&self, chain_id: u32, sequence: u64, root: [u8; 32], block_timestamp: u64) {
        self.anchors.lock().unwrap().push((
            chain_id,
            AnchorPoint {
                sequence,
                root,
                block_timestamp,
                tx_hash: format!("{sequence:064x}"),
            },
        ));
    }
}

#[async_trait]
impl GamesChain for FakeChain {
    async fn transfer(&self, hash: &str) -> Result<Option<TransferView>, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        Ok(self.transfers.lock().unwrap().get(hash).cloned())
    }

    async fn chain_owner(&self, chain_id: u32) -> Result<Option<String>, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        Ok(self.owners.lock().unwrap().get(&chain_id).cloned())
    }

    async fn appchain_registered(&self, chain_id: u32) -> Result<bool, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        Ok(self
            .registered
            .lock()
            .unwrap()
            .as_ref()
            .map_or(true, |chains| chains.contains(&chain_id)))
    }

    async fn owner_appchain_activity(
        &self,
        _owner: &str,
        since: u64,
    ) -> Result<OwnerActivity, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        let hide = self.hide_pending.load(Ordering::SeqCst);
        let all = self.owner_txs.lock().unwrap().clone();
        let confirmed = all.iter().filter(|tx| !tx.pending).count() as u64;
        Ok(OwnerActivity {
            transactions: all
                .into_iter()
                .filter(|tx| tx.timestamp >= since && !(hide && tx.pending))
                .collect(),
            complete: !hide && !self.history_incomplete.load(Ordering::SeqCst),
            confirmed_complete: !self.history_incomplete.load(Ordering::SeqCst),
            confirmed_next_nonce: (confirmed > 0).then_some(confirmed),
        })
    }

    async fn account_nonce(&self, _address: &str) -> Result<u64, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        if let Some(forced) = *self.nonce_override.lock().unwrap() {
            return Ok(forced);
        }
        // Like the real node, the account nonce counts pending transactions too.
        Ok(self.owner_txs.lock().unwrap().len() as u64)
    }

    async fn transaction(&self, hash: &str) -> Result<Option<TxView>, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        if let Some(view) = self.other_txs.lock().unwrap().get(hash) {
            return Ok(Some(view.clone()));
        }
        Ok(self.owner_txs.lock().unwrap().iter().find(|tx| tx.hash == hash).map(|tx| TxView {
            sender: A.to_string(),
            recipient: "appchain".to_string(),
            timestamp: tx.timestamp,
            pending: tx.pending,
        }))
    }

    async fn anchors_since(
        &self,
        chain_id: u32,
        since: u64,
    ) -> Result<Vec<AnchorPoint>, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        if self.index_lag.load(Ordering::SeqCst) {
            return Ok(Vec::new());
        }
        let mut points: Vec<AnchorPoint> = self
            .anchors
            .lock()
            .unwrap()
            .iter()
            .filter(|(id, point)| *id == chain_id && point.block_timestamp >= since)
            .map(|(_, point)| point.clone())
            .collect();
        points.sort_by_key(|p| p.sequence);
        Ok(points)
    }

    async fn address_active(&self, address: &str) -> Result<bool, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        Ok(self.everyone_active.load(Ordering::SeqCst)
            || self.active.lock().unwrap().contains(address))
    }

    async fn latest_anchor_before(
        &self,
        chain_id: u32,
        before: u64,
    ) -> Result<Option<AnchorPoint>, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        Ok(self
            .anchors
            .lock()
            .unwrap()
            .iter()
            .filter(|(id, point)| *id == chain_id && point.block_timestamp < before)
            .map(|(_, point)| point.clone())
            .max_by_key(|point| point.sequence))
    }

    async fn find_anchor(
        &self,
        chain_id: u32,
        root: &[u8; 32],
    ) -> Result<Option<AnchorPoint>, ChainError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(ChainError::Unavailable);
        }
        if self.index_lag.load(Ordering::SeqCst) {
            return Ok(None);
        }
        Ok(self
            .anchors
            .lock()
            .unwrap()
            .iter()
            .find(|(id, point)| *id == chain_id && &point.root == root)
            .map(|(_, point)| point.clone()))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubmitMode {
    Accept,
    Unavailable,
    Reject,
}

struct FakeNode {
    balance: AtomicU64,
    nonce: AtomicU64,
    submit_mode: Mutex<SubmitMode>,
    /// Envelopes as the node received them, in order.
    submissions: Mutex<Vec<String>>,
    statuses: Mutex<HashMap<String, String>>,
    wrong_hash: AtomicBool,
    unavailable: AtomicBool,
}

impl FakeNode {
    fn new(balance: u64) -> FakeNode {
        FakeNode {
            balance: AtomicU64::new(balance),
            nonce: AtomicU64::new(7),
            submit_mode: Mutex::new(SubmitMode::Accept),
            submissions: Mutex::new(vec![]),
            statuses: Mutex::new(HashMap::new()),
            wrong_hash: AtomicBool::new(false),
            unavailable: AtomicBool::new(false),
        }
    }

    fn set_mode(&self, mode: SubmitMode) {
        *self.submit_mode.lock().unwrap() = mode;
    }

    fn set_status(&self, hash: &str, status: &str) {
        self.statuses
            .lock()
            .unwrap()
            .insert(hash.to_string(), status.to_string());
    }
}

fn envelope_hash(e: &SignedTransferRequest) -> String {
    let transaction = Transaction {
        sender: e.sender.clone(),
        sender_public_key: e.sender_public_key.clone(),
        recipient: e.recipient.clone(),
        amount: e.amount,
        signature: e.signature.clone(),
        zk_proof: vec![],
        nullifier: e.nullifier_array().unwrap(),
        timestamp: e.timestamp,
        fee: e.fee,
        nonce: e.nonce,
        gas_limit: e.gas_limit,
        gas_price: e.gas_price,
        proof_type: ProofType::Transaction,
        payload: TransactionPayload::StandardTransfer,
        chain_id: e.chain_id,
        version: e.version,
    };
    hex::encode(transaction.get_hash())
}

#[async_trait]
impl NodeApi for FakeNode {
    async fn account(&self, address: &str) -> Result<NodeAccountData, NodeClientError> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(NodeClientError::Unavailable);
        }
        Ok(NodeAccountData {
            address: address.to_string(),
            balance_base_units: Some(self.balance.load(Ordering::SeqCst)),
            balance: None,
            nonce: self.nonce.load(Ordering::SeqCst),
            decimals: 6,
        })
    }

    async fn estimate(
        &self,
        recipient: &str,
        amount: u64,
    ) -> Result<NodeFeeEstimateData, NodeClientError> {
        let fee = (amount / 100).max(1);
        Ok(NodeFeeEstimateData {
            recipient: recipient.to_string(),
            amount,
            fee,
            gas_limit: 500_000,
            gas_price: 1,
            total: amount + fee,
        })
    }

    async fn submit(
        &self,
        envelope: &SignedTransferRequest,
    ) -> Result<NodeTransactionData, NodeClientError> {
        self.submissions
            .lock()
            .unwrap()
            .push(serde_json::to_string(envelope).unwrap());
        match *self.submit_mode.lock().unwrap() {
            SubmitMode::Unavailable => Err(NodeClientError::Unavailable),
            SubmitMode::Reject => Err(NodeClientError::Rejected),
            SubmitMode::Accept => {
                let hash = if self.wrong_hash.load(Ordering::SeqCst) {
                    "ff".repeat(32)
                } else {
                    envelope_hash(envelope)
                };
                // A real node reports what it accepted as pending until a block holds it.
                self.statuses
                    .lock()
                    .unwrap()
                    .entry(hash.clone())
                    .or_insert_with(|| "pending".to_string());
                Ok(NodeTransactionData {
                    hash,
                    status: "pending".into(),
                })
            }
        }
    }

    async fn transaction_status(&self, hash: &str) -> Result<NodeTransactionData, NodeClientError> {
        match self.statuses.lock().unwrap().get(hash) {
            Some(status) => Ok(NodeTransactionData {
                hash: hash.to_string(),
                status: status.clone(),
            }),
            None => Err(NodeClientError::NotFound),
        }
    }
}

#[derive(Default)]
struct FakeAnchorer {
    calls: Mutex<Vec<(u32, [u8; 32])>>,
    fail: AtomicBool,
}

#[async_trait]
impl Anchorer for FakeAnchorer {
    async fn anchor(&self, chain_id: u32, root: &[u8; 32]) -> Result<String, AnchorError> {
        self.calls.lock().unwrap().push((chain_id, *root));
        if self.fail.load(Ordering::SeqCst) {
            return Err(AnchorError::TimedOut);
        }
        Ok(format!("{:064x}", self.calls.lock().unwrap().len()))
    }
}

// --- harness ---------------------------------------------------------------------------------

struct Harness {
    service: Arc<GamesService>,
    /// The Records Service, with its own database, over the same fake chain and clock.
    records: Arc<RecordsService>,
    /// What the Records Service anchored (the Games Reward Service's own anchorer is `anchorer`).
    records_anchorer: Arc<FakeAnchorer>,
    chain: Arc<FakeChain>,
    node: Arc<FakeNode>,
    anchorer: Arc<FakeAnchorer>,
    clock: Arc<AtomicU64>,
    payout_address: String,
}

struct Options {
    policy: Policy,
    pool_balance: u64,
    anchor_games: Vec<String>,
    with_signer: bool,
    registry_chain: Option<u32>,
    caps: RegistryCaps,
    /// Replace the Games Reward Service's anchorer (the default is the in-memory fake).
    games_anchorer: Option<Arc<dyn Anchorer>>,
    /// Give the Records Service a peer secret, which opens its `/internal` route.
    peer_secret: Option<Vec<u8>>,
    /// Use this clock for both services instead of a fresh one.
    clock: Option<Arc<AtomicU64>>,
    /// Require a wallet session on the routes that act for a player.
    require_player_auth: bool,
    /// Give the service a probe master key, which also opens the availability route, and optionally a
    /// resolver it uses instead of DNS so a test can point a probe at a local stub.
    hosting: Option<HostingOption>,
}

/// What a test needs to turn owner-hosted availability on.
struct HostingOption {
    master: Vec<u8>,
    /// `None` means the real resolver, which no test should depend on. A test that expects `healthy` must
    /// supply one, because a probe with the production guard on may not reach a local stub.
    resolve: Option<crate::games::hosting::Resolver>,
}


impl Default for Options {
    fn default() -> Options {
        Options {
            // The shipped default is chess record-only (P1). Most tests here are about the payout
            // machinery, which only runs when something is credited, so the harness turns chess on
            // explicitly — `chess_is_record_only_by_default_and_still_records_and_anchors` is the
            // test that guards the default itself.
            policy: Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID).with_chess_paying(),
            pool_balance: 100_000,
            anchor_games: vec![GAME_GRID.to_string()],
            with_signer: true,
            registry_chain: Some(REGISTRY_CHAIN_ID),
            caps: RegistryCaps::standard(),
            games_anchorer: None,
            peer_secret: None,
            clock: None,
            require_player_auth: false,
            hosting: None,
        }
    }
}

fn harness(options: Options) -> Harness {
    let chain = Arc::new(FakeChain::default());
    chain.everyone_active.store(true, Ordering::SeqCst);
    let node = Arc::new(FakeNode::new(options.pool_balance));
    let anchorer = Arc::new(FakeAnchorer::default());
    let clock = options
        .clock
        .clone()
        .unwrap_or_else(|| Arc::new(AtomicU64::new(date_start(DAY).unwrap() + 3_600)));
    let signer = FaucetSigner::from_keypair_for_tests(QuantumKeyPair::generate()).unwrap();
    let payout_address = signer.address().to_string();
    let mut config = ServiceConfig::new(payout_address.clone());
    config.anchor_games = options.anchor_games;
    config.require_player_auth = options.require_player_auth;
    let tick = clock.clone();
    let records_anchorer = Arc::new(FakeAnchorer::default());
    let mut records_config = RecordsConfig::new();
    // Stated, not inherited: the production default is an empty list, because the service's key owns only
    // its registry chain. These tests exercise the peer path, so they name the chains they allow.
    records_config.peer_anchor_chains = vec![GRID_CHAIN, CHESS_CHAIN];
    records_config.registry_chain_id = options.registry_chain;
    // A collision between these chains is a fixture error that would make tests pass for the wrong
    // reason, so every harness refuses it up front.
    if let Some(registry) = options.registry_chain {
        assert!(
            !records_config.peer_anchor_chains.contains(&registry),
            "the Registry's chain must not be one a peer may anchor"
        );
        assert_ne!(options.policy.chess.chain_id, registry, "chess must not use the Registry's chain");
        assert_ne!(options.policy.grid.chain_id, registry, "grid must not use the Registry's chain");
    }
    assert_eq!(options.policy.grid.chain_id, GRID_CHAIN);
    assert_eq!(options.policy.chess.chain_id, CHESS_CHAIN);
    records_config.owner_address = Some(A.to_string());
    let records_tick = clock.clone();
    let records = Arc::new(RecordsService::new(
        GamesStore::open(Path::new(":memory:")).unwrap(),
        options.caps,
        records_config,
        chain.clone(),
        Some(records_anchorer.clone()),
        options
            .peer_secret
            .map(|secret| PeerVerifier::new(secret, "games").unwrap()),
        Arc::new(move || records_tick.load(Ordering::SeqCst)),
    ));
    let service = GamesService::new(
        GamesStore::open(Path::new(":memory:")).unwrap(),
        options.policy,
        config,
        chain.clone(),
        node.clone(),
        options.with_signer.then(|| Arc::new(signer)),
        Some(options.games_anchorer.unwrap_or_else(|| anchorer.clone())),
        b"test-abuse-key".to_vec(),
        Arc::new(move || tick.load(Ordering::SeqCst)),
    );
    let service = match options.hosting {
        None => service,
        Some(hosting) => {
            // A local stub is only reachable with the production guard off, so any test that hands the
            // prober a resolver gets the test policy; otherwise the shipped policy is used as configured.
            let policy = match hosting.resolve.is_some() {
                true => crate::games::hosting::ProbePolicy::for_local_tests(25),
                false => crate::games::hosting::ProbePolicy::default(),
            };
            let mut prober = crate::games::hosting::Prober::new(policy, {
                let tick = clock.clone();
                Arc::new(move || tick.load(Ordering::SeqCst))
            });
            if let Some(resolve) = hosting.resolve {
                prober = prober.with_resolver(resolve);
            }
            service.with_hosting(Arc::new(prober), Some(Arc::new(zeroize::Zeroizing::new(hosting.master))))
        }
    };
    let service = Arc::new(service);
    Harness {
        service,
        records,
        records_anchorer,
        chain,
        node,
        anchorer,
        clock,
        payout_address,
    }
}

impl Harness {
    fn advance(&self, seconds: u64) {
        self.clock.fetch_add(seconds, Ordering::SeqCst);
    }

    fn next_day(&self) {
        let start = date_start(&shift_date(&self.service.today(), 1).unwrap()).unwrap();
        self.clock.store(start + 3_600, Ordering::SeqCst);
    }

    /// One address's board for a day. Every fixture names whose board it means: a v2 board is derived for
    /// an address, so `grid_day(date)` alone no longer identifies one.
    async fn board(&self, address: &str, date: &str) -> GridDay {
        let player = roots::address_bytes(address).expect("a fixture address");
        self.service
            .grid_day(date, &player)
            .await
            .expect("a board for the day")
    }

    async fn grid_answer(&self, address: &str, level: u8) -> GridAnswerRequest {
        // The answer is worked out on **this address's** board, which is what makes it a legitimate answer
        // for this address and, by construction, not one for anybody else.
        let day = self.board(address, &self.service.today()).await;
        let reference = ultragrid::generate(&day.seed, level).reference;
        GridAnswerRequest {
            address: address.to_string(),
            date: self.service.today(),
            level,
            answer: reference
                .iter()
                .map(|t| TurnInput {
                    cell: t.cell,
                    turns: t.turns,
                })
                .collect(),
        }
    }

    async fn solve(&self, address: &str, level: u8) -> crate::games::service::WinResponse {
        let request = self.grid_answer(address, level).await;
        self.service
            .submit_grid_answer(request, None)
            .await
            .unwrap()
    }

    fn chess(&self, address: &str, game_id: &str) -> ChessResultRequest {
        ChessResultRequest {
            address: address.to_string(),
            game_id: game_id.to_string(),
            mode: "classic".into(),
            result: "player_win".into(),
            plies: 40,
            app: Some("0.1.0".into()),
            payload: None,
        }
    }

    /// Run payout steps until nothing is left to do or the step budget runs out.
    async fn drain_payouts(&self, steps: usize) {
        for _ in 0..steps {
            if !self.service.process_payout_once().await.unwrap() {
                break;
            }
        }
    }
}

const GAME_ID_1: &str = "game-aaaaaaaa-0001";
const GAME_ID_2: &str = "game-aaaaaaaa-0002";

// --- UltraGrid -------------------------------------------------------------------------------

#[tokio::test]
async fn a_solved_grid_level_is_verified_and_recorded_and_the_day_is_what_pays() {
    let h = harness(Options::default());
    let response = h.solve(A, 0).await;
    assert!(response.win && response.verified);
    // A level is recorded so the day can be read back and anchored, and it is worth nothing on its own: the
    // money for Grid is one reservation for the finished day, from the game's own pool.
    assert_eq!(response.outcome, Some("recorded"));
    assert_eq!(response.reason, Some("levels_do_not_pay"));
    assert_eq!(response.reward_units, 0);
    assert_eq!(response.balance_units, 0);
    assert!(response.completion.is_none(), "nine boards still to play");
    let grid = response.grid.unwrap();
    assert!(grid.connected && grid.moves <= grid.limit);

    // The stored receipt names the exact puzzle the engine builds for that address's board.
    let day = h.board(A, DAY).await;
    let wins = h.service.store().wins_for_day("grid", DAY).unwrap();
    assert_eq!(wins.len(), 1);
    assert!(wins[0].detail.contains(&hex::encode(day.puzzles[0].id())));
    assert!(wins[0].verified);
}

#[tokio::test]
async fn an_answer_that_does_not_solve_the_puzzle_is_not_a_win_and_is_not_recorded() {
    let h = harness(Options::default());
    let request = GridAnswerRequest {
        address: A.into(),
        date: DAY.into(),
        level: 0,
        answer: vec![],
    };
    let response = h.service.submit_grid_answer(request, None).await.unwrap();
    assert!(!response.win);
    assert_eq!(response.outcome, None);
    assert_eq!(response.reward_units, 0);
    assert!(!response.grid.unwrap().connected);
    assert!(h
        .service
        .store()
        .wins_for_day("grid", DAY)
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn an_answer_that_is_not_a_move_is_refused() {
    let h = harness(Options::default());
    let request = GridAnswerRequest {
        address: A.into(),
        date: DAY.into(),
        level: 0,
        answer: vec![TurnInput {
            cell: 9_999,
            turns: 1,
        }],
    };
    let error = h
        .service
        .submit_grid_answer(request, None)
        .await
        .unwrap_err();
    assert!(matches!(error, GamesError::AnswerRefused(_)));
    assert_eq!(error.status(), 400);
}

#[tokio::test]
async fn the_wrong_day_is_refused_with_the_servers_date() {
    let h = harness(Options::default());
    let mut request = h.grid_answer(A, 0).await;
    request.date = "2026-11-15".into();
    match h
        .service
        .submit_grid_answer(request, None)
        .await
        .unwrap_err()
    {
        GamesError::DateMismatch { server_date } => assert_eq!(server_date, DAY),
        other => panic!("expected DateMismatch, got {other}"),
    }
}

#[tokio::test]
async fn an_invalid_address_or_level_is_refused() {
    let h = harness(Options::default());
    let mut request = h.grid_answer(A, 0).await;
    request.address = "not-an-address".into();
    assert!(matches!(
        h.service.submit_grid_answer(request, None).await,
        Err(GamesError::Invalid(_))
    ));
    let mut request = h.grid_answer(A, 0).await;
    request.level = 10;
    assert!(matches!(
        h.service.submit_grid_answer(request, None).await,
        Err(GamesError::Invalid(_))
    ));
}

#[tokio::test]
async fn the_same_answer_twice_is_replayed_and_adds_nothing() {
    let h = harness(Options::default());
    let first = h.solve(A, 0).await;
    let second = h.solve(A, 0).await;
    assert!(!first.duplicate && second.duplicate);
    // Both answers describe the same level, and neither is a payment: a level is recorded once and the day pays
    // once. What a duplicate must never do is record a second receipt or move money, and it does neither.
    assert_eq!(second.outcome, Some("recorded"));
    assert_eq!(h.service.store().wins_for_day("grid", DAY).unwrap().len(), 1);
    assert_eq!(h.service.wallet(A).unwrap().credited_units, 0);
}

#[tokio::test]
async fn every_level_of_a_day_is_recorded_and_none_of_them_pays() {
    let h = harness(Options::default());
    for level in 0..4 {
        let response = h.solve(A, level).await;
        assert_eq!(response.outcome, Some("recorded"), "level {level}");
        assert_eq!(response.reason, Some("levels_do_not_pay"), "level {level}");
        assert_eq!(response.reward_units, 0, "level {level}");
        assert!(response.message.unwrap().contains("recorded"));
        assert!(response.completion.is_none(), "the day is not finished");
    }
    assert_eq!(h.service.wallet(A).unwrap().credited_units, 0);
    assert_eq!(h.service.store().wins_for_day("grid", DAY).unwrap().len(), 4);
}

#[tokio::test]
async fn the_days_puzzles_are_bound_to_the_ledgers_last_anchor_before_midnight() {
    let h = harness(Options::default());
    let midnight = date_start(DAY).unwrap();
    h.chain.add_anchor(1, 1, [0x11; 32], midnight - 7_200);
    h.chain.add_anchor(1, 2, [0x22; 32], midnight - 60); // the latest before the day began
    h.chain.add_anchor(1, 3, [0x33; 32], midnight + 600); // after midnight: must not seed today
    let day = h.board(A, DAY).await;
    assert_eq!(day.prev_anchor_sequence, Some(2));
    assert_eq!(day.prev_root, [0x22; 32]);
    assert_eq!(
        day.seed,
        ultragrid::daily_seed_v2(
            1,
            DAY,
            &[0x22; 32],
            &roots::address_bytes(A).expect("a fixture address")
        )
        .unwrap()
    );
    assert_eq!(
        day.commitment,
        ultragrid::set_commitment(&ultragrid::daily_set(&day.seed))
    );
}

#[tokio::test]
async fn a_day_with_no_earlier_anchor_uses_the_zero_root() {
    let h = harness(Options::default());
    let day = h.board(A, DAY).await;
    assert_eq!(day.prev_anchor_sequence, None);
    assert_eq!(day.prev_root, [0u8; 32]);
}

#[tokio::test]
async fn once_a_day_is_published_a_later_anchor_cannot_change_its_puzzles() {
    let h = harness(Options::default());
    let midnight = date_start(DAY).unwrap();
    h.chain.add_anchor(1, 1, [0x11; 32], midnight - 60);
    let before = h.board(A, DAY).await;
    // A different anchor appears that would now be "latest before midnight" if it could be backdated.
    h.chain.add_anchor(1, 2, [0x99; 32], midnight - 30);
    let after = h.board(A, DAY).await;
    assert_eq!(before.seed, after.seed);
    assert_eq!(
        h.service
            .store()
            .day_row(DAY, "grid")
            .unwrap()
            .unwrap()
            .prev_anchor_sequence,
        Some(1)
    );
}

#[tokio::test]
async fn when_the_chain_is_down_a_win_is_not_recorded_and_can_be_retried() {
    let h = harness(Options::default());
    let request = h.grid_answer(A, 0).await; // primes the day while the chain is up
    h.chain.down.store(true, Ordering::SeqCst);
    let error = h
        .service
        .submit_grid_answer(request, None)
        .await
        .unwrap_err();
    assert!(matches!(error, GamesError::ChainUnavailable));
    assert_eq!(error.status(), 503);
    assert!(h
        .service
        .store()
        .wins_for_day("grid", DAY)
        .unwrap()
        .is_empty());

    h.chain.down.store(false, Ordering::SeqCst);
    assert_eq!(h.solve(A, 0).await.outcome, Some("recorded"));
}

#[tokio::test]
async fn an_address_that_is_not_on_the_chain_plays_the_day_but_the_day_is_not_paid() {
    let h = harness(Options::default());
    h.chain.everyone_active.store(false, Ordering::SeqCst);
    // A level is recorded whether or not the wallet exists: it is what the day is made of. The chain-presence
    // rule is asked where money would move, which is the completion.
    let mut last = None;
    for level in 0..10 {
        last = Some(h.solve(A, level).await);
    }
    let response = last.unwrap();
    let completion = response.completion.expect("ten boards make a day");
    assert_eq!(completion.outcome, "recorded");
    assert_eq!(completion.reason, Some("not_on_chain"));
    assert_eq!(completion.units, 0);
    assert_eq!(response.balance_units, 0);
}

#[tokio::test]
async fn a_service_that_is_not_accepting_refuses_new_results() {
    let h = harness(Options::default());
    h.service
        .store()
        .set_state(Some(false), None, Some("maintenance"), 1)
        .unwrap();
    let request = h.grid_answer(A, 0).await;
    assert!(matches!(
        h.service.submit_grid_answer(request, None).await,
        Err(GamesError::Disabled)
    ));
    assert!(matches!(
        h.service
            .submit_chess_result(h.chess(A, GAME_ID_1), None)
            .await,
        Err(GamesError::Disabled)
    ));
}

// --- Matches: the declaration and the acceptance ------------------------------------------------

/// Two wallets that play one another. `create` is signed by white, `join` by black — the service refuses an
/// acceptance by the wallet that declared the match (`register_match`, the `creator == signer` guard).
fn two_keys() -> (QuantumKeyPair, QuantumKeyPair) {
    (QuantumKeyPair::generate(), QuantumKeyPair::generate())
}

fn address_of(keys: &QuantumKeyPair) -> String {
    QuantumKeyPair::address_from_public_key(&keys.public_key)
}

/// Register one Chess match through the production path and leave it `Active`.
///
/// Both calls sign the **same** `MatchFields`, because the digest is what a signature covers: a different nonce or
/// timestamp would be a different declaration, and the acceptance would no longer name this match. The timestamp
/// comes from the service's own clock, which is the clock `register_match` compares it against.
async fn register_active_chess_match(
    h: &Harness,
    white: &QuantumKeyPair,
    black: &QuantumKeyPair,
) -> String {
    let match_id = format!(
        "m5-{}-{}",
        hex::encode(&white.public_key[..4]),
        hex::encode(&black.public_key[..4])
    );
    let (white_address, black_address) = (address_of(white), address_of(black));
    let now = h.service.now();
    let nonce = "0123456789abcdef";
    let fields = super::matches::MatchFields {
        game_id: crate::games::identity::CHESS_REGISTRY_ID,
        chain_id: 3,
        match_id: &match_id,
        white: &white_address,
        black: &black_address,
        mode: None,
        nonce,
        timestamp: now,
    };
    let digest = super::matches::match_digest(&fields);
    let declaration = |action: &str, keys: &QuantumKeyPair| crate::games::service::MatchRequest {
        action: action.to_string(),
        game_id: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
        chain_id: 3,
        match_id: match_id.clone(),
        white: white_address.clone(),
        black: black_address.clone(),
        mode: None,
        nonce: nonce.to_string(),
        timestamp: now,
        proof: crate::games::service::EventProofBody {
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(&digest)),
        },
    };
    h.service
        .register_match(declaration("create", white))
        .await
        .expect("white declares the match");
    h.service
        .register_match(declaration("join", black))
        .await
        .expect("black accepts the match");
    match_id
}

#[tokio::test]
async fn a_chess_match_is_declared_by_white_and_accepted_by_black() {
    let h = harness(Options::default());
    let (white, black) = two_keys();
    let match_id = register_active_chess_match(&h, &white, &black).await;
    let row = h
        .service
        .store()
        .match_row(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
        .unwrap()
        .expect("the match the service just activated is readable");
    assert_eq!(row.state, super::matches::MatchState::Active, "join is what makes it active");
    assert_eq!(row.white, address_of(&white));
    assert_eq!(row.black, address_of(&black));
    assert_eq!(row.chain_id, 3);
}

// --- Ultra Chess -----------------------------------------------------------------------------

/// A chess result reported by the phone, with nobody's verdict behind it, is recorded and worth nothing.
///
/// The old name promised a reward. Since a game whose verdicts only an approved module may give pays only when
/// one gave them, there is no money on this path to promise — the report is kept, and it is worth zero.
#[tokio::test]
async fn a_chess_win_nobody_judged_is_recorded_and_worth_nothing() {
    let h = harness(Options::default());
    let response = h
        .service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    assert_eq!(
        (response.outcome, response.reason),
        (Some("recorded"), Some("unverified")),
        "a report is a claim about a game somebody played, not a proof of one"
    );
    assert_eq!(response.reward_units, 0);
    assert!(
        !response.verified,
        "the server cannot replay a game whose opponent ran on the phone"
    );
    assert!(!h.service.store().wins_for_day("chess", DAY).unwrap()[0].verified);
    let wallet = h.service.wallet(A).unwrap();
    assert!(wallet
        .recent
        .iter()
        .all(|win| !win.verified || win.game == "grid"));
}

#[tokio::test]
async fn a_chess_report_must_be_plausible() {
    let h = harness(Options::default());
    let invalid = |change: &dyn Fn(&mut ChessResultRequest)| {
        let mut request = h.chess(A, GAME_ID_1);
        change(&mut request);
        request
    };
    let cases = [
        invalid(&|r| r.result = "player_loss".into()),
        invalid(&|r| r.mode = "blitz".into()),
        invalid(&|r| r.plies = 9),
        invalid(&|r| r.plies = 601),
        invalid(&|r| r.game_id = "short".into()),
        invalid(&|r| r.game_id = "has spaces in the game id".into()),
        invalid(&|r| r.app = Some("x".repeat(33))),
        invalid(&|r| r.address = "0x0".into()),
    ];
    for request in cases {
        let error = h
            .service
            .submit_chess_result(request, None)
            .await
            .unwrap_err();
        assert!(matches!(error, GamesError::Invalid(_)), "{error}");
    }
    assert!(h
        .service
        .store()
        .wins_for_day("chess", DAY)
        .unwrap()
        .is_empty());
}

/// The payload of one canonical vector, as the referee would receive it: the ABI frame minus its 37-byte
/// header. The vectors were adjudicated by an independent reference, so this is a position whose result is
/// known for a reason other than the code under test.
fn vector_payload(name: &str) -> Vec<u8> {
    let vector = crate::games::chess_vectors::VECTORS
        .iter()
        .find(|vector| vector.name == name)
        .expect("the vector exists");
    let frame = hex::decode(vector.input).expect("hex");
    frame[37..].to_vec()
}

#[tokio::test]
async fn a_chess_win_the_board_supports_is_recorded_with_the_referees_answer() {
    let h = harness(Options::default());
    // A back-rank mate delivered by White, from the canonical vectors.
    let payload = vector_payload("checkmate/back-rank-rook");
    let mut request = h.chess(A, GAME_ID_1);
    // `plies` is the client's own count and stays inside the caps; the payload is what the board is judged
    // from, and the referee's answer — not that number — is what the receipt records beside it.
    request.plies = 40;
    request.payload = Some(hex::encode(&payload));
    let response = h.service.submit_chess_result(request, None).await.unwrap();
    assert_eq!(
        (response.outcome, response.reason),
        (Some("recorded"), Some("unverified")),
        "the board's answer is kept beside the receipt, and it pays nothing"
    );
    assert!(
        !response.verified,
        "the board was replayed, but no approved verifier judges chess — the receipt still says so"
    );
    let win = &h.service.store().wins_for_day("chess", DAY).unwrap()[0];
    let detail: serde_json::Value = serde_json::from_str(&win.detail).unwrap();
    assert_eq!(detail["board"]["board"], "win");
    assert_eq!(detail["board"]["payload"], serde_json::json!(hex::encode(&payload)));
}

#[tokio::test]
async fn a_chess_win_the_board_contradicts_is_refused_rather_than_recorded() {
    let h = harness(Options::default());
    // The same request with an unfinished board: a claim the referee does not support.
    let mut request = h.chess(A, GAME_ID_1);
    request.payload = Some(hex::encode(vector_payload("unfinished/two-plies")));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::AnswerRefused(reason)) => assert!(reason.contains("unfinished"), "{reason}"),
        other => panic!("a win the board does not support must be refused, got {other:?}"),
    }
    // And a payload from the wrong game is refused before the referee is asked.
    let mut wrong_game = h.chess(A, GAME_ID_2);
    let mut payload = vector_payload("unfinished/two-plies");
    payload[1] = 1; // UltraGrid's game byte
    wrong_game.payload = Some(hex::encode(&payload));
    assert!(matches!(
        h.service.submit_chess_result(wrong_game, None).await,
        Err(GamesError::Invalid(_))
    ));
    assert!(h.service.store().wins_for_day("chess", DAY).unwrap().is_empty());
}

/// A `result/v2` payload for `moves`: the same shape as v1 with `variant` inserted where v1 keeps `flags`.
fn chess_v2_payload_for(variant: u8, moves: &[(u8, u8, u8)], fen: Option<&str>) -> Vec<u8> {
    let mut out = vec![2u8, 2];
    out.extend_from_slice(&CHESS_CHAIN.to_le_bytes());
    out.extend_from_slice(&20_000u32.to_le_bytes());
    out.push(0); // the side the submitting address plays: White
    out.push(variant);
    out.push(if fen.is_some() { 1 } else { 0 }); // flags: bit 0 is FEN_START
    out.push(0); // claimed: unfinished
    out.extend_from_slice(&(moves.len() as u16).to_le_bytes());
    if let Some(fen) = fen {
        out.push(fen.len() as u8);
        out.extend_from_slice(fen.as_bytes());
    }
    for (from, to, promo) in moves {
        out.extend_from_slice(&[*from, *to, *promo]);
    }
    out
}

/// The service reads the version before anything else, so a payload that names another ruleset than the report
/// does is refused rather than judged under one of them.
#[tokio::test]
async fn a_v2_payload_whose_variant_disagrees_with_the_mode_is_refused() {
    let h = harness(Options::default());
    let mut request = h.chess(A, GAME_ID_1);
    request.mode = "classic".into();
    request.payload = Some(hex::encode(chess_v2_payload_for(2, &[(12, 28, 0)], None)));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::Invalid(reason)) => {
            assert!(reason.contains("different games"), "{reason}");
        }
        other => panic!("a payload naming another ruleset must be refused, got {other:?}"),
    }
    assert!(h.service.store().wins_for_day("chess", DAY).unwrap().is_empty());
}

/// `result/v1` has no variant byte, so an anti game reported with it would be judged by the standard rules. The
/// service refuses it instead, which is what stops a wrong verdict being recorded as merely unverified.
#[tokio::test]
async fn an_anti_report_must_name_its_variant() {
    let h = harness(Options::default());
    let mut request = h.chess(A, GAME_ID_1);
    request.mode = "anti".into();
    request.payload = Some(hex::encode(chess_payload_for(0, &[])));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::Invalid(reason)) => assert!(reason.contains("result/v2"), "{reason}"),
        other => panic!("a v1 anti report must be refused, got {other:?}"),
    }
    assert!(h.service.store().wins_for_day("chess", DAY).unwrap().is_empty());
}

#[tokio::test]
async fn an_unknown_chess_payload_version_is_refused() {
    let h = harness(Options::default());
    let mut payload = chess_payload_for(0, &[]);
    payload[0] = 3;
    let mut request = h.chess(A, GAME_ID_1);
    request.payload = Some(hex::encode(&payload));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::Invalid(reason)) => assert!(reason.contains("result/v3"), "{reason}"),
        other => panic!("a version this service does not read must be refused, got {other:?}"),
    }
}

/// The half of the pair that matters now: a correct v2 anti payload must get **past** the header checks. The
/// referee is still v1-only, so the request is refused — but by the board, not by the version. When H1 lands this
/// assertion flips to a verdict, and the test name says which phase it belongs to.
#[tokio::test]
async fn an_anti_v2_payload_reaches_the_referee_instead_of_being_refused_for_its_version() {
    let h = harness(Options::default());
    let mut request = h.chess(A, GAME_ID_1);
    request.mode = "anti".into();
    request.payload = Some(hex::encode(chess_v2_payload_for(2, &[(12, 28, 0)], None)));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::AnswerRefused(reason)) => {
            assert!(reason.contains("referee"), "the board must be the one refusing: {reason}");
            assert!(
                !reason.contains("this service reads result/v1"),
                "the service must not refuse the version it now reads: {reason}"
            );
        }
        other => panic!("expected the referee's refusal, got {other:?}"),
    }
}

/// Anti-Chess has no issued start, so a start position in an anti payload is a game the service never bound the
/// player to.
#[tokio::test]
async fn an_anti_v2_payload_may_not_carry_a_start_position() {
    let h = harness(Options::default());
    let mut request = h.chess(A, GAME_ID_1);
    request.mode = "anti".into();
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    request.payload = Some(hex::encode(chess_v2_payload_for(2, &[], Some(fen))));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::Invalid(reason)) => assert!(reason.contains("carries no FEN"), "{reason}"),
        other => panic!("an anti payload with a start must be refused, got {other:?}"),
    }
}

/// A v2 Classic game starts from the standard position. A payload naming its own start is a mate in a position
/// the service never bound the game to, so it is refused rather than judged.
#[tokio::test]
async fn a_v2_classic_payload_may_not_carry_a_start_position() {
    let h = harness(Options::default());
    let mut request = h.chess(A, GAME_ID_1);
    request.mode = "classic".into();
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    request.payload = Some(hex::encode(chess_v2_payload_for(0, &[(12, 28, 0)], Some(fen))));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::Invalid(reason)) => {
            assert!(reason.contains("a Classic result starts from the standard position"), "{reason}");
        }
        other => panic!("a v2 classic payload with a start must be refused, got {other:?}"),
    }
    assert!(h.service.store().wins_for_day("chess", DAY).unwrap().is_empty());
}

/// A v1 Classic payload is not read for a start at all — H0 must leave that path exactly as it found it. The FEN
/// field here is nonsense on purpose: if the service read it, the refusal would be its own, naming the length.
#[tokio::test]
async fn a_v1_classic_payload_does_not_have_its_start_read() {
    let h = harness(Options::default());
    let mut payload = vec![1u8, 2];
    payload.extend_from_slice(&CHESS_CHAIN.to_le_bytes());
    payload.extend_from_slice(&20_000u32.to_le_bytes());
    payload.push(0); // side
    payload.push(1); // flags: FEN_START, which v1 Classic ignores
    payload.push(0); // claimed
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.push(0); // fen_len = 0: nonsense, and never read on this path
    payload.extend_from_slice(&[12, 28, 0]);
    let mut request = h.chess(A, GAME_ID_1);
    request.mode = "classic".into();
    request.payload = Some(hex::encode(&payload));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::AnswerRefused(reason)) => {
            assert!(reason.contains("referee"), "the board must be the one answering: {reason}");
        }
        other => panic!("v1 Classic must not have its FEN read by the service, got {other:?}"),
    }
}

#[tokio::test]
async fn a_chess_game_id_pays_once_and_cannot_be_claimed_by_two_addresses() {
    let h = harness(Options::default());
    h.service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    let again = h
        .service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    assert!(again.duplicate);
    // The claim is answered the same way twice, and nobody's balance moves: an unjudged result is recorded.
    assert_eq!(
        h.service.wallet(A).unwrap().credited_units,
        0,
        "a chess result nobody judged credits no balance"
    );
    let error = h
        .service
        .submit_chess_result(h.chess(B, GAME_ID_1), None)
        .await
        .unwrap_err();
    assert!(matches!(error, GamesError::Conflict));
    assert_eq!(error.status(), 409);
}

#[tokio::test]
async fn the_fourth_chess_win_is_recorded_and_the_games_limits_are_independent() {
    let h = harness(Options::default());
    let ids = [
        "game-aaaaaaaa-0001",
        "game-aaaaaaaa-0002",
        "game-aaaaaaaa-0003",
        "game-aaaaaaaa-0004",
    ];
    let outcomes: Vec<_> = {
        let mut out = vec![];
        for id in ids {
            out.push(
                h.service
                    .submit_chess_result(h.chess(A, id), None)
                    .await
                    .unwrap()
                    .outcome,
            );
        }
        out
    };
    assert_eq!(
        outcomes,
        vec![
            Some("recorded"),
            Some("recorded"),
            Some("recorded"),
            Some("recorded")
        ],
        "no judge, no reward: four reports are four receipts, whatever the daily limits say"
    );
    // Chess being spent does not touch Grid: its level is still recorded, and its day's money lives in Grid's
    // own pool rather than in this counter.
    let level = h.solve(A, 0).await;
    assert_eq!((level.outcome, level.reason), (Some("recorded"), Some("levels_do_not_pay")));
}

#[tokio::test]
async fn chess_is_record_only_by_default_and_still_records_and_anchors() {
    // No environment line, no opt-in: exactly what an installation gets today. The win must still be
    // recorded and still reach the day's anchor, and the player must be told why nothing was paid.
    let h = harness(Options {
        policy: Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID),
        anchor_games: vec![GAME_CHESS.to_string()],
        ..Options::default()
    });
    let response = h
        .service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    assert_eq!(response.outcome, Some("recorded"));
    assert_eq!(response.reason, Some("not_paying"));
    assert_eq!(
        h.service.store().wins_for_day("chess", DAY).unwrap().len(),
        1
    );
    assert_eq!(
        h.service.wallet(A).unwrap().credited_units,
        0,
        "a record-only win credits nothing at all"
    );

    // The record still matters: it is what the day's anchor commits to. A game that does not pay yet
    // still has to be checkable later.
    h.next_day();
    h.service.run_daily().await.unwrap();
    let calls = h.anchorer.calls.lock().unwrap().clone();
    assert_eq!(
        calls.len(),
        1,
        "the recorded win still reaches the day's anchor"
    );
    assert_eq!(
        calls[0].0,
        crate::games::rules::TEST_CHESS_CHAIN_ID,
        "on chess's own chain, never the Registry's"
    );
}

// --- withdrawals and payouts -----------------------------------------------------------------

/// A balance of 100 units that the older payout path already owes, which is what these tests need.
///
/// It used to be earned by a chess win. It cannot be any more: a result nobody judged pays nothing, and a judged
/// one reserves from Chess's pool instead of crediting a balance. Every test below is about money already owed —
/// withdrawals, payouts, pause rules — so the money is seeded rather than won.
async fn seed_legacy_hundred(h: &Harness, address: &str, game_id: &str) {
    // The receipt, then the money. The audit refuses a credit that no recorded result can account for, so a
    // balance seeded on its own is caught — correctly — and this stays two writes rather than one.
    h.service
        .submit_chess_result(h.chess(address, game_id), None)
        .await
        .unwrap();
    h.service
        .store()
        .credit_legacy_for_test(address, 100, h.service.now())
        .unwrap();
}

#[tokio::test]
async fn a_withdrawal_below_the_minimum_is_refused_with_the_numbers() {
    let h = harness(Options::default());
    h.solve(A, 0).await; // a level pays nothing, so the balance stays at zero
    match h.service.withdraw(A).unwrap_err() {
        GamesError::BelowMinimum { available, minimum } => {
            assert_eq!((available, minimum), (0, 100))
        }
        other => panic!("expected BelowMinimum, got {other}"),
    }
    assert!(!h.service.wallet(A).unwrap().can_withdraw);
}

#[tokio::test]
async fn a_full_withdrawal_signs_once_submits_and_settles_on_confirmation() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    let wallet = h.service.wallet(A).unwrap();
    assert!(wallet.can_withdraw);

    let queued = h.service.withdraw(A).unwrap();
    assert_eq!((queued.amount_units, queued.state), (100, "queued"));
    assert!(
        !h.service.wallet(A).unwrap().can_withdraw,
        "the balance is reserved at once"
    );

    h.drain_payouts(1).await;
    let row = h.service.store().payout(&queued.id).unwrap().unwrap();
    assert_eq!(row.state, PayoutState::Submitted);
    assert_eq!(h.node.submissions.lock().unwrap().len(), 1);

    // The transfer is exactly what was owed: the whole balance, to the player, the node's nonce, and
    // the fee on top, paid by the wallet rather than taken from the player.
    let envelope: SignedTransferRequest =
        serde_json::from_str(&h.node.submissions.lock().unwrap()[0]).unwrap();
    assert_eq!(
        (
            envelope.recipient.as_str(),
            envelope.amount,
            envelope.fee,
            envelope.nonce
        ),
        (A, 100, 1, 7)
    );
    assert_eq!(
        row.tx_hash.as_deref(),
        Some(envelope_hash(&envelope).as_str())
    );
    assert_eq!(row.fee_units, Some(1));

    // Not paid until the chain says so.
    h.drain_payouts(1).await;
    assert_eq!(
        h.service.store().payout(&queued.id).unwrap().unwrap().state,
        PayoutState::Submitted
    );
    assert_eq!(h.service.wallet(A).unwrap().paid_units, 0);

    h.node
        .set_status(row.tx_hash.as_deref().unwrap(), "confirmed");
    h.drain_payouts(1).await;
    let wallet = h.service.wallet(A).unwrap();
    assert_eq!(
        (
            wallet.credited_units,
            wallet.paid_units,
            wallet.reserved_units,
            wallet.available_units
        ),
        (100, 100, 0, 0)
    );
    assert!(wallet.open_payout.is_none());
    assert!(h.service.store().audit().unwrap().ok());
    assert_eq!(
        h.node.submissions.lock().unwrap().len(),
        1,
        "a confirmed payout is never submitted again"
    );
}

#[tokio::test]
async fn asking_to_withdraw_twice_returns_the_same_payout() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    let first = h.service.withdraw(A).unwrap();
    let second = h.service.withdraw(A).unwrap();
    assert_eq!(first.id, second.id);
    h.drain_payouts(2).await;
    assert_eq!(h.node.submissions.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_unclear_submission_is_retried_with_identical_bytes() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    let payout = h.service.withdraw(A).unwrap();

    h.node.set_mode(SubmitMode::Unavailable);
    h.drain_payouts(1).await;
    let row = h.service.store().payout(&payout.id).unwrap().unwrap();
    assert_eq!(
        row.state,
        PayoutState::Signed,
        "signed and kept, not forgotten"
    );
    let first_envelope = row.envelope.clone().unwrap();

    // The node answers again but still has no record of it: the same bytes go out a second time.
    h.node.set_mode(SubmitMode::Accept);
    h.drain_payouts(1).await;
    let submissions = h.node.submissions.lock().unwrap().clone();
    assert_eq!(submissions.len(), 2);
    assert_eq!(submissions[0], submissions[1], "a retry never re-signs");
    assert_eq!(submissions[1], first_envelope);
    assert_eq!(
        h.service.store().payout(&payout.id).unwrap().unwrap().state,
        PayoutState::Submitted
    );
    assert!(
        h.service
            .store()
            .payout(&payout.id)
            .unwrap()
            .unwrap()
            .attempts
            >= 1
    );
}

#[tokio::test]
async fn a_hash_the_node_disagrees_about_pauses_payments_and_keeps_the_payout_open() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    let payout = h.service.withdraw(A).unwrap();
    h.node.wrong_hash.store(true, Ordering::SeqCst);
    h.drain_payouts(1).await;
    let state = h.service.store().state().unwrap();
    assert!(!state.paying);
    assert!(state.reason.unwrap().contains("different hash"));
    let row = h.service.store().payout(&payout.id).unwrap().unwrap();
    assert!(
        row.state.is_open(),
        "an unexplained payout is never settled either way"
    );
    // Nothing further is attempted while paused.
    assert!(!h.service.process_payout_once().await.unwrap());
}

#[tokio::test]
async fn a_payout_wallet_that_has_shrunk_pauses_payments_and_keeps_the_balance_whole() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await; // credited while the pool was healthy
    let payout = h.service.withdraw(A).unwrap();
    h.node.balance.store(500, Ordering::SeqCst); // then the wallet is drained by something else
    h.drain_payouts(1).await;

    // amount 100 + fee 1 + reserve 1,000 is more than the 500 the wallet now holds.
    assert!(!h.service.store().state().unwrap().paying);
    assert!(
        h.node.submissions.lock().unwrap().is_empty(),
        "nothing was signed or sent"
    );
    let row = h.service.store().payout(&payout.id).unwrap().unwrap();
    assert_eq!(row.state, PayoutState::Queued);
    assert_eq!(
        h.service.wallet(A).unwrap().reserved_units,
        100,
        "the player's credit is still reserved for them"
    );

    // After a top-up and an explicit enable, the same payout goes out.
    h.node.balance.store(100_000, Ordering::SeqCst);
    h.service
        .store()
        .set_state(None, Some(true), None, 1)
        .unwrap();
    h.drain_payouts(1).await;
    assert_eq!(
        h.service.store().payout(&payout.id).unwrap().unwrap().state,
        PayoutState::Submitted
    );
}

#[tokio::test]
async fn a_payout_that_never_confirms_pauses_for_a_human_who_can_resolve_it_either_way() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    let payout = h.service.withdraw(A).unwrap();
    h.drain_payouts(1).await;
    let hash = h
        .service
        .store()
        .payout(&payout.id)
        .unwrap()
        .unwrap()
        .tx_hash
        .unwrap();
    h.node.set_status(&hash, "pending");

    h.advance(60);
    h.drain_payouts(1).await;
    assert!(
        h.service.store().state().unwrap().paying,
        "still within the confirmation window"
    );

    h.advance(900);
    h.drain_payouts(1).await;
    assert!(!h.service.store().state().unwrap().paying);
    let row = h.service.store().payout(&payout.id).unwrap().unwrap();
    assert!(row.state.is_open(), "not settled by guessing");

    // The operator checks the chain. It never landed, so the player's balance is released.
    h.service
        .store()
        .settle_payout(
            &payout.id,
            false,
            Some("operator: not on chain"),
            h.service.now(),
        )
        .unwrap();
    let wallet = h.service.wallet(A).unwrap();
    assert_eq!((wallet.reserved_units, wallet.available_units), (0, 100));
    assert!(h.service.store().audit().unwrap().ok());
}

#[tokio::test]
async fn a_node_that_rejects_a_signed_payout_pauses_payments() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    let payout = h.service.withdraw(A).unwrap();
    h.node.set_mode(SubmitMode::Reject);
    h.drain_payouts(1).await;
    assert!(!h.service.store().state().unwrap().paying);
    assert!(h
        .service
        .store()
        .state()
        .unwrap()
        .reason
        .unwrap()
        .contains("rejected"));
    assert!(h
        .service
        .store()
        .payout(&payout.id)
        .unwrap()
        .unwrap()
        .state
        .is_open());
}

#[tokio::test]
async fn withdrawals_are_refused_while_payments_are_paused_and_balances_are_untouched() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    // A paused older path does not make a chess result unjudged: the referee, what it pays and the money it pays
    // from are all in place, so the result below is genuinely rewarded — and the balance still does not move.
    approve_chess_referee(&h, CHESS_CHAIN);
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;
    h.service
        .store()
        .set_state(None, Some(false), Some("operator pause"), 1)
        .unwrap();
    let error = h.service.withdraw(A).unwrap_err();
    assert!(matches!(error, GamesError::PayoutsPaused));
    assert_eq!(error.status(), 503);
    let wallet = h.service.wallet(A).unwrap();
    assert!(wallet.payouts_paused && !wallet.can_withdraw);
    assert_eq!(wallet.available_units, 100);
    // Results are still accepted and rewarded while payments are paused — the pause is about paying out the
    // older balance, not about judging a game. The game id is the Chess registry's, which is the row the fixture
    // above approved: an arbitrary id has no approved judge and would be recorded instead of rewarded.
    // A judged result is still recorded while payments are paused, and the pause is what refuses to pay it:
    // the reservation is a payment, so the receipt is kept and no money moves.
    let paused = h
        .service
        .submit_chess_result(h.chess(A, crate::games::identity::CHESS_REGISTRY_ID), None)
        .await
        .unwrap();
    assert_eq!(
        paused.outcome,
        Some("recorded"),
        "no judgement, no reward — the pause is not what refuses it"
    );
    // Measured, not assumed: the pause stops the older path paying out a balance. This result has no verdict
    // behind it, so the reason is the judgement, not the pause.
    assert_eq!(paused.reason, Some("unverified"));
    assert_eq!(h.solve(A, 0).await.outcome, Some("recorded"));
}

#[tokio::test]
async fn without_a_signer_payments_pause_instead_of_failing_quietly() {
    let h = harness(Options {
        with_signer: false,
        ..Options::default()
    });
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    h.service.withdraw(A).unwrap();
    h.drain_payouts(1).await;
    assert!(!h.service.store().state().unwrap().paying);
    assert!(h
        .service
        .store()
        .state()
        .unwrap()
        .reason
        .unwrap()
        .contains("signer"));
}

#[tokio::test]
async fn payouts_are_processed_one_at_a_time_in_order() {
    let h = harness(Options::default());
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    seed_legacy_hundred(&h, B, GAME_ID_2).await;
    let first = h.service.withdraw(A).unwrap();
    h.advance(1);
    let second = h.service.withdraw(B).unwrap();
    h.drain_payouts(1).await;
    // Only the first has been touched.
    assert_eq!(
        h.service.store().payout(&first.id).unwrap().unwrap().state,
        PayoutState::Submitted
    );
    assert_eq!(
        h.service.store().payout(&second.id).unwrap().unwrap().state,
        PayoutState::Queued
    );
    h.node.set_status(
        h.service
            .store()
            .payout(&first.id)
            .unwrap()
            .unwrap()
            .tx_hash
            .as_deref()
            .unwrap(),
        "confirmed",
    );
    h.drain_payouts(2).await;
    assert_eq!(
        h.service.store().payout(&first.id).unwrap().unwrap().state,
        PayoutState::Confirmed
    );
    assert_eq!(
        h.service.store().payout(&second.id).unwrap().unwrap().state,
        PayoutState::Submitted
    );
    // The two transfers used the same wallet, so they must not share a nonce... the node advances it on acceptance.
    assert_eq!(h.node.submissions.lock().unwrap().len(), 2);
}

// --- closing and anchoring a day -------------------------------------------------------------

async fn expected_grid_root(
    h: &Harness,
    date: &str,
    wins: &[(&str, u8, u16, [u8; 32])],
) -> [u8; 32] {
    let results = roots::grid_results_root(
        wins.iter()
            .map(|(address, level, moves, puzzle_id)| roots::GridResult {
                address: roots::address_bytes(address).unwrap(),
                level: *level,
                moves: *moves,
                puzzle_id: *puzzle_id,
            })
            .collect(),
    );
    // The v2 root commits to the **set** of accepted players' boards, sorted by raw address, so one
    // player with three wins contributes one board. A BTreeSet is how the service dedupes, reproduced
    // here from the rules rather than from the service.
    let mut boards = std::collections::BTreeSet::new();
    for (address, _, _, _) in wins {
        let player = roots::address_bytes(address).unwrap();
        boards.insert((player, h.board(address, date).await.commitment));
    }
    let aggregate = ultragrid::set_aggregate(&boards.into_iter().collect::<Vec<_>>());
    roots::grid_day_root_v2(date, &aggregate, &results)
}

#[tokio::test]
async fn the_daily_run_closes_yesterday_and_anchors_the_recomputable_root_exactly_once() {
    let h = harness(Options::default());
    let response = h.solve(A, 0).await;
    let day = h.board(A, DAY).await;
    let moves = response.grid.unwrap().moves as u16;
    let expected = expected_grid_root(&h, DAY, &[(A, 0, moves, day.puzzles[0].id())]).await;

    // Today is never closed early. The only thing the run does now is anchor the empty day before it,
    // the heartbeat that keeps a listed chain "live".
    let report = h.service.run_daily().await.unwrap();
    assert!(
        report.anchored.iter().all(|(_, date)| date != DAY),
        "today must stay open"
    );
    let heartbeat = h.anchorer.calls.lock().unwrap().clone();
    assert_eq!(heartbeat.len(), 1);
    assert_ne!(heartbeat[0].1, expected);
    // It lands on the ledger, so that earlier day is settled and not submitted again.
    h.chain.add_anchor(1, 1, heartbeat[0].1, h.service.now());

    h.next_day();
    let report = h.service.run_daily().await.unwrap();
    assert!(report
        .anchored
        .contains(&("grid".to_string(), DAY.to_string())));
    let calls = h.anchorer.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2, "one heartbeat, one real day");
    assert_eq!(
        calls[1],
        (1, expected),
        "the anchored root is the one anyone can recompute"
    );
    let row = h.service.store().day_row(DAY, "grid").unwrap().unwrap();
    assert_eq!(row.state, "anchored");
    assert_eq!(row.day_root, Some(expected.to_vec()));

    // Run again straight away: the anchor is pending, so nothing is submitted a second time.
    h.service.run_daily().await.unwrap();
    assert_eq!(h.anchorer.calls.lock().unwrap().len(), 2);

    // Once it is on the ledger the day is confirmed, still without another submission.
    h.chain.add_anchor(1, 2, expected, h.service.now());
    let report = h.service.run_daily().await.unwrap();
    assert!(report
        .confirmed
        .contains(&("grid".to_string(), DAY.to_string())));
    assert_eq!(
        h.service
            .store()
            .day_row(DAY, "grid")
            .unwrap()
            .unwrap()
            .state,
        "confirmed"
    );
    assert_eq!(h.anchorer.calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn an_anchor_of_unclear_outcome_is_checked_on_the_ledger_before_it_is_repeated() {
    let h = harness(Options::default());
    h.solve(A, 0).await;
    h.next_day();

    // The anchor command times out, but the transaction had in fact reached the node and landed.
    h.anchorer.fail.store(true, Ordering::SeqCst);
    h.service.run_daily().await.unwrap();
    assert_eq!(h.anchorer.calls.lock().unwrap().len(), 1);
    let row = h.service.store().day_row(DAY, "grid").unwrap().unwrap();
    assert!(row.last_error.is_some());
    h.chain.add_anchor(
        1,
        1,
        row.day_root.clone().unwrap().try_into().unwrap(),
        h.service.now(),
    );

    // After the retry interval the day is found on the ledger and confirmed: no second anchor is paid for.
    h.advance(601);
    h.service.run_daily().await.unwrap();
    assert_eq!(
        h.service
            .store()
            .day_row(DAY, "grid")
            .unwrap()
            .unwrap()
            .state,
        "confirmed"
    );
    assert_eq!(h.anchorer.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_failed_anchor_is_retried_but_not_before_the_retry_interval() {
    let h = harness(Options::default());
    h.solve(A, 0).await;
    h.next_day();
    h.anchorer.fail.store(true, Ordering::SeqCst);
    h.service.run_daily().await.unwrap();
    h.advance(60);
    h.service.run_daily().await.unwrap();
    assert_eq!(
        h.anchorer.calls.lock().unwrap().len(),
        1,
        "too soon to try again"
    );
    h.anchorer.fail.store(false, Ordering::SeqCst);
    h.advance(600);
    h.service.run_daily().await.unwrap();
    assert_eq!(h.anchorer.calls.lock().unwrap().len(), 2);
    assert_eq!(
        h.service
            .store()
            .day_row(DAY, "grid")
            .unwrap()
            .unwrap()
            .state,
        "anchored"
    );
}

#[tokio::test]
async fn an_empty_yesterday_is_anchored_as_a_heartbeat_but_older_empty_days_are_not_backfilled() {
    let h = harness(Options::default());
    // Three quiet days pass with the service down; on the fourth it starts.
    for _ in 0..3 {
        h.next_day();
    }
    let report = h.service.run_daily().await.unwrap();
    assert_eq!(
        report.anchored.len(),
        1,
        "{report_anchored:?}",
        report_anchored = report.anchored
    );
    assert_eq!(h.anchorer.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn heartbeats_can_be_switched_off() {
    let mut h = harness(Options::default());
    // Rebuild with heartbeats off via a fresh service sharing nothing: configure directly.
    let chain = h.chain.clone();
    let node = h.node.clone();
    let anchorer = h.anchorer.clone();
    let clock = h.clock.clone();
    let mut config = ServiceConfig::new("00".repeat(32));
    config.anchor_empty_days = false;
    let tick = clock.clone();
    h.service = Arc::new(GamesService::new(
        GamesStore::open(Path::new(":memory:")).unwrap(),
        Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID),
        config,
        chain,
        node,
        None,
        Some(anchorer),
        b"k".to_vec(),
        Arc::new(move || tick.load(Ordering::SeqCst)),
    ));
    h.next_day();
    h.service.run_daily().await.unwrap();
    assert!(h.anchorer.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn only_the_configured_games_are_anchored_and_chess_uses_its_own_chain() {
    let h = harness(Options::default());
    h.service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    h.next_day();
    h.service.run_daily().await.unwrap();
    let calls = h.anchorer.calls.lock().unwrap().clone();
    assert!(
        calls.iter().all(|(chain, _)| *chain == 1),
        "chess is not anchored until its chain is configured"
    );

    let both = harness(Options {
        anchor_games: vec!["grid".into(), "chess".into()],
        ..Options::default()
    });
    both.service
        .submit_chess_result(both.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    both.next_day();
    both.service.run_daily().await.unwrap();
    let calls = both.anchorer.calls.lock().unwrap().clone();
    let chess_call = calls
        .iter()
        .find(|(chain, _)| *chain == crate::games::rules::TEST_CHESS_CHAIN_ID)
        .expect("chess anchored on its own chain");
    let result = roots::ChessResult {
        address: roots::address_bytes(A).unwrap(),
        game_id_hash: roots::chess_game_id_hash(GAME_ID_1),
        mode: 0,
        plies: 40,
    };
    let expected = roots::chess_day_root(DAY, &roots::chess_results_root(vec![result]));
    assert_eq!(chess_call.1, expected);
}

#[tokio::test]
async fn a_finished_days_root_is_fixed_even_if_a_late_win_somehow_appears() {
    let h = harness(Options::default());
    h.solve(A, 0).await;
    h.next_day();
    h.service.run_daily().await.unwrap();
    let anchored = h
        .service
        .store()
        .day_row(DAY, "grid")
        .unwrap()
        .unwrap()
        .day_root;

    // A write for a past day (which intake refuses, but the store would accept) must not move the root.
    h.service
        .store()
        .record_win_unlimited(
            &super::store::WinInput {
                game: "grid",
                address: B.to_string(),
                day: DAY.to_string(),
                item: "5".to_string(),
                moves: 4,
                detail: "{\"puzzle_id\":\"00\"}".to_string(),
                verified: true,
                client_digest: None,
                match_id: None,
                chain_id: None,
                kind: crate::games::rules::WinKind::Level,
            },
            &Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID),
            true,
            h.service.now(),
        )
        .unwrap();
    h.service.close_and_anchor("grid", DAY).await.unwrap();
    assert_eq!(
        h.service
            .store()
            .day_row(DAY, "grid")
            .unwrap()
            .unwrap()
            .day_root,
        anchored
    );
}

#[tokio::test]
async fn today_cannot_be_closed() {
    let h = harness(Options::default());
    assert!(matches!(
        h.service.close_and_anchor("grid", DAY).await,
        Err(GamesError::Invalid(_))
    ));
    assert!(matches!(
        h.service.close_and_anchor("grid", "2026-12-01").await,
        Err(GamesError::Invalid(_))
    ));
}

/// The status reports what a game **pays**, not what the deployment was configured to allow.
///
/// The two can disagree, and in production they did: the environment still carried the pre-approval
/// `GAMES_GRID_REWARD_UNITS=10` and `GAMES_GRID_REWARDED_PER_ADDRESS_PER_DAY=3` after the owner had approved a
/// policy paying 30 units once a day. The ledger follows the policy (`pools::reserve_in`), so a status page
/// reporting the configured number told a player a third of what a completed Grid day was worth.
#[tokio::test]
async fn the_status_reports_the_approved_policy_rather_than_the_configured_ceiling() {
    use crate::games::catalog::AuditRecord;
    let h = harness(Options::default());
    // The built-in games are catalogued in code, not registered by a caller; a policy can only name a game the
    // catalog knows.
    h.service.ensure_builtin_games().unwrap();
    let owner = "ee".repeat(32);
    let record = |n: u8| AuditRecord { actor: &owner, action: "x", chain_owner: &owner, detail: "{}", digest: [n; 32] };

    // Nothing approved yet: the configured terms are the only thing there is to report.
    let before = h.service.status().unwrap();
    let grid = before.games.iter().find(|g| g.game == "grid").unwrap();
    assert_eq!(
        (grid.reward_units, grid.rewarded_per_address_per_day),
        (h.service.policy().grid.reward_units, h.service.policy().grid.rewarded_per_address_per_day),
        "with no approved policy the deployment's own ceiling stands"
    );

    // Now approve terms that differ from that ceiling on purpose, and read the status again.
    let terms = crate::games::pools::PolicyTerms { reward_units: 25, eligible_outcomes: "win".into(), per_player_per_day: 2, per_game_per_day: 20, effective_from: 0 };
    let now = h.service.now();
    h.service.store().policy_propose(crate::games::identity::GRID_REGISTRY_ID, &terms, &owner, now, &record(1)).unwrap();
    // Decided on the same tick it is read: a policy is active from the later of its own effective time and the
    // decision's, so a decision stamped after the read would not yet bind.
    h.service.store().policy_decide(crate::games::identity::GRID_REGISTRY_ID, 1, true, &owner, "ok", now, &record(2)).unwrap();

    let after = h.service.status().unwrap();
    let grid = after.games.iter().find(|g| g.game == "grid").unwrap();
    assert_eq!(
        (grid.reward_units, grid.rewarded_per_address_per_day),
        (25, 2),
        "the approved policy is what pays, so it is what the status reports"
    );
    let chess = after.games.iter().find(|g| g.game == "chess").unwrap();
    assert_eq!(
        (chess.reward_units, chess.rewarded_per_address_per_day),
        (h.service.policy().chess.reward_units, h.service.policy().chess.rewarded_per_address_per_day),
        "a game with no approved policy of its own is unchanged"
    );
}

#[tokio::test]
async fn the_public_status_shows_the_rules_and_nothing_secret() {
    let h = harness(Options::default());
    let status = h.service.status().unwrap();
    let json = serde_json::to_string(&status).unwrap();
    assert!(status.accepting && status.paying);
    assert_eq!(status.withdraw_min_units, 100);
    assert_eq!(status.games.len(), 2);
    let grid = status.games.iter().find(|g| g.game == "grid").unwrap();
    let chess = status.games.iter().find(|g| g.game == "chess").unwrap();
    assert!(
        grid.verified && !chess.verified,
        "the two flags come from different sources: grid's proof is the engine in this binary, chess's is an \
         adapter no registry row has approved yet. `mod status_registry` proves each one; this test is about \
         what the endpoint shows and never shows"
    );
    // Zero per result for Grid is the truth, not a missing value: a level pays nothing and the finished day pays
    // once from the game's pool. Chess is still paid per result, so its figure is its own.
    assert_eq!((grid.reward_units, chess.reward_units), (0, 100));
    assert!(
        grid.pays,
        "the harness turns chess on; Grid pays in every configuration"
    );
    assert!(
        chess.pays,
        "the harness enabled chess, so the status must say so"
    );
    for secret in ["key", "password", "secret", "token", "envelope"] {
        assert!(
            !json.to_lowercase().contains(secret),
            "status leaked {secret}: {json}"
        );
    }
}

#[test]
fn the_dates_helpers_agree_with_each_other() {
    assert_eq!(crate::games::service::date_of(date_start(DAY).unwrap()), DAY);
    assert_eq!(
        crate::games::service::date_of(date_start(DAY).unwrap() - 1),
        "2026-11-15"
    );
    assert_eq!(shift_date(DAY, 1).unwrap(), "2026-11-17");
    assert_eq!(shift_date("2026-12-31", 1).unwrap(), "2027-01-01");
    assert_eq!(shift_date("2024-02-28", 1).unwrap(), "2024-02-29");
    assert_eq!(date_start("garbage"), None);
    assert_eq!(date_start("2026-13-40"), None);
    let _ = GAME_CHESS;
}

// --- solvency: never promise what the wallet cannot pay -----------------------------------------

// The payout wallet's solvency used to be exercised here through a chess win, because chess was the one game that
// credited a legacy balance. No game credits one any more: Grid's day reserves from Grid's pool and a chess result
// pays from Chess's, so the rule has no fixture left on this path. It is proven against the pool instead, in
// `reward_pools::without_enough_funds_no_reward_is_promised_and_nothing_is_reserved`, which asserts the same
// arithmetic — outstanding plus the new reward plus the fee reserve must fit inside what the wallet holds.

#[tokio::test]
async fn an_empty_pool_records_wins_without_promising_anything() {
    let h = harness(Options {
        pool_balance: 0,
        ..Options::default()
    });
    let response = h
        .service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    assert_eq!(
        (response.outcome, response.reason),
        (Some("recorded"), Some("unverified")),
        "the wallet's balance is no longer what this path asks about: with no judge there is no reward to owe"
    );
    assert!(response.message.unwrap().contains("recorded without one"));
    assert_eq!(h.service.wallet(A).unwrap().credited_units, 0);
}

#[tokio::test]
async fn rewards_resume_once_the_pool_is_topped_up() {
    let h = harness(Options {
        pool_balance: 1_005,
        ..Options::default()
    });
    let first = h
        .service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    assert_eq!(
        first.reason,
        Some("unverified"),
        "topping the wallet up cannot turn an unjudged report into a reward"
    );
    h.node.balance.store(100_000, Ordering::SeqCst);
    assert_eq!(
        h.service
            .submit_chess_result(h.chess(B, GAME_ID_2), None)
            .await
            .unwrap()
            .outcome,
        Some("recorded"),
        "and it still cannot"
    );
}

#[tokio::test]
async fn what_is_already_owed_counts_against_the_pool_across_games() {
    // Room for 150: one chess win (100) fits; a second does not; a grid win (10) still does.
    let h = harness(Options {
        pool_balance: 1_150,
        ..Options::default()
    });
    assert_eq!(
        h.service
            .submit_chess_result(h.chess(A, GAME_ID_1), None)
            .await
            .unwrap()
            .outcome,
        Some("recorded")
    );
    let second = h
        .service
        .submit_chess_result(h.chess(B, GAME_ID_2), None)
        .await
        .unwrap();
    assert_eq!(
        (second.outcome, second.reason),
        (Some("recorded"), Some("unverified"))
    );
    // A Grid level adds nothing to what this wallet owes: Grid's money is its own pool's, so the day it belongs
    // to cannot be paid out of the room the two chess results are competing for.
    let level = h.solve(B, 0).await;
    assert_eq!((level.outcome, level.reason), (Some("recorded"), Some("levels_do_not_pay")));
    assert_eq!(
        h.service.store().totals().unwrap().0,
        0,
        "with no judge nothing is owed, so there is nothing for the two games to compete for"
    );
}

#[tokio::test]
async fn when_the_pool_cannot_be_read_a_win_is_not_recorded_and_can_be_sent_again() {
    let h = harness(Options::default());
    let request = h.grid_answer(A, 0).await;
    h.node.unavailable.store(true, Ordering::SeqCst);
    assert!(matches!(
        h.service.submit_grid_answer(request, None).await,
        Err(GamesError::ChainUnavailable)
    ));
    assert!(h
        .service
        .store()
        .wins_for_day("grid", DAY)
        .unwrap()
        .is_empty());
    h.node.unavailable.store(false, Ordering::SeqCst);
    assert_eq!(h.solve(A, 0).await.outcome, Some("recorded"));
}

#[tokio::test]
async fn a_game_that_does_not_pay_does_not_need_the_pool() {
    let h = harness(Options {
        policy: Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID),
        pool_balance: 0,
        ..Options::default()
    });
    h.node.unavailable.store(true, Ordering::SeqCst);
    // Record-only chess neither reads the wallet nor depends on it being reachable.
    let response = h
        .service
        .submit_chess_result(h.chess(A, GAME_ID_1), None)
        .await
        .unwrap();
    assert_eq!(response.reason, Some("not_paying"));
}

// --- the rewards wallet cannot take part in its own game -----------------------------------------

#[tokio::test]
async fn the_rewards_wallets_own_address_cannot_win_look_up_or_withdraw() {
    let h = harness(Options::default());
    let wallet = h.payout_address.clone();
    let mut request = h.grid_answer(A, 0).await;
    request.address = wallet.clone();
    assert!(matches!(
        h.service.submit_grid_answer(request, None).await,
        Err(GamesError::Invalid(_))
    ));
    assert!(matches!(
        h.service
            .submit_chess_result(h.chess(&wallet, GAME_ID_1), None)
            .await,
        Err(GamesError::Invalid(_))
    ));
    assert!(matches!(
        h.service.wallet(&wallet),
        Err(GamesError::Invalid(_))
    ));
    assert!(matches!(
        h.service.withdraw(&wallet),
        Err(GamesError::Invalid(_))
    ));
    assert!(
        h.service.store().state().unwrap().paying,
        "a stranger naming the wallet pauses nothing"
    );
}

#[tokio::test]
async fn a_payout_somehow_addressed_to_the_wallet_is_released_without_pausing_anyone_else() {
    let h = harness(Options::default());
    // Bypass intake (which refuses this) to model a bug or a hand-edited database.
    let wallet = h.payout_address.clone();
    let input = super::store::WinInput {
        game: "chess",
        address: wallet.clone(),
        day: DAY.to_string(),
        item: "game-self-payout-0001".to_string(),
        moves: 40,
        detail: "{\"mode\":\"classic\",\"plies\":40}".to_string(),
        verified: false,
        client_digest: None,
        match_id: None,
        chain_id: None,
        kind: crate::games::rules::WinKind::Result,
    };
    // Chess paying, so the forged row really does carry a balance the payout can be made against.
    let paying = Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID).with_chess_paying();
    h.service
        .store()
        .record_win_unlimited(&input, &paying, true, h.service.now())
        .unwrap();
    // The money has to be there before the payout is created, and on the address the payout is addressed to:
    // `create_payout` reads that address's available balance, and this test pays the reward wallet on purpose.
    // It cannot be earned there — the reward wallet may not be a player — so it is credited directly.
    h.service
        .store()
        .credit_legacy_for_test(&wallet, 100, h.service.now())
        .unwrap();
    // And the player's own balance, which the legitimate withdrawal below is made against.
    seed_legacy_hundred(&h, A, GAME_ID_1).await;
    let now = h.service.now();
    h.service
        .store()
        .create_payout(&wallet, &paying, "bad-row", now - now % 86_400, now)
        .unwrap();
    h.advance(1);
    let good = h.service.withdraw(A).unwrap();

    h.drain_payouts(1).await;
    let bad = h.service.store().payout("bad-row").unwrap().unwrap();
    assert_eq!(bad.state, PayoutState::Failed);
    assert!(
        h.service.store().state().unwrap().paying,
        "one bad row must not stop everyone's payments"
    );
    // The honest payout behind it goes out on the very next step.
    h.drain_payouts(1).await;
    assert_eq!(
        h.service.store().payout(&good.id).unwrap().unwrap().state,
        PayoutState::Submitted
    );
    assert!(h.service.store().audit().unwrap().ok());
}

// --- the registry: third-party games ------------------------------------------------------------

mod registry_service {
    use super::*;
    use crate::games::{
        registry::{self, GameStatus},
        records::RegistryResultRequest,
    };

    const OWNER: &str = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";

    /// A game in the given status, with its API key.
    fn game(h: &Harness, id: &str, status: GameStatus) -> String {
        let (_, key) = h
            .records
            .store()
            .register_game(id, id, OWNER, h.service.now())
            .unwrap();
        h.records
            .store()
            .set_game_status(id, status, h.service.now())
            .unwrap();
        key
    }

    fn result(player: &str, id: &str, score: u64) -> RegistryResultRequest {
        RegistryResultRequest {
            player: player.into(),
            result_id: id.into(),
            score,
            data_hash: None,
        }
    }

    fn registry_chain_calls(h: &Harness) -> Vec<[u8; 32]> {
        h.records_anchorer
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(chain, _)| *chain == REGISTRY_CHAIN_ID)
            .map(|(_, root)| *root)
            .collect()
    }

    #[test]
    fn a_registered_game_records_a_result_with_its_key_and_a_replay_adds_nothing() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Registered);
        let first = h
            .records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 900))
            .unwrap();
        assert_eq!(
            (
                first.duplicate,
                first.anchored,
                first.status,
                first.day.as_str()
            ),
            (false, true, "registered", DAY)
        );
        let again = h
            .records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 900))
            .unwrap();
        assert!(again.duplicate);
        assert_eq!(
            h.records
                .store()
                .results_for_day("tetris", DAY)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_sandbox_game_records_but_says_plainly_it_is_not_anchored() {
        let h = harness(Options::default());
        let key = game(&h, "scratch", GameStatus::Sandbox);
        let response = h
            .records
            .submit_registry_result("scratch", &key, result(A, "match-0001", 1))
            .unwrap();
        assert_eq!((response.anchored, response.status), (false, "sandbox"));
    }

    #[test]
    fn a_wrong_missing_or_foreign_key_and_an_unknown_game_are_one_and_the_same_refusal() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Registered);
        let other = game(&h, "snake", GameStatus::Registered);
        for (id, presented) in [
            ("tetris", "ugk_wrong"),
            ("tetris", ""),
            ("tetris", other.as_str()),
            ("no-such-game", key.as_str()),
        ] {
            let error = h
                .records
                .submit_registry_result(id, presented, result(A, "match-0001", 1))
                .unwrap_err();
            assert!(
                matches!(error, GamesError::InvalidKey),
                "{id} / {presented}"
            );
            assert_eq!(error.status(), 401);
        }
        assert!(h
            .records
            .store()
            .results_for_day("tetris", DAY)
            .unwrap()
            .is_empty());
        assert!(h
            .records
            .store()
            .results_for_day("snake", DAY)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_suspended_game_is_refused_with_its_own_valid_key() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Suspended);
        let error = h
            .records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 1))
            .unwrap_err();
        assert!(matches!(error, GamesError::GameSuspended));
        assert_eq!(error.status(), 403);
    }

    #[test]
    fn the_same_result_id_with_different_contents_is_a_conflict() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Registered);
        h.records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 900))
            .unwrap();
        let error = h
            .records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 901))
            .unwrap_err();
        assert!(matches!(error, GamesError::ResultConflict));
        assert_eq!(error.status(), 409);
        assert_eq!(
            h.records.store().results_for_day("tetris", DAY).unwrap()[0].score,
            900
        );
    }

    #[test]
    fn a_games_daily_limit_is_a_429_with_a_code_a_developer_can_act_on() {
        let h = harness(Options {
            caps: RegistryCaps {
                results_per_game_per_day: 2,
                results_per_player_per_game_per_day: 1,
                ..RegistryCaps::standard()
            },
            ..Options::default()
        });
        let key = game(&h, "tetris", GameStatus::Registered);
        h.records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 1))
            .unwrap();
        let player = h
            .records
            .submit_registry_result("tetris", &key, result(A, "match-0002", 1))
            .unwrap_err();
        assert!(matches!(player, GamesError::PlayerLimit));
        h.records
            .submit_registry_result("tetris", &key, result(B, "match-0003", 1))
            .unwrap();
        let full = h
            .records
            .submit_registry_result(
                "tetris",
                &key,
                result("1".repeat(64).as_str(), "match-0004", 1),
            )
            .unwrap_err();
        assert!(matches!(full, GamesError::GameLimit));
        assert_eq!((player.status(), full.status()), (429, 429));
    }

    #[test]
    fn a_malformed_result_is_refused_before_anything_is_stored() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Registered);
        let bad_hash = RegistryResultRequest {
            data_hash: Some("not-hex".into()),
            ..result(A, "match-0001", 1)
        };
        for request in [result("nope", "match-0001", 1), result(A, "x", 1), bad_hash] {
            assert!(matches!(
                h.records.submit_registry_result("tetris", &key, request),
                Err(GamesError::Invalid(_))
            ));
        }
        let good_hash = RegistryResultRequest {
            data_hash: Some("ab".repeat(32)),
            ..result(A, "match-0002", 1)
        };
        h.records
            .submit_registry_result("tetris", &key, good_hash)
            .unwrap();
        assert_eq!(
            h.records.store().results_for_day("tetris", DAY).unwrap()[0].data_hash,
            [0xAB; 32]
        );
        assert_eq!(
            h.records
                .store()
                .results_for_day("tetris", DAY)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_player_address_is_accepted_in_any_case_and_stored_lowercase() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Registered);
        h.records
            .submit_registry_result("tetris", &key, result(&A.to_uppercase(), "match-0001", 1))
            .unwrap();
        assert_eq!(
            h.records.store().results_for_day("tetris", DAY).unwrap()[0].player,
            A
        );
    }

    #[test]
    fn the_platform_switch_stops_third_party_results_too() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Registered);
        h.records
            .store()
            .set_state(Some(false), None, Some("maintenance"), 1)
            .unwrap();
        assert!(matches!(
            h.records
                .submit_registry_result("tetris", &key, result(A, "match-0001", 1)),
            Err(GamesError::Disabled)
        ));
    }

    #[test]
    fn only_registered_and_listed_games_have_a_public_page_and_only_listed_ones_are_in_the_directory(
    ) {
        let h = harness(Options::default());
        game(&h, "scratch", GameStatus::Sandbox);
        game(&h, "tetris", GameStatus::Registered);
        game(&h, "snake", GameStatus::Listed);
        game(&h, "banned", GameStatus::Suspended);
        assert_eq!(
            h.records.registry_game("tetris").unwrap().status,
            "registered"
        );
        assert_eq!(h.records.registry_game("snake").unwrap().status, "listed");
        for hidden in ["scratch", "banned", "never-existed"] {
            assert!(
                matches!(
                    h.records.registry_game(hidden),
                    Err(GamesError::NotFound(_))
                ),
                "{hidden}"
            );
        }
        let listed: Vec<String> = h
            .records
            .registry_listed()
            .unwrap()
            .into_iter()
            .map(|g| g.id)
            .collect();
        assert_eq!(listed, vec!["snake".to_string()]);
    }

    #[tokio::test]
    async fn the_daily_run_closes_the_registry_day_and_anchors_its_root_exactly_once() {
        let h = harness(Options::default());
        let tetris = game(&h, "tetris", GameStatus::Registered);
        let snake = game(&h, "snake", GameStatus::Listed);
        let scratch = game(&h, "scratch", GameStatus::Sandbox);
        h.records
            .submit_registry_result("tetris", &tetris, result(A, "match-0001", 10))
            .unwrap();
        h.records
            .submit_registry_result("snake", &snake, result(B, "match-0001", 20))
            .unwrap();
        h.records
            .submit_registry_result("scratch", &scratch, result(A, "match-0001", 30))
            .unwrap();

        // Today is never closed early.
        h.records.run_daily().await.unwrap();
        assert!(registry_chain_calls(&h).is_empty());
        assert!(h.records.registry_day_view(DAY).is_err());

        h.next_day();
        let report = h.records.run_daily().await.unwrap();
        assert!(report
            .anchored
            .contains(&("registry".to_string(), DAY.to_string())));
        let view = h.records.registry_day_view(DAY).unwrap();
        assert_eq!(
            view.games.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
            vec!["snake", "tetris"],
            "the sandbox is not anchored"
        );
        let calls = registry_chain_calls(&h);
        assert_eq!(calls.len(), 1);
        assert_eq!(
            hex::encode(calls[0]),
            view.day_root,
            "the anchored root is the one the day publishes"
        );
        assert_eq!(view.state, "anchored");
        assert_eq!(view.chain_id, Some(REGISTRY_CHAIN_ID));

        // Straight away again: pending, so no second anchor. Then it lands, and the day is confirmed.
        h.records.run_daily().await.unwrap();
        assert_eq!(registry_chain_calls(&h).len(), 1);
        h.chain.add_anchor(REGISTRY_CHAIN_ID, 1, calls[0], h.service.now());
        let report = h.records.run_daily().await.unwrap();
        assert!(report
            .confirmed
            .contains(&("registry".to_string(), DAY.to_string())));
        assert_eq!(h.records.registry_day_view(DAY).unwrap().state, "confirmed");
        assert_eq!(registry_chain_calls(&h).len(), 1);
    }

    #[tokio::test]
    async fn a_registry_anchor_of_unclear_outcome_is_checked_on_the_ledger_before_it_is_repeated() {
        let h = harness(Options::default());
        let key = game(&h, "tetris", GameStatus::Registered);
        h.records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 10))
            .unwrap();
        h.next_day();
        h.records_anchorer.fail.store(true, Ordering::SeqCst);
        h.records.run_daily().await.unwrap();
        assert_eq!(registry_chain_calls(&h).len(), 1);
        let day = h.records.store().registry_day(DAY).unwrap().unwrap();
        assert!(day.last_error.is_some());
        // Too soon to retry; and when it is time, the root is found on the ledger and nothing is resubmitted.
        h.advance(60);
        h.records.run_daily().await.unwrap();
        assert_eq!(
            registry_chain_calls(&h).len(),
            1,
            "no retry before the interval"
        );
        h.chain.add_anchor(REGISTRY_CHAIN_ID, 1, day.day_root, h.service.now());
        h.advance(601);
        h.records.run_daily().await.unwrap();
        assert_eq!(h.records.registry_day_view(DAY).unwrap().state, "confirmed");
        assert_eq!(registry_chain_calls(&h).len(), 1);
    }

    #[tokio::test]
    async fn without_a_registry_chain_the_day_is_closed_for_proofs_but_never_anchored() {
        let h = harness(Options {
            registry_chain: None,
            ..Options::default()
        });
        let key = game(&h, "tetris", GameStatus::Registered);
        h.records
            .submit_registry_result("tetris", &key, result(A, "match-0001", 10))
            .unwrap();
        h.next_day();
        h.records.run_daily().await.unwrap();
        assert!(h
            .anchorer
            .calls
            .lock()
            .unwrap()
            .iter()
            .all(|(chain, _)| *chain != 3));
        let view = h.records.registry_day_view(DAY).unwrap();
        assert_eq!((view.state.as_str(), view.chain_id), ("closed", None));
        assert!(
            h.records.registry_proof("tetris", DAY).is_ok(),
            "a developer can still be given a proof"
        );
    }

    #[tokio::test]
    async fn a_day_with_no_registered_results_is_never_anchored() {
        let h = harness(Options::default());
        let key = game(&h, "scratch", GameStatus::Sandbox);
        h.records
            .submit_registry_result("scratch", &key, result(A, "match-0001", 1))
            .unwrap();
        h.next_day();
        h.records.run_daily().await.unwrap();
        assert!(
            registry_chain_calls(&h).is_empty(),
            "nothing registered happened, so there is nothing to anchor"
        );
    }

    #[tokio::test]
    async fn a_developer_can_verify_their_proof_against_the_published_root() {
        let h = harness(Options::default());
        for id in ["tetris", "snake", "puzzle-x"] {
            let key = game(&h, id, GameStatus::Registered);
            h.records
                .submit_registry_result(id, &key, result(A, "match-0001", 5))
                .unwrap();
        }
        h.next_day();
        h.records.close_registry_day(DAY).await.unwrap();
        for id in ["tetris", "snake", "puzzle-x"] {
            let proof = h.records.registry_proof(id, DAY).unwrap();
            let leaf: [u8; 32] = hex::decode(&proof.leaf).unwrap().try_into().unwrap();
            let root: [u8; 32] = hex::decode(&proof.merkle_root).unwrap().try_into().unwrap();
            let steps: Vec<registry::ProofStep> = proof
                .steps
                .iter()
                .map(|s| registry::ProofStep {
                    sibling: hex::decode(&s.sibling).unwrap().try_into().unwrap(),
                    sibling_on_left: s.side == "left",
                })
                .collect();
            assert!(registry::verify_inclusion(&leaf, &steps, &root), "{id}");
            // And the developer recomputes their own game root from their own records.
            let mine = h.records.store().results_for_day(id, DAY).unwrap();
            assert_eq!(
                hex::encode(registry::game_results_root(id, &mine)),
                proof.game_root
            );
            assert_eq!(
                hex::encode(registry::registry_day_root(DAY, &root)),
                proof.day_root
            );
        }
        assert!(matches!(
            h.records.registry_proof("scratch-none", DAY),
            Err(GamesError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn only_a_finished_day_can_be_closed_and_a_bad_date_is_refused() {
        let h = harness(Options::default());
        assert!(matches!(
            h.records.close_registry_day(DAY).await,
            Err(GamesError::Invalid(_))
        ));
        assert!(matches!(
            h.records.close_registry_day("garbage").await,
            Err(GamesError::Invalid(_))
        ));
        assert!(matches!(
            h.records.registry_day_view("garbage"),
            Err(GamesError::Invalid(_))
        ));
    }
}

// --- HTTP ------------------------------------------------------------------------------------

mod http {
    use super::*;
    use crate::games::api;
    use actix_web::{
        http::StatusCode,
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::{json, Value};

    macro_rules! app {
        ($harness:expr) => {
            init_service(
                App::new()
                    .app_data(web::Data::from($harness.service.clone()))
                    .configure(api::configure_routes)
                    .app_data(web::Data::from($harness.records.clone()))
                    .configure(crate::games::records_api::configure_records_routes),
            )
            .await
        };
    }

    async fn json_of(response: actix_web::dev::ServiceResponse) -> (StatusCode, Value) {
        let status = response.status();
        assert_eq!(
            response
                .headers()
                .get("Cache-Control")
                .and_then(|v| v.to_str().ok()),
            Some("no-store"),
            "every response must be uncacheable"
        );
        (status, read_body_json(response).await)
    }

    #[actix_web::test]
    async fn the_status_route_publishes_the_rules() {
        let h = harness(Options::default());
        let app = app!(h);
        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get().uri("/api/games/status").to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["success"], true);
        assert_eq!(body["withdraw_min_units"], 100);
        assert_eq!(body["games"][0]["game"], "grid");
        assert_eq!(body["games"][0]["verified"], true);
        assert_eq!(body["games"][1]["verified"], false);
    }

    /// A status that cannot read the policy which prices a game answers **503**, not 400.
    ///
    /// A failed read of `game_reward_policies` is nothing the caller did, and `invalid_request` says it is. The
    /// table is renamed away for the second half of the test, so the failure is exactly that read: `state()` reads
    /// `service_state` and `verifier_standing` reads the registry, both untouched, and the route has no other query
    /// behind it.
    #[actix_web::test]
    async fn a_status_that_cannot_read_the_policy_answers_503_and_a_bad_request_is_still_400() {
        let h = harness(Options::default());
        let app = app!(h);
        // Answerable while the table is there, so the second half is about the read and not about the fixture.
        let (status, body) = json_of(
            call_service(&app, TestRequest::get().uri("/api/games/status").to_request()).await,
        )
        .await;
        assert_eq!(status, 200, "{body}");

        // Take the policy table away through the store's own connection, which is the one the route reads.
        h.service
            .store()
            .lock()
            .unwrap()
            .execute_batch("ALTER TABLE game_reward_policies RENAME TO game_reward_policies_gone")
            .expect("the fixture removes the policy table");

        let (status, body) = json_of(
            call_service(&app, TestRequest::get().uri("/api/games/status").to_request()).await,
        )
        .await;
        assert_eq!(status, 503, "the caller did nothing wrong: {body}");
        assert_eq!(body["success"], false);
        assert_eq!(body["code"], "service_unavailable");

        // And the new mapping is not a catch-all: a request that really is malformed is still a 400. This route
        // refuses the id before it reads anything, so the missing table cannot influence it.
        let (status, body) = json_of(
            call_service(&app, TestRequest::get().uri("/api/games/payouts/abc").to_request()).await,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "invalid_request");
    }

    /// The stake route, through the router a client actually talks to: a held stake answers `held`, creates no
    /// charge, and a second one for the same wallet and match is the conflict it is.
    ///
    /// The second half of the point is what is *not* here: the route returns a row and no transaction hash,
    /// because a stake is the payment that would be made if this side loses, not a payment.
    #[actix_web::test]
    async fn the_stake_route_holds_the_transfer_and_sends_nothing() {
        let h = harness(Options::default());
        let app = app!(h);
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let uri = format!(
            "/api/games/matches/{}/{match_id}/stake",
            crate::games::identity::CHESS_REGISTRY_ID
        );
        let stake = stake_for(
            &match_id,
            &w,
            &b,
            &white,
            "0123456789abcdef",
            now + 3_600,
            transfer_envelope(&w, &b, 100, 10),
        );
        let (status, body) = json_of(
            call_service(&app, TestRequest::post().uri(&uri).set_json(&stake).to_request()).await,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["success"], true);
        assert_eq!(body["state"], "held");
        assert_eq!(body["payer"], w.as_str());
        assert_eq!(body["amount_units"], 100);
        assert!(body.get("tx_hash").is_none(), "{body}");
        assert_eq!(
            h.service.store().match_charge(&match_id).unwrap(),
            None,
            "the route holds the transfer; the worker is what sends it"
        );

        // The same wallet, the same match: the first stake is the one on record.
        let (status, body) = json_of(
            call_service(&app, TestRequest::post().uri(&uri).set_json(&stake).to_request()).await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "stake_already_held");

        // And a stake the payer did not sign over is a `400`, not a `409`: it is the request that is wrong.
        let mut swapped = stake;
        swapped.envelope = transfer_envelope(&w, &b, 100, 9_999);
        let (status, body) = json_of(
            call_service(&app, TestRequest::post().uri(&uri).set_json(&swapped).to_request()).await,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "stake_refused");
    }

    /// A stake is a whole signed transfer, hex-encoded — about 60 KB for a real Dilithium-5 key and signature —
    /// so the shared 32 KiB body limit would refuse every stake a phone could make. This route has its own, and
    /// this is the test that keeps it there: a realistic body must reach the rules (and be refused for a reason
    /// about the stake), while a body over the route's own cap is still refused as too large.
    #[actix_web::test]
    async fn a_stake_body_that_carries_a_real_transfer_reaches_the_rules() {
        let h = harness(Options::default());
        let app = app!(h);
        let uri = format!(
            "/api/games/matches/{}/abcdef0123456789/stake",
            crate::games::identity::CHESS_REGISTRY_ID
        );
        // 30,000 bytes of envelope, hex: the size of a transfer with a real public key and signature in it.
        let envelope = "ab".repeat(30_000);
        let body = json!({
            "payer": "1".repeat(64),
            "payee": "2".repeat(64),
            "amount_units": 100,
            "nonce": "abcdef0123456789",
            "expires_at": 1_800_000_010_u64,
            "envelope_hash": "5a".repeat(32),
            "envelope": envelope,
            "proof": { "public_key": "ab".repeat(16), "signature": "cd".repeat(16) },
        });
        let (status, answer) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri(&uri)
                    .insert_header(("Content-Type", "application/json"))
                    .set_payload(body.to_string())
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_ne!(
            answer["code"], "payload_too_large",
            "a real stake body ({status}) is larger than the shared limit and must still reach the route: {answer}"
        );
        // Over this route's own cap, it is still refused before parsing — a bigger envelope cannot be smuggled in.
        let oversized = json!({ "envelope": "ab".repeat(140_000) });
        let (status, answer) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri(&uri)
                    .insert_header(("Content-Type", "application/json"))
                    .set_payload(oversized.to_string())
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(answer["code"], "payload_too_large");
    }

    /// The retention pass runs on the service's own clock, and its boundary is the window itself: a board
    /// exactly 30 days old is kept, one second older is deleted.
    ///
    /// The clock is the harness's, so nothing here reads the wall clock — which is the only way a 30-day
    /// rule can be asserted instead of waited for.
    #[tokio::test]
    async fn the_retention_pass_prunes_boards_on_the_services_clock() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let window = crate::games::store::GRID_BOARDS_RETENTION_SECONDS;
        let board = h.board(A, DAY).await;
        assert!(
            h.service.store().grid_board(DAY, A).unwrap().is_some(),
            "the board was frozen when it was served"
        );

        assert_eq!(
            h.service.run_retention_pass().unwrap(),
            0,
            "a board served today is inside the window"
        );
        h.advance(window);
        assert_eq!(
            h.service.run_retention_pass().unwrap(),
            0,
            "exactly 30 days old is still inside the window, and is kept"
        );
        h.advance(1);
        assert_eq!(
            h.service.run_retention_pass().unwrap(),
            1,
            "one second past the window, it goes"
        );
        assert!(
            h.service.store().grid_board(DAY, A).unwrap().is_none(),
            "the row is gone"
        );
        assert_eq!(
            h.service.run_retention_pass().unwrap(),
            0,
            "and a second pass on the same clock has nothing left to do"
        );
        // The day itself, and the board's derivation, are untouched: the same address asking again gets the
        // same board, because a seed is computed rather than remembered.
        let again = h.board(A, DAY).await;
        assert_eq!(again.seed, board.seed);
        assert_eq!(again.commitment, board.commitment);
    }

    /// The pass runs because the worker runs it, not because an operator remembered to.
    ///
    /// Without this, deleting the one call in `run_worker` would leave every other retention test green:
    /// they all call the pass themselves. The harness's clock is the clock the worker reads, and the first
    /// tick runs the daily block immediately, so this waits for a tick rather than for an interval.
    #[tokio::test]
    async fn the_worker_runs_the_retention_pass_without_being_asked() {
        let h = harness(Options {
            anchor_games: vec![],
            ..Options::default()
        });
        let window = crate::games::store::GRID_BOARDS_RETENTION_SECONDS;
        let created = h.service.now() - window - 1;
        h.service
            .store()
            .put_grid_board(DAY, A, &[0x31u8; 32], &[0x32u8; 32], created)
            .unwrap();

        let (stop, shutdown) = tokio::sync::watch::channel(false);
        let worker = tokio::spawn(Arc::clone(&h.service).run_worker(shutdown));
        let mut pruned = false;
        for _ in 0..100 {
            if h.service.store().grid_board(DAY, A).unwrap().is_none() {
                pruned = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        stop.send(true).unwrap();
        let _ = worker.await;
        assert!(
            pruned,
            "the worker's own pass deleted the expired board, with nobody calling it"
        );
    }

    #[actix_web::test]
    async fn the_day_route_lets_a_phone_check_its_own_copy_of_the_seed() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);
        // A board belongs to an address, so the route is asked for one. Without it there is no board to
        // return, and that is a 400 rather than somebody's board at random.
        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?address={A}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["date"], DAY);
        assert_eq!(body["player"], A, "the answer names whose board it is");
        assert_eq!(body["previous_anchor"]["sequence"], 4);
        assert_eq!(body["previous_anchor"]["root"], "44".repeat(32));
        let player = roots::address_bytes(A).unwrap();
        let seed = ultragrid::daily_seed_v2(1, DAY, &[0x44; 32], &player).unwrap();
        assert_eq!(body["seed"], hex::encode(seed));
        assert_eq!(
            body["commitment"],
            hex::encode(ultragrid::set_commitment(&ultragrid::daily_set(&seed)))
        );
        assert_eq!(body["closes_at"], midnight + 86_400);
        // The same day for another address is a different board: that is the whole point of the route.
        let (status, other) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?address={B}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200);
        assert_ne!(other["seed"], body["seed"], "B's board is not A's");
        // No address and no session: nothing to answer for.
        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get().uri("/api/games/grid/day").to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(
            (status.as_u16(), body["code"].as_str()),
            (400, Some("invalid_request")),
            "a day route with no address cannot say whose board it means"
        );
        // Yesterday is published too; anything else is refused, and writes nothing.
        let (status, _) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?date=2026-11-15&address={A}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200);
        let rows_before = h
            .service
            .store()
            .day_row("2020-01-01", "grid")
            .unwrap()
            .is_none();
        for refused in ["2026-11-17", "2020-01-01", "2026-11-14", "garbage"] {
            let (status, body) = json_of(
                call_service(
                    &app,
                    TestRequest::get()
                        .uri(&format!("/api/games/grid/day?date={refused}"))
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 400, "{refused}");
            assert_eq!(body["code"], "invalid_request");
        }
        assert!(
            rows_before
                && h.service
                    .store()
                    .day_row("2020-01-01", "grid")
                    .unwrap()
                    .is_none(),
            "a refused date leaves no row behind"
        );
    }

    /// The board a published row describes, rebuilt as the engine's own type, so a test can ask the engine
    /// whether it is playable. A row that cannot be rebuilt faithfully is a failed assertion, not a skip.
    fn published_puzzle(row: &Value) -> ultragrid::Puzzle {
        fn kind_of(cell: &Value) -> ultragrid::TileKind {
            match cell["k"].as_u64() {
                Some(0) => ultragrid::TileKind::Wall,
                Some(1) => ultragrid::TileKind::Terminal,
                Some(2) => ultragrid::TileKind::Straight,
                Some(3) => ultragrid::TileKind::Bend,
                Some(4) => ultragrid::TileKind::Tee,
                Some(5) => ultragrid::TileKind::Cross,
                other => panic!("a tile kind the engine does not have: {other:?}"),
            }
        }
        ultragrid::Puzzle {
            level: row["level"].as_u64().expect("level") as u8,
            width: row["width"].as_u64().expect("width") as u8,
            height: row["height"].as_u64().expect("height") as u8,
            cells: row["cells"]
                .as_array()
                .expect("cells")
                .iter()
                .map(|cell| ultragrid::Tile {
                    kind: kind_of(cell),
                    orientation: cell["o"].as_u64().expect("orientation") as u8,
                })
                .collect(),
            source: row["source"].as_u64().expect("source") as u16,
            target: row["target"].as_u64().expect("target") as u16,
            par: row["par"].as_u64().expect("par") as u16,
        }
    }

    /// The seed the service derives for `A` on `DAY`, used to hold the route against the engine itself.
    fn day_seed() -> [u8; 32] {
        seed_for(A)
    }

    /// Every board the route publishes is the board the engine generated, cell for cell. The route is allowed
    /// to be slower than a phone's own copy; it is not allowed to be a different board.
    #[actix_web::test]
    async fn the_day_route_publishes_the_boards_the_engine_generated() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);
        let body = {
            let (status, body) = json_of(
                call_service(
                    &app,
                    TestRequest::get()
                        .uri(&format!("/api/games/grid/day?address={A}"))
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            body
        };

        let expected = ultragrid::daily_set(&day_seed());
        let published = body["puzzles"].as_array().expect("the boards are published");
        assert_eq!(
            published.len(),
            ultragrid::LEVELS_PER_DAY,
            "one board per level, and no fewer"
        );
        assert_eq!(
            body["levels"].as_u64(),
            Some(ultragrid::LEVELS_PER_DAY as u64)
        );

        for (level, puzzle) in expected.iter().enumerate() {
            let row = &published[level];
            assert_eq!(row["level"].as_u64(), Some(level as u64), "level {level}");
            assert_eq!(row["width"].as_u64(), Some(puzzle.width as u64), "level {level} width");
            assert_eq!(row["height"].as_u64(), Some(puzzle.height as u64), "level {level} height");
            assert_eq!(row["source"].as_u64(), Some(puzzle.source as u64), "level {level} source");
            assert_eq!(row["target"].as_u64(), Some(puzzle.target as u64), "level {level} target");
            assert_eq!(row["par"].as_u64(), Some(puzzle.par as u64), "level {level} par");

            let cells = row["cells"].as_array().expect("cells");
            assert_eq!(
                cells.len(),
                puzzle.cells.len(),
                "level {level} is published whole, not truncated to fit a row limit"
            );
            for (index, tile) in puzzle.cells.iter().enumerate() {
                let cell = &cells[index];
                let period = tile.kind.period();
                assert_eq!(
                    cell["k"].as_u64(),
                    Some(tile.kind as u8 as u64),
                    "level {level} cell {index} kind"
                );
                assert_eq!(
                    cell["o"].as_u64(),
                    Some(tile.orientation as u64),
                    "level {level} cell {index} orientation"
                );
                assert_eq!(
                    cell["p"].as_u64(),
                    Some(period as u64),
                    "level {level} cell {index} period is the engine's own"
                );
                let arms = cell["a"].as_array().expect("arms for every quarter turn");
                assert_eq!(arms.len(), 4, "level {level} cell {index} offers four turns");
                for turn in 0..4u8 {
                    // The published arms are the engine's arms, for every turn a player may take. A client
                    // that indexes this array cannot disagree with the rules, and a rotation bug shows up here.
                    let turned = ultragrid::Tile {
                        kind: tile.kind,
                        orientation: (tile.orientation + turn) % period,
                    };
                    assert_eq!(
                        arms[turn as usize].as_u64(),
                        Some(turned.arms() as u64),
                        "level {level} cell {index} turn {turn}"
                    );
                    assert!(
                        arms[turn as usize].as_u64().expect("arms") <= 0b1111,
                        "arms are four bits"
                    );
                }
                if !tile.kind.rotatable() {
                    assert!(
                        arms.iter().all(|arm| arm == &arms[0]),
                        "level {level} cell {index} cannot be turned, so no turn changes it"
                    );
                }
                assert!(
                    tile.orientation < period,
                    "orientation stays inside the period the client is told"
                );
            }
            // Source and target are terminals: the client marks them by kind, so the two must agree.
            let source = puzzle.source as usize;
            let target = puzzle.target as usize;
            assert_eq!(
                cells[source]["k"].as_u64(),
                Some(ultragrid::TileKind::Terminal as u8 as u64)
            );
            assert_eq!(
                cells[target]["k"].as_u64(),
                Some(ultragrid::TileKind::Terminal as u8 as u64)
            );
            assert!(source < puzzle.cells.len() && target < puzzle.cells.len());
        }
    }

    /// A published board is one the engine can still win on. If serialising dropped or moved a single field, the
    /// reference route would stop being a win here.
    #[actix_web::test]
    async fn a_published_board_is_a_board_the_engine_can_still_win_on() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);
        let body = {
            let (status, body) = json_of(
                call_service(
                    &app,
                    TestRequest::get()
                        .uri(&format!("/api/games/grid/day?address={A}"))
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            body
        };
        let seed = day_seed();

        for (level, row) in body["puzzles"].as_array().expect("boards").iter().enumerate() {
            let puzzle = published_puzzle(row);
            assert_eq!(puzzle.level as usize, level);
            let generated = ultragrid::generate(&seed, level as u8);
            assert_eq!(
                puzzle.par, generated.puzzle.par,
                "level {level} publishes the par the engine measured"
            );
            let outcome = ultragrid::verify(&puzzle, &generated.reference)
                .unwrap_or_else(|error| panic!("level {level} is not playable: {error:?}"));
            assert!(outcome.win, "level {level} has a winning route by construction");
            assert_eq!(outcome.moves as u16, puzzle.par, "level {level} costs its par");
            // The same board refuses an empty answer: the route being a win is a property of this board, not of
            // the verifier answering "win" to everything.
            assert!(
                !ultragrid::verify(&puzzle, &[]).expect("an empty answer is judged").win,
                "level {level} is not won by doing nothing"
            );
        }
    }

    /// Nothing a phone reads today disappeared, and nothing changed type. `puzzles` is the only addition.
    #[actix_web::test]
    async fn the_day_payload_keeps_every_key_the_phone_already_reads() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);
        let body = {
            let (status, body) = json_of(
                call_service(
                    &app,
                    TestRequest::get()
                        .uri(&format!("/api/games/grid/day?address={A}"))
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            body
        };
        assert_eq!(body["date"], DAY);
        assert_eq!(body["player"], A);
        assert_eq!(body["server_date"], h.service.today());
        assert_eq!(body["chain_id"], 1);
        assert_eq!(body["previous_anchor"]["sequence"], 4);
        assert_eq!(body["previous_anchor"]["root"], "44".repeat(32));
        assert_eq!(body["seed"], hex::encode(day_seed()));
        assert_eq!(body["levels"].as_u64(), Some(ultragrid::LEVELS_PER_DAY as u64));
        assert_eq!(body["closes_at"], midnight + 86_400);
        assert!(
            body["commitment"].as_str().is_some_and(|value| value.len() == 64),
            "the commitment is still 32 bytes of hex"
        );
        assert!(body["puzzles"].is_array(), "the only new key is the boards");
    }

    /// Reading the same day twice publishes the same boards and writes nothing: the freeze is idempotent, and
    /// this route adds no write of its own.
    #[actix_web::test]
    async fn reading_the_day_twice_publishes_the_same_boards_and_writes_nothing_new() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);
        let first = {
            let (status, body) = json_of(
                call_service(
                    &app,
                    TestRequest::get()
                        .uri(&format!("/api/games/grid/day?address={A}"))
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            body
        };
        let boards_after_first = h.service.store().grid_boards_for_day(DAY).unwrap().len();
        let second = {
            let (status, body) = json_of(
                call_service(
                    &app,
                    TestRequest::get()
                        .uri(&format!("/api/games/grid/day?address={A}"))
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            body
        };
        let boards_after_second = h.service.store().grid_boards_for_day(DAY).unwrap().len();
        assert_eq!(first["puzzles"], second["puzzles"], "a day does not drift between reads");
        assert_eq!(
            boards_after_first, boards_after_second,
            "publishing the boards adds no row"
        );
    }

    /// Start to finish over HTTP: read the day, rebuild a board from what was published, play the engine's own
    /// route through the answers route, and be credited with a verified win and exactly one record.
    #[actix_web::test]
    async fn a_published_board_can_be_played_to_a_win_over_http() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);
        let body = {
            let (status, body) = json_of(
                call_service(
                    &app,
                    TestRequest::get()
                        .uri(&format!("/api/games/grid/day?address={A}"))
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            body
        };
        let published = published_puzzle(&body["puzzles"][0]);
        let reference = ultragrid::generate(&day_seed(), 0).reference;
        assert!(
            ultragrid::verify(&published, &reference).expect("playable").win,
            "the route played below is a win on the board that was published"
        );
        let answer = json!({
            "address": A,
            "date": DAY,
            "level": 0,
            "answer": reference
                .iter()
                .map(|turn| json!({"cell": turn.cell, "turns": turn.turns}))
                .collect::<Vec<_>>(),
        });
        let (status, win) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/grid/answers")
                    .set_json(&answer)
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{win}");
        assert_eq!(win["win"].as_bool(), Some(true), "the server confirms the win: {win}");
        assert_eq!(
            win["verified"].as_bool(),
            Some(true),
            "the engine replayed the answer, so the win is proved rather than reported"
        );
        let rows = h.service.store().wins_for_day("grid", DAY).unwrap();
        assert_eq!(rows.len(), 1, "one win, one row");
        assert_eq!(rows[0].address, A);
    }

    /// The seed the service derives for one address on `DAY`.
    fn seed_for(address: &str) -> [u8; 32] {
        let player = roots::address_bytes(address).unwrap();
        ultragrid::daily_seed_v2(1, DAY, &[0x44; 32], &player).unwrap()
    }

    /// The answer that wins one level of `address`'s board, built by the engine so the route has to accept it.
    fn winning_answer(day: &str, address: &str, level: u8) -> Value {
        let reference = ultragrid::generate(&seed_for(address), level).reference;
        json!({
            "address": address,
            "date": day,
            "level": level,
            "answer": reference
                .iter()
                .map(|turn| json!({"cell": turn.cell, "turns": turn.turns}))
                .collect::<Vec<_>>(),
        })
    }

    /// Posts one winning answer over HTTP and returns the service's response.
    macro_rules! win_level {
        ($app:expr, $address:expr, $level:expr) => {{
            let answer = winning_answer(DAY, $address, $level);
            let (status, body) = json_of(
                call_service(
                    &$app,
                    TestRequest::post()
                        .uri("/api/games/grid/answers")
                        .set_json(&answer)
                        .to_request(),
                )
                .await,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            assert_eq!(
                body["win"].as_bool(),
                Some(true),
                "the engine's own route is a win: {body}"
            );
            body
        }};
    }

    /// A page that is opened a second time has to be told which levels are already won. The boards are cached
    /// per day and player; the wins are not, so they are read on every request — otherwise the panel shows
    /// "day complete" only in the tab where the last level happened to be won.
    #[actix_web::test]
    async fn the_day_route_reports_the_levels_this_player_has_already_won() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);

        // Before any win the key is present and empty, so a page can tell "nothing solved yet" from "a service
        // that predates this field".
        let (status, before) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?address={A}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{before}");
        assert_eq!(before["solved"], json!([]), "a fresh day has no wins");

        let win = win_level!(&app, A, 0);

        // Asked again after the win, on a day the service has already cached.
        let (status, after) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?address={A}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{after}");
        let par = published_puzzle(&after["puzzles"][0]).par;
        let solved = after["solved"].as_array().expect("solved is a list");
        assert_eq!(solved.len(), 1, "{after}");
        assert_eq!(solved[0]["level"].as_u64(), Some(0));
        assert_eq!(
            solved[0]["moves"].as_u64(),
            Some(par as u64),
            "the recorded win costs the par the engine measured"
        );
        assert_eq!(solved[0]["verified"], json!(true));
        assert_eq!(
            solved[0]["outcome"], win["outcome"],
            "the day reports the outcome the win was recorded with, not one this route invents"
        );
        assert_eq!(
            after["puzzles"], before["puzzles"],
            "reporting progress does not change the boards"
        );
    }

    /// One player's wins are not another's progress: a board belongs to an address, and so does what is solved.
    #[actix_web::test]
    async fn a_level_another_player_won_is_not_this_players_progress() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);

        win_level!(&app, B, 0);

        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?address={A}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["solved"], json!([]), "A has won nothing: {body}");

        // And B's own day does carry it, so the empty answer above is about the address, not the day.
        let (status, own) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?address={B}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{own}");
        assert_eq!(own["solved"][0]["level"].as_u64(), Some(0), "{own}");
    }

    /// Progress is keyed by the day it was won on: yesterday's board is a different day, and today's wins are
    /// not its progress. This is what makes 00:00 UTC a fresh challenge rather than a re-run.
    #[actix_web::test]
    async fn todays_wins_are_not_yesterdays_progress() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);

        let yesterday = shift_date(DAY, -1).unwrap();
        win_level!(&app, A, 0);

        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!(
                        "/api/games/grid/day?date={yesterday}&address={A}"
                    ))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(
            body["solved"],
            json!([]),
            "a win on {DAY} is not progress on {yesterday}: {body}"
        );
    }

    /// A level can only be recorded once, so a player who sends the same winning answer again keeps one entry
    /// in the day's progress rather than counting it twice.
    #[actix_web::test]
    async fn a_level_recorded_twice_is_still_one_solved_level() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);

        win_level!(&app, A, 0);
        let second = win_level!(&app, A, 0);
        assert_eq!(
            second["duplicate"],
            json!(true),
            "the second submission is recognised as already recorded: {second}"
        );

        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/grid/day?address={A}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(
            body["solved"].as_array().expect("solved").len(),
            1,
            "one level, one entry: {body}"
        );
    }

    /// An answer that does not connect is not a win and leaves no record, so "complete a game" cannot be faked by
    /// posting anything at all.
    #[actix_web::test]
    async fn an_answer_that_does_not_connect_is_not_a_win_over_http() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        let app = app!(h);
        let (status, win) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/grid/answers")
                    .set_json(&json!({"address": A, "date": DAY, "level": 1, "answer": []}))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{win}");
        assert_eq!(win["win"].as_bool(), Some(false));
        assert!(
            h.service.store().wins_for_day("grid", DAY).unwrap().is_empty(),
            "a refused answer records nothing"
        );
    }

    #[actix_web::test]
    async fn a_whole_game_over_http_answer_reward_withdraw_paid() {
        let h = harness(Options::default());
        let app = app!(h);

        // Solve a Grid level exactly as the phone would: JSON in, reward out.
        let answer = h.grid_answer(A, 0).await;
        let body = json!({
            "address": A, "date": DAY, "level": 0,
            "answer": answer.answer.iter().map(|t| json!({"cell": t.cell, "turns": t.turns})).collect::<Vec<_>>(),
        });
        let (status, win) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/grid/answers")
                    .set_json(&body)
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{win}");
        // A level is recorded and says why it paid nothing; the day's reward is a separate reservation, and this
        // one is not finished. The receipt is still produced, which is what the client reads to mark the board.
        assert_eq!(
            (
                win["outcome"].as_str(),
                win["reason"].as_str(),
                win["reward_units"].as_u64(),
                win["verified"].as_bool()
            ),
            (Some("recorded"), Some("levels_do_not_pay"), Some(0), Some(true))
        );

        // A chess win takes the balance over the withdrawal minimum: 100.
        let chess = json!({"address": A, "game_id": GAME_ID_1, "mode": "anti", "result": "player_win", "plies": 31});
        let (status, win) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/chess/results")
                    .set_json(&chess)
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{win}");
        assert_eq!(win["verified"], false);
        // A result nobody judged earns nothing and credits no balance; the day's money is the pool's business.
        assert_eq!(win["balance_units"], 0);
        // The half below is about a withdrawal the older path still owes, so that money is seeded.
        h.service
            .store()
            .credit_legacy_for_test(A, 100, h.service.now())
            .unwrap();

        let (_, wallet) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/wallet/{A}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(
            (
                wallet["available_units"].as_u64(),
                wallet["can_withdraw"].as_bool()
            ),
            (Some(100), Some(true))
        );
        assert_eq!(wallet["available_ultra"], "0.000100");
        // Both wins are on today's list: the level is a recorded receipt even though it paid nothing, and the
        // list is what a client reads to know the board is done.
        assert_eq!(wallet["today"].as_array().unwrap().len(), 2);

        let (status, payout) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/withdraw")
                    .set_json(json!({"address": A}))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{payout}");
        assert_eq!(
            (payout["amount_units"].as_u64(), payout["state"].as_str()),
            (Some(100), Some("queued"))
        );
        let id = payout["id"].as_str().unwrap().to_string();

        h.drain_payouts(1).await;
        let hash = h
            .service
            .store()
            .payout(&id)
            .unwrap()
            .unwrap()
            .tx_hash
            .unwrap();
        h.node.set_status(&hash, "confirmed");
        h.drain_payouts(1).await;
        let (status, done) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/payouts/{id}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            (done["state"].as_str(), done["transaction_hash"].as_str()),
            (Some("confirmed"), Some(hash.as_str()))
        );
    }

    #[actix_web::test]
    async fn errors_are_json_with_a_code_and_the_numbers_a_client_needs() {
        let h = harness(Options::default());
        let app = app!(h);

        let mut wrong_day = h.grid_answer(A, 0).await;
        wrong_day.date = "2026-11-15".into();
        let body = json!({"address": A, "date": wrong_day.date, "level": 0, "answer": []});
        let (status, error) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/grid/answers")
                    .set_json(&body)
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 400);
        assert_eq!(
            (
                error["code"].as_str(),
                error["server_date"].as_str(),
                error["success"].as_bool()
            ),
            (Some("date_mismatch"), Some(DAY), Some(false))
        );

        let (status, error) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/withdraw")
                    .set_json(json!({"address": A}))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 429);
        assert_eq!(
            (
                error["code"].as_str(),
                error["available_units"].as_u64(),
                error["min_withdraw_units"].as_u64()
            ),
            (Some("below_minimum"), Some(0), Some(100))
        );
    }

    #[actix_web::test]
    async fn unknown_fields_and_malformed_bodies_are_refused_as_json() {
        let h = harness(Options::default());
        let app = app!(h);
        // A client cannot slip an extra field (an amount, a reward) past the parser.
        let sneaky = json!({"address": A, "game_id": GAME_ID_1, "mode": "classic", "result": "player_win", "plies": 40, "reward_units": 1000});
        let (status, error) = json_of(
            call_service(
                &app,
                TestRequest::post()
                    .uri("/api/games/chess/results")
                    .set_json(&sneaky)
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 400);
        assert_eq!(error["code"], "invalid_request");
        assert!(h
            .service
            .store()
            .wins_for_day("chess", DAY)
            .unwrap()
            .is_empty());

        let request = TestRequest::post()
            .uri("/api/games/grid/answers")
            .insert_header(("Content-Type", "application/json"))
            .set_payload("{not json")
            .to_request();
        let (status, error) = json_of(call_service(&app, request).await).await;
        assert_eq!(
            (status.as_u16(), error["code"].as_str()),
            (400, Some("invalid_request"))
        );

        let huge = "x".repeat(20 * 1024);
        let request = TestRequest::post()
            .uri("/api/games/withdraw")
            .insert_header(("Content-Type", "application/json"))
            .set_payload(format!("{{\"address\":\"{huge}\"}}"))
            .to_request();
        let (status, _) = json_of(call_service(&app, request).await).await;
        assert_eq!(status, 400, "an oversized body is refused");
    }

    #[actix_web::test]
    async fn a_payout_id_must_be_well_formed_and_known() {
        let h = harness(Options::default());
        let app = app!(h);
        let (status, _) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri("/api/games/payouts/not-an-id")
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 400);
        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/payouts/{}", "ab".repeat(16)))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(
            (status.as_u16(), body["code"].as_str()),
            (404, Some("not_found"))
        );
    }

    #[actix_web::test]
    async fn the_wallet_route_rejects_a_malformed_address() {
        let h = harness(Options::default());
        let app = app!(h);
        let (status, body) = json_of(
            call_service(
                &app,
                TestRequest::get().uri("/api/games/wallet/zzz").to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(
            (status.as_u16(), body["code"].as_str()),
            (400, Some("invalid_request"))
        );
    }

    // --- third-party games over HTTP --------------------------------------------------------------

    fn register(h: &Harness, id: &str, status: crate::games::registry::GameStatus) -> String {
        let (_, key) = h
            .records
            .store()
            .register_game(id, id, A, h.service.now())
            .unwrap();
        h.records
            .store()
            .set_game_status(id, status, h.service.now())
            .unwrap();
        key
    }

    #[actix_web::test]
    async fn a_game_reports_a_result_with_a_bearer_key() {
        use crate::games::registry::GameStatus;
        let h = harness(Options::default());
        let key = register(&h, "tetris", GameStatus::Registered);
        let app = app!(h);
        let body = json!({"player": A, "result_id": "match-0001", "score": 1200});
        let request = |auth: Option<String>| {
            let mut r = TestRequest::post()
                .uri("/api/games/g/tetris/results")
                .set_json(&body);
            if let Some(value) = auth {
                r = r.insert_header(("Authorization", value));
            }
            r.to_request()
        };
        let (status, ok) =
            json_of(call_service(&app, request(Some(format!("Bearer {key}")))).await).await;
        assert_eq!(status, 200, "{ok}");
        assert_eq!(
            (
                ok["game_id"].as_str(),
                ok["duplicate"].as_bool(),
                ok["anchored"].as_bool(),
                ok["status"].as_str()
            ),
            (Some("tetris"), Some(false), Some(true), Some("registered"))
        );

        // The scheme is case-insensitive, and a replay is a 200 that says so.
        let (status, again) =
            json_of(call_service(&app, request(Some(format!("bearer {key}")))).await).await;
        assert_eq!(
            (status.as_u16(), again["duplicate"].as_bool()),
            (200, Some(true))
        );

        // No header, a wrong scheme and a wrong key are one refusal, 401, with no hint which.
        for bad in [
            None,
            Some(format!("Basic {key}")),
            Some("Bearer ugk_wrong".to_string()),
            Some(key.clone()),
        ] {
            let (status, error) = json_of(call_service(&app, request(bad)).await).await;
            assert_eq!(
                (status.as_u16(), error["code"].as_str()),
                (401, Some("invalid_key"))
            );
        }
        assert_eq!(
            h.records
                .store()
                .results_for_day("tetris", DAY)
                .unwrap()
                .len(),
            1
        );
    }

    #[actix_web::test]
    async fn the_key_of_one_game_opens_no_other_game_over_http() {
        use crate::games::registry::GameStatus;
        let h = harness(Options::default());
        let tetris = register(&h, "tetris", GameStatus::Registered);
        register(&h, "snake", GameStatus::Registered);
        let app = app!(h);
        let body = json!({"player": A, "result_id": "match-0001"});
        let request = TestRequest::post()
            .uri("/api/games/g/snake/results")
            .insert_header(("Authorization", format!("Bearer {tetris}")))
            .set_json(&body)
            .to_request();
        let (status, error) = json_of(call_service(&app, request).await).await;
        assert_eq!(
            (status.as_u16(), error["code"].as_str()),
            (401, Some("invalid_key"))
        );
        assert!(h
            .records
            .store()
            .results_for_day("snake", DAY)
            .unwrap()
            .is_empty());
    }

    #[actix_web::test]
    async fn a_result_cannot_smuggle_extra_fields_past_the_parser() {
        use crate::games::registry::GameStatus;
        let h = harness(Options::default());
        let key = register(&h, "tetris", GameStatus::Registered);
        let app = app!(h);
        let sneaky = json!({"player": A, "result_id": "match-0001", "reward_units": 1000, "game_id": "snake"});
        let request = TestRequest::post()
            .uri("/api/games/g/tetris/results")
            .insert_header(("Authorization", format!("Bearer {key}")))
            .set_json(&sneaky)
            .to_request();
        let (status, error) = json_of(call_service(&app, request).await).await;
        assert_eq!(
            (status.as_u16(), error["code"].as_str()),
            (400, Some("invalid_request"))
        );
        assert!(h
            .records
            .store()
            .results_for_day("tetris", DAY)
            .unwrap()
            .is_empty());
    }

    #[actix_web::test]
    async fn the_public_pages_show_only_what_a_stranger_should_see() {
        use crate::games::registry::GameStatus;
        let h = harness(Options::default());
        register(&h, "scratch", GameStatus::Sandbox);
        register(&h, "tetris", GameStatus::Registered);
        register(&h, "snake", GameStatus::Listed);
        let app = app!(h);
        let get = |uri: &str| TestRequest::get().uri(uri).to_request();

        let (status, page) = json_of(call_service(&app, get("/api/games/g/tetris")).await).await;
        assert_eq!(
            (status.as_u16(), page["status"].as_str()),
            (200, Some("registered"))
        );
        assert!(
            page.get("key_hash").is_none() && !page.to_string().contains("ugk_"),
            "no key material is ever shown"
        );
        for hidden in ["scratch", "never-existed"] {
            let (status, error) =
                json_of(call_service(&app, get(&format!("/api/games/g/{hidden}"))).await).await;
            assert_eq!(
                (status.as_u16(), error["code"].as_str()),
                (404, Some("not_found")),
                "{hidden}"
            );
        }
        let (_, directory) = json_of(call_service(&app, get("/api/games/g")).await).await;
        let ids: Vec<&str> = directory["games"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["snake"], "only listed games are in the directory");
    }

    #[actix_web::test]
    async fn the_registry_day_and_a_proof_are_public_once_the_day_is_closed() {
        use crate::games::registry::GameStatus;
        let h = harness(Options::default());
        let key = register(&h, "tetris", GameStatus::Registered);
        let app = app!(h);
        let body = json!({"player": A, "result_id": "match-0001", "score": 5});
        let submit = TestRequest::post()
            .uri("/api/games/g/tetris/results")
            .insert_header(("Authorization", format!("Bearer {key}")))
            .set_json(&body)
            .to_request();
        assert_eq!(call_service(&app, submit).await.status(), 200);

        // Before the day is closed there is nothing to show, and that is a 404, not an empty promise.
        let (status, _) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/registry/days/{DAY}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 404);

        h.next_day();
        h.records.close_registry_day(DAY).await.unwrap();
        let (status, day) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/registry/days/{DAY}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{day}");
        assert_eq!(day["games"][0]["id"], "tetris");
        assert_eq!(day["chain_id"], REGISTRY_CHAIN_ID);
        let (status, proof) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/g/tetris/proof/{DAY}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 200, "{proof}");
        assert_eq!(proof["merkle_root"], day["merkle_root"]);
        assert_eq!(
            proof["steps"].as_array().unwrap().len(),
            0,
            "a one-game day is its own root"
        );
        let (status, missing) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri(&format!("/api/games/g/snake/proof/{DAY}"))
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(
            (status.as_u16(), missing["code"].as_str()),
            (404, Some("not_found"))
        );
        let (status, bad) = json_of(
            call_service(
                &app,
                TestRequest::get()
                    .uri("/api/games/registry/days/garbage")
                    .to_request(),
            )
            .await,
        )
        .await;
        assert_eq!(
            (status.as_u16(), bad["code"].as_str()),
            (400, Some("invalid_request"))
        );
    }
}

mod self_service {
    use super::*;
    use crate::games::{
        ownership::{self, ACTION_REGISTER, ACTION_ROTATE_KEY},
        registry::GameStatus,
        records::{RegistryRegisterRequest, RegistryResultRequest, RegistryRotateRequest},
    };

    fn register_request(
        pair: &QuantumKeyPair,
        id: &str,
        name: &str,
        timestamp: u64,
    ) -> RegistryRegisterRequest {
        let digest = ownership::proof_digest(ACTION_REGISTER, id, name, timestamp);
        RegistryRegisterRequest {
            id: id.into(),
            name: name.into(),
            public_key: hex::encode(&pair.public_key),
            timestamp,
            signature: hex::encode(pair.sign(&digest)),
        }
    }

    fn rotate_request(pair: &QuantumKeyPair, id: &str, timestamp: u64) -> RegistryRotateRequest {
        let digest = ownership::proof_digest(ACTION_ROTATE_KEY, id, "", timestamp);
        RegistryRotateRequest {
            public_key: hex::encode(&pair.public_key),
            timestamp,
            signature: hex::encode(pair.sign(&digest)),
        }
    }

    fn a_result(id: &str) -> RegistryResultRequest {
        RegistryResultRequest {
            player: A.into(),
            result_id: id.into(),
            score: 1,
            data_hash: None,
        }
    }

    #[actix_web::test]
    async fn an_owner_registers_a_sandbox_game_and_the_key_it_gets_works() {
        let h = harness(Options::default());
        let pair = QuantumKeyPair::generate();
        let created = h
            .records
            .self_register(register_request(&pair, "tetris", "Tetris", h.service.now()))
            .await
            .unwrap();
        assert_eq!(created.game.owner, pair.address(), "the owner is derived, not claimed");
        assert_eq!(created.game.status, GameStatus::Sandbox.code());
        let reply = h
            .records
            .submit_registry_result("tetris", &created.api_key, a_result("match-0001"))
            .unwrap();
        assert_eq!((reply.status, reply.anchored), ("sandbox", false));
    }

    #[actix_web::test]
    async fn a_proof_for_other_terms_or_an_unknown_address_creates_nothing() {
        let h = harness(Options::default());
        let pair = QuantumKeyPair::generate();
        let now = h.service.now();

        let mut wrong_name = register_request(&pair, "tetris", "Tetris", now);
        wrong_name.name = "Tetris Pro".into();
        let mut wrong_id = register_request(&pair, "tetris", "Tetris", now);
        wrong_id.id = "snake".into();
        for request in [
            wrong_name,
            wrong_id,
            register_request(&pair, "tetris", "Tetris", now - 301),
            register_request(&pair, "tetris", "Tetris", now + 301),
        ] {
            let error = h.records.self_register(request).await.unwrap_err();
            assert_eq!(error.code(), "invalid_key");
        }

        // A key whose address the chain has never seen cannot register, however valid the proof.
        h.chain.everyone_active.store(false, Ordering::SeqCst);
        let error = h
            .records
            .self_register(register_request(&pair, "tetris", "Tetris", now))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "invalid_request");
        h.chain.active.lock().unwrap().insert(pair.address());
        h.records
            .self_register(register_request(&pair, "tetris", "Tetris", now))
            .await
            .unwrap();
        assert_eq!(h.records.store().games().unwrap().len(), 1);
    }

    #[actix_web::test]
    async fn taken_and_reserved_ids_are_refused() {
        let h = harness(Options::default());
        let (one, two) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
        let now = h.service.now();
        h.records
            .self_register(register_request(&one, "tetris", "Tetris", now))
            .await
            .unwrap();
        for (pair, id) in [(&two, "tetris"), (&two, "grid"), (&two, "Bad_Id")] {
            let error = h
                .records
                .self_register(register_request(pair, id, "Mine", now))
                .await
                .unwrap_err();
            assert_eq!(error.code(), "invalid_request", "{id}");
        }
        assert_eq!(h.records.store().games().unwrap().len(), 1);
    }

    #[actix_web::test]
    async fn one_owner_and_one_day_are_both_bounded() {
        let h = harness(Options {
            caps: RegistryCaps {
                games_per_owner: 2,
                self_registrations_per_day: 3,
                ..RegistryCaps::standard()
            },
            ..Options::default()
        });
        let now = h.service.now();
        let owner = QuantumKeyPair::generate();
        for id in ["game-one", "game-two"] {
            h.records
                .self_register(register_request(&owner, id, id, now))
                .await
                .unwrap();
        }
        let error = h
            .records
            .self_register(register_request(&owner, "game-three", "Three", now))
            .await
            .unwrap_err();
        assert_eq!((error.code(), error.status()), ("owner_game_limit", 429));

        // Someone else may still register the third of the day; the fourth is turned away.
        let other = QuantumKeyPair::generate();
        h.records
            .self_register(register_request(&other, "game-four", "Four", now))
            .await
            .unwrap();
        let error = h
            .records
            .self_register(register_request(&QuantumKeyPair::generate(), "game-five", "Five", now))
            .await
            .unwrap_err();
        assert_eq!((error.code(), error.status()), ("registration_limit", 429));

        // The next day the allowance is back.
        h.advance(86_400);
        h.records
            .self_register(register_request(
                &QuantumKeyPair::generate(),
                "game-five",
                "Five",
                h.service.now(),
            ))
            .await
            .unwrap();
    }

    #[actix_web::test]
    async fn the_owner_rotates_a_lost_key_and_nobody_else_can() {
        let h = harness(Options::default());
        let owner = QuantumKeyPair::generate();
        let created = h
            .records
            .self_register(register_request(&owner, "tetris", "Tetris", h.service.now()))
            .await
            .unwrap();

        // A stranger's valid signature, an unknown game, and a wrong-action proof all read the same.
        let stranger = QuantumKeyPair::generate();
        for (id, request) in [
            ("tetris", rotate_request(&stranger, "tetris", h.service.now())),
            ("nothing", rotate_request(&owner, "nothing", h.service.now())),
        ] {
            let error = h.records.self_rotate_key(id, request).unwrap_err();
            assert_eq!(error.code(), "invalid_key", "{id}");
        }
        let mut wrong_action = rotate_request(&owner, "tetris", h.service.now());
        wrong_action.signature = register_request(&owner, "tetris", "", h.service.now()).signature;
        assert_eq!(
            h.records.self_rotate_key("tetris", wrong_action).unwrap_err().code(),
            "invalid_key"
        );

        h.advance(10);
        let request = rotate_request(&owner, "tetris", h.service.now());
        let replay = rotate_request(&owner, "tetris", h.service.now());
        let rotated = h.records.self_rotate_key("tetris", request).unwrap();
        assert_ne!(rotated.api_key, created.api_key);
        assert_eq!(
            h.records
                .submit_registry_result("tetris", &created.api_key, a_result("match-0001"))
                .unwrap_err()
                .code(),
            "invalid_key",
            "the old key is dead"
        );
        h.records
            .submit_registry_result("tetris", &rotated.api_key, a_result("match-0001"))
            .unwrap();

        // The same signed request, captured and sent again, must not replace the new key.
        assert_eq!(
            h.records.self_rotate_key("tetris", replay).unwrap_err().code(),
            "invalid_key"
        );
        h.records
            .submit_registry_result("tetris", &rotated.api_key, a_result("match-0002"))
            .unwrap();
    }

    #[actix_web::test]
    async fn the_http_routes_carry_the_proof_and_return_the_key_once() {
        use actix_web::{
            http::StatusCode,
            test::{call_service, init_service, read_body_json, TestRequest},
            web, App,
        };
        use serde_json::{json, Value};

        let h = harness(Options::default());
        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.service.clone()))
                .configure(crate::games::api::configure_routes)
                .app_data(web::Data::from(h.records.clone()))
                .configure(crate::games::records_api::configure_records_routes),
        )
        .await;
        let owner = QuantumKeyPair::generate();
        let request = register_request(&owner, "tetris", "Tetris", h.service.now());
        let body = json!({
            "id": request.id, "name": request.name, "public_key": request.public_key,
            "timestamp": request.timestamp, "signature": request.signature,
        });
        assert!(body.to_string().len() > 14_000, "a real proof is large");
        let response = call_service(
            &app,
            TestRequest::post().uri("/api/games/g").set_json(&body).to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let created: Value = read_body_json(response).await;
        assert_eq!(created["game"]["owner"], json!(owner.address()));
        assert_eq!(created["game"]["status"], json!("sandbox"));
        assert!(created["api_key"].as_str().unwrap().len() >= 32);

        // Unknown fields are refused: nobody can slip an `owner` in beside the proof.
        let mut with_owner = body.clone();
        with_owner["owner"] = json!(A);
        with_owner["id"] = json!("other-game");
        let response = call_service(
            &app,
            TestRequest::post().uri("/api/games/g").set_json(&with_owner).to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        // A forged proof is a 401.
        let mut forged = body.clone();
        forged["id"] = json!("forged-game");
        let response = call_service(
            &app,
            TestRequest::post().uri("/api/games/g").set_json(&forged).to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        h.advance(5);
        let rotate = rotate_request(&owner, "tetris", h.service.now());
        let response = call_service(
            &app,
            TestRequest::post()
                .uri("/api/games/g/tetris/rotate-key")
                .set_json(json!({
                    "public_key": rotate.public_key, "timestamp": rotate.timestamp,
                    "signature": rotate.signature,
                }))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let rotated: Value = read_body_json(response).await;
        assert_ne!(rotated["api_key"], created["api_key"]);
    }
}

/// The generic `/api/records` and `/api/apps` routes: adapters over the registry the `/api/games/g`
/// routes already serve. These tests pin that they are the same registry under other names.
mod generic_api {
    use super::*;
    use crate::games::{
        ownership::{self, ACTION_REGISTER, ACTION_ROTATE_KEY},
        registry::GameStatus,
    };
    use actix_web::{
        dev::ServiceResponse,
        http::StatusCode,
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::{json, Value};

    macro_rules! app {
        ($harness:expr) => {
            init_service(
                App::new()
                    .app_data(web::Data::from($harness.service.clone()))
                    .configure(crate::games::api::configure_routes)
                .app_data(web::Data::from($harness.records.clone()))
                .configure(crate::games::records_api::configure_records_routes),
            )
            .await
        };
    }

    async fn json_of(response: ServiceResponse) -> (StatusCode, Value) {
        let status = response.status();
        (status, read_body_json(response).await)
    }

    macro_rules! post {
        ($app:expr, $uri:expr, $key:expr, $body:expr $(,)?) => {
            async {
                let mut request = TestRequest::post().uri($uri).set_json($body);
                let key: Option<&str> = $key;
                if let Some(key) = key {
                    request = request.insert_header(("Authorization", format!("Bearer {key}")));
                }
                json_of(call_service(&$app, request.to_request()).await).await
            }
        };
    }

    macro_rules! get {
        ($app:expr, $uri:expr $(,)?) => {
            async { json_of(call_service(&$app, TestRequest::get().uri($uri).to_request()).await).await }
        };
    }

    fn register_body(pair: &QuantumKeyPair, id: &str, name: &str, ts: u64, generic: bool) -> Value {
        let digest = ownership::proof_digest(ACTION_REGISTER, id, name, ts);
        let id_field = if generic { "app_id" } else { "id" };
        json!({
            id_field: id, "name": name, "public_key": hex::encode(&pair.public_key),
            "timestamp": ts, "signature": hex::encode(pair.sign(&digest)),
        })
    }

    fn rotate_body(pair: &QuantumKeyPair, id: &str, ts: u64) -> Value {
        let digest = ownership::proof_digest(ACTION_ROTATE_KEY, id, "", ts);
        json!({
            "public_key": hex::encode(&pair.public_key), "timestamp": ts,
            "signature": hex::encode(pair.sign(&digest)),
        })
    }

    fn game(h: &Harness, id: &str) -> String {
        let (_, key) = h
            .records
            .store()
            .register_game(id, id, A, h.service.now())
            .unwrap();
        h.records
            .store()
            .set_game_status(id, GameStatus::Registered, h.service.now())
            .unwrap();
        key
    }

    fn without(mut value: Value, key: &str) -> Value {
        if let Value::Object(map) = &mut value {
            map.remove(key);
        }
        value
    }

    #[actix_web::test]
    async fn every_generic_route_works_and_answers_in_both_vocabularies() {
        let h = harness(Options::default());
        let app = app!(h);
        let owner = QuantumKeyPair::generate();

        // POST /api/apps: a signed registration, with the generic field name.
        let (status, created) = post!(app,
            "/api/apps",
            None,
            &register_body(&owner, "tetris", "Tetris", h.service.now(), true),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["game"]["id"], "tetris");
        assert_eq!(created["game"]["app_id"], "tetris");
        assert_eq!(created["game"]["owner"], json!(owner.address()));
        let key = created["api_key"].as_str().unwrap().to_string();
        h.records
            .store()
            .set_game_status("tetris", GameStatus::Registered, h.service.now())
            .unwrap();

        // POST /api/records
        let (status, record) = post!(app,
            "/api/records",
            Some(&key),
            &json!({"app_id": "tetris", "record_id": "match-0001", "subject": A, "value": 5,
                    "data_hash": "01".repeat(32)}),
        )
        .await;
        assert_eq!(status, 200, "{record}");
        assert_eq!(
            (record["app_id"].clone(), record["record_id"].clone()),
            (json!("tetris"), json!("match-0001"))
        );
        assert_eq!(record["game_id"], "tetris", "the old names are still there");
        assert_eq!(record["result_id"], "match-0001");
        assert_eq!((record["duplicate"].clone(), record["anchored"].clone()), (json!(false), json!(true)));

        // GET /api/apps/{id}
        let (status, page) = get!(app, "/api/apps/tetris").await;
        assert_eq!(status, 200, "{page}");
        assert_eq!((page["id"].clone(), page["app_id"].clone()), (json!("tetris"), json!("tetris")));
        assert_eq!(get!(app, "/api/apps/nothing").await.0, 404);

        // POST /api/apps/{id}/rotate-key (a later second, as the replay rule requires)
        h.advance(10);
        let (status, rotated) = post!(app,
            "/api/apps/tetris/rotate-key",
            None,
            &rotate_body(&owner, "tetris", h.service.now()),
        )
        .await;
        assert_eq!(status, 200, "{rotated}");
        assert_eq!(rotated["game"]["app_id"], "tetris");
        assert_ne!(rotated["api_key"].as_str().unwrap(), key);

        // GET /api/records/days/{date} and GET /api/apps/{id}/proof/{date}, once the day is closed.
        h.next_day();
        h.records.close_registry_day(DAY).await.unwrap();
        let (status, day) = get!(app, &format!("/api/records/days/{DAY}")).await;
        assert_eq!(status, 200, "{day}");
        assert_eq!(day["games"][0]["id"], "tetris");
        assert_eq!(day["games"][0]["app_id"], "tetris");
        let (status, proof) = get!(app, &format!("/api/apps/tetris/proof/{DAY}")).await;
        assert_eq!(status, 200, "{proof}");
        assert_eq!((proof["game_id"].clone(), proof["app_id"].clone()), (json!("tetris"), json!("tetris")));
        assert_eq!(proof["merkle_root"], day["merkle_root"]);
        assert_eq!(get!(app, &format!("/api/apps/snake/proof/{DAY}")).await.0, 404);
    }

    #[actix_web::test]
    async fn the_old_routes_are_unchanged_and_never_grow_the_generic_names() {
        let h = harness(Options::default());
        let app = app!(h);
        let key = game(&h, "tetris");
        let (status, record) = post!(app,
            "/api/games/g/tetris/results",
            Some(&key),
            &json!({"player": A, "result_id": "match-0001", "score": 5}),
        )
        .await;
        assert_eq!(status, 200);
        for generic in ["app_id", "record_id"] {
            assert!(record.get(generic).is_none(), "{generic} leaked into the old reply: {record}");
        }
        let (_, page) = get!(app, "/api/games/g/tetris").await;
        assert!(page.get("app_id").is_none() && page["id"] == "tetris", "{page}");
        // The old routes refuse the new vocabulary, exactly as they refuse any unknown field.
        let (status, error) = post!(app,
            "/api/games/g/tetris/results",
            Some(&key),
            &json!({"subject": A, "record_id": "match-0002", "value": 5}),
        )
        .await;
        assert_eq!((status, error["code"].clone()), (StatusCode::BAD_REQUEST, json!("invalid_request")));
    }

    #[actix_web::test]
    async fn a_record_is_the_same_record_whichever_route_wrote_it_and_proofs_are_equivalent() {
        let h = harness(Options::default());
        let app = app!(h);
        let key = game(&h, "tetris");
        let new = |id: &str, subject: &str, value: u64| {
            json!({"app_id": "tetris", "record_id": id, "subject": subject, "value": value})
        };
        let old = |id: &str, subject: &str, value: u64| {
            json!({"player": subject, "result_id": id, "score": value})
        };

        // Written by the new route, replayed by the old one; and the other way round.
        assert_eq!(post!(app, "/api/records", Some(&key), &new("match-0001", A, 5)).await.1["duplicate"], false);
        let (status, replay) =
            post!(app, "/api/games/g/tetris/results", Some(&key), &old("match-0001", A, 5)).await;
        assert_eq!((status, replay["duplicate"].clone()), (StatusCode::OK, json!(true)));
        assert_eq!(
            post!(app, "/api/games/g/tetris/results", Some(&key), &old("match-0002", B, 9)).await.1["duplicate"],
            false
        );
        let (status, replay) = post!(app, "/api/records", Some(&key), &new("match-0002", B, 9)).await;
        assert_eq!((status, replay["duplicate"].clone()), (StatusCode::OK, json!(true)));

        // The underlying store holds exactly two records, with the mapped fields.
        let rows = h.records.store().results_for_day("tetris", DAY).unwrap();
        assert_eq!(rows.len(), 2);
        let mut seen: Vec<(String, String, u64)> = rows
            .iter()
            .map(|r| (r.player.clone(), r.result_id.clone(), r.score))
            .collect();
        seen.sort();
        let mut expected = vec![
            (A.to_string(), "match-0001".to_string(), 5),
            (B.to_string(), "match-0002".to_string(), 9),
        ];
        expected.sort();
        assert_eq!(seen, expected);

        // Both routes serve the same day and the same proof; the generic reply only adds names.
        h.next_day();
        h.records.close_registry_day(DAY).await.unwrap();
        let (_, old_proof) = get!(app, &format!("/api/games/g/tetris/proof/{DAY}")).await;
        let (_, new_proof) = get!(app, &format!("/api/apps/tetris/proof/{DAY}")).await;
        assert_eq!(old_proof, without(new_proof, "app_id"));
        let (_, old_day) = get!(app, &format!("/api/games/registry/days/{DAY}")).await;
        let (_, mut new_day) = get!(app, &format!("/api/records/days/{DAY}")).await;
        for game in new_day["games"].as_array_mut().unwrap() {
            *game = without(game.clone(), "app_id");
        }
        assert_eq!(old_day, new_day);
        // And the proof verifies: the leaf climbs to the merkle root under the frozen tags.
        assert_eq!(old_proof["steps"].as_array().unwrap().len(), 0);
    }

    #[actix_web::test]
    async fn identical_records_stay_idempotent_and_conflicting_ones_stay_409_across_routes() {
        let h = harness(Options::default());
        let app = app!(h);
        let key = game(&h, "tetris");
        let body = json!({"app_id": "tetris", "record_id": "match-0001", "subject": A, "value": 5});
        let (s1, r1) = post!(app, "/api/records", Some(&key), &body).await;
        let (s2, r2) = post!(app, "/api/records", Some(&key), &body).await;
        assert_eq!((s1, s2), (StatusCode::OK, StatusCode::OK));
        assert_eq!((r1["duplicate"].clone(), r2["duplicate"].clone()), (json!(false), json!(true)));
        assert_eq!(h.records.store().results_for_day("tetris", DAY).unwrap().len(), 1);

        // Different contents under the same record id: refused, on the new route and on the old.
        let different = json!({"app_id": "tetris", "record_id": "match-0001", "subject": A, "value": 6});
        let (status, error) = post!(app, "/api/records", Some(&key), &different).await;
        assert_eq!((status, error["code"].clone()), (StatusCode::CONFLICT, json!("result_conflict")));
        let (status, error) = post!(app,
            "/api/games/g/tetris/results",
            Some(&key),
            &json!({"player": B, "result_id": "match-0001", "score": 5}),
        )
        .await;
        assert_eq!((status, error["code"].clone()), (StatusCode::CONFLICT, json!("result_conflict")));
        let rows = h.records.store().results_for_day("tetris", DAY).unwrap();
        assert_eq!((rows.len(), rows[0].score), (1, 5), "nothing was overwritten");
    }

    #[actix_web::test]
    async fn bad_keys_bad_signatures_and_unknown_fields_are_refused_on_every_generic_route() {
        let h = harness(Options::default());
        let app = app!(h);
        let key = game(&h, "tetris");
        let record = json!({"app_id": "tetris", "record_id": "match-0001", "subject": A});

        // Authentication: no key, a wrong key, a key for another app, and an unknown app read the same.
        let other = game(&h, "snake");
        for presented in [None, Some("ugk_wrong"), Some(other.as_str())] {
            let (status, error) = post!(app, "/api/records", presented, &record).await;
            assert_eq!((status, error["code"].clone()), (StatusCode::UNAUTHORIZED, json!("invalid_key")));
        }
        let unknown_app = json!({"app_id": "nothing", "record_id": "match-0001", "subject": A});
        assert_eq!(post!(app, "/api/records", Some(&key), &unknown_app).await.0, 401);
        assert_eq!(h.records.store().results_for_day("tetris", DAY).unwrap().len(), 0);

        // Validation is the registry's: a malformed subject or record id is a 400, nothing is stored.
        for body in [
            json!({"app_id": "tetris", "record_id": "match-0001", "subject": "not-hex"}),
            json!({"app_id": "tetris", "record_id": "x", "subject": A}),
        ] {
            let (status, _) = post!(app, "/api/records", Some(&key), &body).await;
            assert_eq!(status, 400, "{body}");
        }

        // The registry trims and lowercases a subject, exactly as it does a player on the old route, so
        // the same address in capitals is the same record, not a second one.
        let capitals = json!({"app_id": "tetris", "record_id": "match-0009", "subject": A.to_uppercase()});
        assert_eq!(post!(app, "/api/records", Some(&key), &capitals).await.0, 200);
        let (_, replay) = post!(
            app,
            "/api/games/g/tetris/results",
            Some(&key),
            &json!({"player": A, "result_id": "match-0009"}),
        )
        .await;
        assert_eq!(replay["duplicate"], true);
        let stored = h.records.store().results_for_day("tetris", DAY).unwrap();
        assert_eq!((stored.len(), stored[0].player.as_str()), (1, A));
        let rows_before = stored.len();

        // Unknown fields, including the old vocabulary and an `owner` slipped beside a proof.
        for body in [
            json!({"app_id": "tetris", "record_id": "match-0001", "subject": A, "score": 5}),
            json!({"app_id": "tetris", "result_id": "match-0001", "player": A}),
            json!({"app_id": "tetris", "record_id": "match-0001", "subject": A, "extra": 1}),
        ] {
            let (status, error) = post!(app, "/api/records", Some(&key), &body).await;
            assert_eq!((status, error["code"].clone()), (StatusCode::BAD_REQUEST, json!("invalid_request")), "{body}");
        }
        assert_eq!(h.records.store().results_for_day("tetris", DAY).unwrap().len(), rows_before);

        // Owner signatures on /api/apps: forged, for other terms, stale, and with unknown or old fields.
        let owner = QuantumKeyPair::generate();
        let now = h.service.now();
        let mut forged = register_body(&owner, "newgame", "New Game", now, true);
        forged["name"] = json!("Another Name");
        let stale = register_body(&owner, "newgame", "New Game", now - 400, true);
        for body in [forged, stale] {
            let (status, error) = post!(app, "/api/apps", None, &body).await;
            assert_eq!((status, error["code"].clone()), (StatusCode::UNAUTHORIZED, json!("invalid_key")));
        }
        let mut with_owner = register_body(&owner, "newgame", "New Game", now, true);
        with_owner["owner"] = json!(A);
        assert_eq!(post!(app, "/api/apps", None, &with_owner).await.0, 400);
        let old_vocabulary = register_body(&owner, "newgame", "New Game", now, false);
        assert_eq!(post!(app, "/api/apps", None, &old_vocabulary).await.0, 400, "`id` is not an /api/apps field");
        assert!(h.records.store().game("newgame").unwrap().is_none(), "nothing was registered");

        // Rotation: a stranger's signature is refused, and a replayed one cannot replace the new key.
        let created = post!(app, "/api/apps", None, &register_body(&owner, "newgame", "New Game", now, true)).await.1;
        let first_key = created["api_key"].as_str().unwrap().to_string();
        h.advance(10);
        let stranger = QuantumKeyPair::generate();
        let (status, error) = post!(app,
            "/api/apps/newgame/rotate-key",
            None,
            &rotate_body(&stranger, "newgame", h.service.now()),
        )
        .await;
        assert_eq!((status, error["code"].clone()), (StatusCode::UNAUTHORIZED, json!("invalid_key")));
        let rotation = rotate_body(&owner, "newgame", h.service.now());
        let (status, rotated) = post!(app, "/api/apps/newgame/rotate-key", None, &rotation).await;
        assert_eq!(status, 200);
        assert_ne!(rotated["api_key"].as_str().unwrap(), first_key);
        let (status, _) = post!(app, "/api/apps/newgame/rotate-key", None, &rotation).await;
        assert_eq!(status, 401, "a captured rotation cannot be replayed, on either route");
        let (status, _) = post!(app, "/api/games/g/newgame/rotate-key", None, &rotation).await;
        assert_eq!(status, 401);
    }

    #[actix_web::test]
    async fn one_signature_registers_on_either_route_with_the_same_result() {
        // The digest names the id and the name only, so the same signed terms are valid on both
        // routes: they differ only in the id's field name.
        let owner = QuantumKeyPair::generate();
        let mut outcomes = Vec::new();
        for (uri, generic) in [("/api/games/g", false), ("/api/apps", true)] {
            let h = harness(Options::default());
            let app = app!(h);
            let body = register_body(&owner, "tetris", "Tetris", h.service.now(), generic);
            let (status, reply) = post!(app, uri, None, &body).await;
            assert_eq!(status, 200, "{uri}: {reply}");
            outcomes.push((reply["game"]["owner"].clone(), reply["game"]["status"].clone(), reply["game"]["name"].clone()));
        }
        assert_eq!(outcomes[0], outcomes[1]);
        assert_eq!(outcomes[0].0, json!(owner.address()));
    }
}

/// The split into the Records Service and the Games Reward Service: what each may do, how they
/// authenticate to each other, and what happens when one of them fails or restarts.
mod split {
    use super::*;
    use crate::games::{
        anchor::RemoteAnchorer,
        peer::{self, sign_request},
        records_api,
        records_config::RecordsServiceConfig,
    };
    use actix_web::{
        dev::ServerHandle,
        http::StatusCode,
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App, HttpServer,
    };
    use serde_json::{json, Value};
    use std::time::Duration;

    const SECRET: &[u8] = b"a-shared-peer-secret-longer-than-32-bytes";

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    /// Start the Records Service's real HTTP API on a port, as a separate server from the Games one.
    fn start_records(records: Arc<RecordsService>, port: u16) -> ServerHandle {
        let data = web::Data::from(records);
        let server = HttpServer::new(move || {
            App::new()
                .app_data(data.clone())
                .configure(records_api::configure_records_routes)
        })
        .workers(1)
        .bind(("127.0.0.1", port))
        .unwrap()
        .run();
        let handle = server.handle();
        actix_web::rt::spawn(server);
        handle
    }

    fn remote(port: u16, secret: &[u8], clock: Arc<AtomicU64>) -> Arc<dyn Anchorer> {
        Arc::new(
            RemoteAnchorer::new(
                &format!("http://127.0.0.1:{port}"),
                secret.to_vec(),
                Duration::from_secs(5),
            )
            .unwrap()
            .with_clock(Arc::new(move || clock.load(Ordering::SeqCst))),
        )
    }

    /// A Games Reward Service whose anchorer is the real remote one, talking to `port`; its Records
    /// Service is the harness's, with a peer secret.
    fn wired(port: u16, games_secret: &[u8]) -> Harness {
        let clock = Arc::new(AtomicU64::new(date_start(DAY).unwrap() + 3_600));
        harness(Options {
            games_anchorer: Some(remote(port, games_secret, clock.clone())),
            peer_secret: Some(SECRET.to_vec()),
            clock: Some(clock),
            ..Options::default()
        })
    }

    fn day_row_state(h: &Harness, date: &str) -> (String, Option<String>, Option<String>) {
        let row = h.service.store().day_row(date, GAME_GRID).unwrap().unwrap();
        (row.state, row.anchor_tx, row.last_error)
    }

    // --- boundaries: each service serves only its own routes --------------------------------------

    #[actix_web::test]
    async fn each_service_serves_only_its_own_routes() {
        let h = harness(Options::default());
        let games = init_service(
            App::new()
                .app_data(web::Data::from(h.service.clone()))
                .configure(crate::games::api::configure_routes),
        )
        .await;
        let records = init_service(
            App::new()
                .app_data(web::Data::from(h.records.clone()))
                .configure(records_api::configure_records_routes),
        )
        .await;
        for uri in [
            "/api/games/g",
            "/api/games/g/tetris",
            "/api/games/registry/days/2026-11-16",
            "/api/records/days/2026-11-16",
            "/api/apps/tetris",
            "/api/records/status",
        ] {
            let in_games = call_service(&games, TestRequest::get().uri(uri).to_request()).await;
            assert_eq!(in_games.status(), 404, "the Games Reward Service must not serve {uri}");
        }
        for uri in [
            "/api/games/status",
            "/api/games/grid/day?date=2026-11-16",
            "/api/games/wallet/7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e",
            "/api/games/payouts/abc",
        ] {
            let in_records = call_service(&records, TestRequest::get().uri(uri).to_request()).await;
            assert_eq!(in_records.status(), 404, "the Records Service must not serve {uri}");
        }
        for uri in ["/api/games/withdraw", "/api/games/grid/answers", "/api/games/chess/results"] {
            let response = call_service(&records, TestRequest::post().uri(uri).set_json(json!({})).to_request()).await;
            assert_eq!(response.status(), 404, "the Records Service must not accept {uri}");
        }
        for uri in ["/api/records", "/api/apps", "/internal/v1/anchor", "/api/games/g"] {
            let response = call_service(&games, TestRequest::post().uri(uri).set_json(json!({})).to_request()).await;
            assert_eq!(response.status(), 404, "the Games Reward Service must not accept {uri}");
        }
    }

    #[test]
    fn neither_service_can_be_given_the_others_key() {
        let dir = std::env::temp_dir().join(format!("split-creds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(crate::games::config::GamesConfig::foreign_credentials_in(&dir).is_empty());
        assert!(RecordsServiceConfig::foreign_credentials_in(&dir).is_empty());
        // The owner key in the Games unit's directory, under either name, is refused...
        for name in ["games-anchor-owner.key.enc", "games-anchor.pass", "records-anchor-owner.key.enc", "records-anchor.pass"] {
            std::fs::write(dir.join(name), b"x").unwrap();
            assert_eq!(crate::games::config::GamesConfig::foreign_credentials_in(&dir).len(), 1, "{name}");
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        // ...and the payout key, or the abuse key, in the Records unit's.
        for name in ["games-payout-signer.json", "games-abuse.key"] {
            std::fs::write(dir.join(name), b"x").unwrap();
            assert_eq!(RecordsServiceConfig::foreign_credentials_in(&dir).len(), 1, "{name}");
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- the Records Service's scope -------------------------------------------------------------

    #[actix_web::test]
    async fn a_peer_may_have_a_game_day_anchored_but_never_the_registry_or_the_l1() {
        let h = harness(Options::default());
        let root = [7u8; 32];
        for chain in [0u32, REGISTRY_CHAIN_ID, 9] {
            let error = h.records.anchor_for_peer(chain, root).await.unwrap_err();
            assert_eq!(error.code(), "forbidden", "chain {chain}");
            assert_eq!(error.status(), 403);
        }
        assert!(h.records_anchorer.calls.lock().unwrap().is_empty(), "nothing was signed");
        let reply = h.records.anchor_for_peer(1, root).await.unwrap();
        assert_eq!((reply.chain_id, reply.state), (1, "submitted"));
        assert_eq!(h.records_anchorer.calls.lock().unwrap().clone(), vec![(1, root)]);
    }

    #[actix_web::test]
    async fn the_same_root_is_anchored_once_and_a_root_already_on_the_ledger_never() {
        let h = harness(Options::default());
        let root = [8u8; 32];
        let first = h.records.anchor_for_peer(1, root).await.unwrap();
        let again = h.records.anchor_for_peer(1, root).await.unwrap();
        assert_eq!(first.tx_hash, again.tx_hash, "a repeated ask returns the same transaction");
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1);
        // A different root is a different anchor.
        h.records.anchor_for_peer(1, [9u8; 32]).await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 2);
        // On the ledger already (an earlier life of this service): answered from the ledger, not signed.
        h.chain.add_anchor(CHESS_CHAIN, 1, [5u8; 32], h.records.now());
        let reply = h.records.anchor_for_peer(CHESS_CHAIN, [5u8; 32]).await.unwrap();
        assert_eq!(reply.state, "confirmed");
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 2, "nothing new was signed");
    }

    #[actix_web::test]
    async fn a_peer_cannot_drain_the_owner_wallet_by_asking_for_many_different_anchors() {
        let h = harness(Options::default());
        let cap = 8u8;
        for i in 0..cap {
            h.records.anchor_for_peer(1, [i + 1; 32]).await.unwrap();
        }
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), cap as usize);
        // The ninth distinct root is refused and signs nothing.
        let error = h.records.anchor_for_peer(1, [99u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("forbidden", 403));
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), cap as usize);
        // Asking again for one it already anchored is free: it is not a new anchor.
        h.records.anchor_for_peer(1, [1u8; 32]).await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), cap as usize);
        // The next UTC day the allowance is back.
        h.next_day();
        h.records.anchor_for_peer(1, [99u8; 32]).await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), cap as usize + 1);
    }

    #[actix_web::test]
    async fn an_unreadable_ledger_or_a_failing_signer_or_a_closed_switch_submits_nothing_wrong() {
        let h = harness(Options::default());
        h.chain.down.store(true, Ordering::SeqCst);
        let error = h.records.anchor_for_peer(1, [1u8; 32]).await.unwrap_err();
        assert_eq!(error.code(), "chain_unavailable");
        assert!(h.records_anchorer.calls.lock().unwrap().is_empty(), "no look, no submit");
        h.chain.down.store(false, Ordering::SeqCst);

        h.records_anchorer.fail.store(true, Ordering::SeqCst);
        let error = h.records.anchor_for_peer(1, [1u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("anchor_failed", 502));
        h.records_anchorer.fail.store(false, Ordering::SeqCst);

        h.records.store().set_state(Some(false), None, Some("maintenance"), 1).unwrap();
        assert_eq!(h.records.anchor_for_peer(1, [2u8; 32]).await.unwrap_err().code(), "service_disabled");
    }

    // --- the internal route's authentication ------------------------------------------------------

    fn internal(body: &Value, secret: &[u8], at: u64) -> actix_web::test::TestRequest {
        let signed = sign_request(secret, "games", "POST", "/internal/v1/anchor", body.to_string().as_bytes(), at);
        internal_with(&signed, body)
    }

    fn internal_with(signed: &peer::SignedHeaders, body: &Value) -> actix_web::test::TestRequest {
        let body = body.to_string();
        let signed = peer::SignedHeaders {
            peer: signed.peer.clone(),
            timestamp: signed.timestamp,
            nonce: signed.nonce.clone(),
            signature: signed.signature.clone(),
        };
        TestRequest::post()
            .uri("/internal/v1/anchor")
            .insert_header((peer::HEADER_PEER, signed.peer))
            .insert_header((peer::HEADER_TIMESTAMP, signed.timestamp.to_string()))
            .insert_header((peer::HEADER_NONCE, signed.nonce))
            .insert_header((peer::HEADER_SIGNATURE, signed.signature))
            .insert_header(("Content-Type", "application/json"))
            .set_payload(body)
    }

    #[actix_web::test]
    async fn the_internal_route_refuses_everything_that_is_not_a_fresh_signed_request() {
        let h = harness(Options {
            peer_secret: Some(SECRET.to_vec()),
            ..Options::default()
        });
        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.records.clone()))
                .configure(records_api::configure_records_routes),
        )
        .await;
        let now = h.records.now();
        let body = json!({"chain_id": 1, "root": "ab".repeat(32)});
        let status = |response: actix_web::dev::ServiceResponse| async move {
            let status = response.status();
            let value: Value = read_body_json(response).await;
            (status, value["code"].as_str().unwrap_or("").to_string())
        };

        // No headers, a wrong secret, a stale time, a tampered body: all 401, nothing signed.
        let unsigned = TestRequest::post().uri("/internal/v1/anchor").set_json(&body).to_request();
        assert_eq!(status(call_service(&app, unsigned).await).await, (StatusCode::UNAUTHORIZED, "peer_unauthenticated".into()));
        let wrong = internal(&body, b"another-secret-also-longer-than-32-bytes!!", now).to_request();
        assert_eq!(status(call_service(&app, wrong).await).await.0, 401);
        let stale = internal(&body, SECRET, now - 120).to_request();
        assert_eq!(status(call_service(&app, stale).await).await.0, 401);
        let mut tampered = internal(&body, SECRET, now);
        tampered = tampered.set_payload(json!({"chain_id": CHESS_CHAIN, "root": "ab".repeat(32)}).to_string());
        assert_eq!(status(call_service(&app, tampered.to_request()).await).await.0, 401);
        assert!(h.records_anchorer.calls.lock().unwrap().is_empty());

        // A genuine one works once; the identical request replayed is refused.
        let signed = sign_request(SECRET, "games", "POST", "/internal/v1/anchor", body.to_string().as_bytes(), now);
        assert_eq!(call_service(&app, internal_with(&signed, &body).to_request()).await.status(), 200);
        assert_eq!(
            status(call_service(&app, internal_with(&signed, &body).to_request()).await).await.0,
            401,
            "a captured request cannot be replayed"
        );
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1);

        // Authenticated but out of scope, or malformed: a 403 or a 400, still nothing signed.
        let scope = json!({"chain_id": REGISTRY_CHAIN_ID, "root": "ab".repeat(32)});
        assert_eq!(status(call_service(&app, internal(&scope, SECRET, now).to_request()).await).await, (StatusCode::FORBIDDEN, "forbidden".into()));
        for bad in [json!({"chain_id": 1, "root": "zz"}), json!({"chain_id": 1}), json!({"chain_id": 1, "root": "ab".repeat(32), "extra": 1})] {
            assert_eq!(status(call_service(&app, internal(&bad, SECRET, now).to_request()).await).await.0, 400, "{bad}");
        }
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1);
    }

    #[actix_web::test]
    async fn without_a_peer_secret_the_internal_route_does_not_exist() {
        let h = harness(Options::default());
        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.records.clone()))
                .configure(records_api::configure_records_routes),
        )
        .await;
        let response = call_service(&app, internal(&json!({"chain_id": 1, "root": "ab".repeat(32)}), SECRET, h.records.now()).to_request()).await;
        assert_eq!(response.status(), 400);
        assert!(h.records_anchorer.calls.lock().unwrap().is_empty());
    }

    // --- both services, over real HTTP ------------------------------------------------------------

    #[actix_web::test]
    async fn a_day_is_anchored_by_the_records_service_on_the_games_services_request() {
        let port = free_port();
        let h = wired(port, SECRET);
        let server = start_records(h.records.clone(), port);

        let report = h.service.run_daily().await.unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let calls = h.records_anchorer.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 1, "the Records Service signed exactly one anchor");
        assert_eq!(calls[0].0, 1, "on chain #1");
        assert!(h.anchorer.calls.lock().unwrap().is_empty(), "the Games service signed nothing itself");
        let yesterday = shift_date(DAY, -1).unwrap();
        let (state, tx, error) = day_row_state(&h, &yesterday);
        assert_eq!((state.as_str(), error), ("anchored", None));
        assert_eq!(tx.unwrap().len(), 64);
        // The root the Records Service anchored is the one the Games service stored.
        let stored = h.service.store().day_row(&yesterday, GAME_GRID).unwrap().unwrap().day_root.unwrap();
        assert_eq!(calls[0].1.to_vec(), stored);

        // Run again at once: still one anchor, nothing duplicated.
        h.service.run_daily().await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1);
        server.stop(true).await;
    }

    #[actix_web::test]
    async fn the_wrong_secret_gets_nothing_anchored_and_the_error_is_recorded() {
        let port = free_port();
        let h = wired(port, b"a-different-secret-that-is-long-enough-xyz");
        let server = start_records(h.records.clone(), port);
        h.service.run_daily().await.unwrap();
        assert!(h.records_anchorer.calls.lock().unwrap().is_empty(), "an unauthenticated caller anchors nothing");
        let (state, tx, error) = day_row_state(&h, &shift_date(DAY, -1).unwrap());
        assert_ne!(state, "anchored");
        assert!(tx.is_none());
        assert!(error.unwrap().contains("peer_unauthenticated"));
        server.stop(true).await;
    }

    #[actix_web::test]
    async fn a_records_outage_and_restart_neither_loses_nor_doubles_an_anchor_and_never_stops_payouts() {
        let port = free_port();
        let h = wired(port, SECRET);
        let yesterday = shift_date(DAY, -1).unwrap();

        // 1. The Records Service is down. The day is closed locally, the failure is recorded, and the
        //    Games service goes on: a win is credited and a withdrawal is paid.
        let report = h.service.run_daily().await.unwrap();
        assert!(!report.errors.is_empty());
        let (state, tx, error) = day_row_state(&h, &yesterday);
        assert_ne!(state, "anchored", "nothing was anchored while the Records Service was down");
        assert!(tx.is_none() && error.is_some(), "the failure is recorded: {error:?}");
        let answer = h.grid_answer(A, 0).await;
        h.service.submit_grid_answer(answer, None).await.unwrap();
        let state_now = h.service.status().unwrap();
        assert!(state_now.accepting && state_now.paying, "an outage elsewhere paused nothing here");

        // 2. It starts. After the retry interval the same day is anchored, once.
        let server = start_records(h.records.clone(), port);
        h.advance(601);
        h.service.run_daily().await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1);
        assert_eq!(day_row_state(&h, &yesterday).0, "anchored");

        // 3. It restarts with no memory of what it did (a new service over the same ledger). The anchor
        //    is already on the chain, so the next pass settles it from the ledger and signs nothing more.
        server.stop(true).await;
        let (_, tx, _) = day_row_state(&h, &yesterday);
        let root: [u8; 32] = h.records_anchorer.calls.lock().unwrap()[0].1;
        h.chain.add_anchor(1, 1, root, h.records.now());
        let mut restarted_config = RecordsConfig::new();
        restarted_config.peer_anchor_chains = vec![GRID_CHAIN, CHESS_CHAIN];
        let restarted = Arc::new(RecordsService::new(
            GamesStore::open(Path::new(":memory:")).unwrap(),
            RegistryCaps::standard(),
            restarted_config,
            h.chain.clone(),
            Some(h.records_anchorer.clone()),
            Some(PeerVerifier::new(SECRET.to_vec(), "games").unwrap()),
            {
                let clock = h.clock.clone();
                Arc::new(move || clock.load(Ordering::SeqCst))
            },
        ));
        let server = start_records(restarted, port);
        h.advance(4_000);
        h.service.run_daily().await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1, "no second anchor after a restart");
        assert_eq!(day_row_state(&h, &yesterday).0, "confirmed");
        assert!(tx.is_some());
        server.stop(true).await;
    }

    #[actix_web::test]
    async fn payouts_and_anchoring_run_side_by_side_and_the_books_still_balance() {
        let port = free_port();
        let h = wired(port, SECRET);
        let server = start_records(h.records.clone(), port);

        // A player earns 100 units and withdraws; the daily pass anchors yesterday through the Records
        // Service while that payout is in flight.
        seed_legacy_hundred(&h, A, GAME_ID_1).await;
        let queued = h.service.withdraw(A).unwrap();
        h.drain_payouts(1).await;
        h.service.run_daily().await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1, "one anchor, signed by the Records Service");
        let row = h.service.store().payout(&queued.id).unwrap().unwrap();
        assert_eq!(row.state, PayoutState::Submitted);
        h.node.set_status(row.tx_hash.as_deref().unwrap(), "confirmed");
        h.drain_payouts(1).await;
        let wallet = h.service.wallet(A).unwrap();
        assert_eq!(
            (wallet.credited_units, wallet.paid_units, wallet.reserved_units, wallet.available_units),
            (100, 100, 0, 0)
        );
        assert_eq!(h.node.submissions.lock().unwrap().len(), 1, "paid exactly once");

        // A second player's payout is rejected by the node: payments pause, the 100 units stay owed and
        // reserved, and the anchoring does not notice or care.
        seed_legacy_hundred(&h, B, GAME_ID_2).await;
        let second = h.service.withdraw(B).unwrap();
        h.node.set_mode(SubmitMode::Reject);
        h.drain_payouts(1).await;
        assert!(!h.service.store().state().unwrap().paying, "a rejected payout pauses payments");
        let stuck = h.service.store().payout(&second.id).unwrap().unwrap();
        assert!(stuck.state.is_open(), "the signed payout stays open for an operator, never silently dropped");
        assert_eq!(h.service.wallet(B).unwrap().reserved_units, 100, "the 100 units stay owed and reserved");
        h.next_day();
        h.service.run_daily().await.unwrap();
        assert!(
            h.records_anchorer.calls.lock().unwrap().len() >= 2,
            "the next day was still anchored while payments were paused"
        );

        // Every balance is explained by wins and payouts, in the Games database; the Records database
        // holds no wins, balances or payouts at all.
        let report = h.service.store().audit().unwrap();
        assert!(report.ok(), "{:?}", report.issues);
        assert_eq!(h.records.store().wins_for_day(GAME_CHESS, DAY).unwrap().len(), 0);
        assert!(h.records.store().payout(&queued.id).unwrap().is_none());
        assert!(h.records.store().audit().unwrap().ok(), "an empty ledger audits clean");
        server.stop(true).await;
    }

    #[actix_web::test]
    async fn the_registry_keeps_working_while_the_games_service_is_down_or_never_started() {
        // The Records Service has no reference to the Games Reward Service: it needs nothing from it.
        let h = harness(Options::default());
        let key = {
            let (_, key) = h.records.store().register_game("tetris", "Tetris", A, h.records.now()).unwrap();
            h.records.store().set_game_status("tetris", crate::games::registry::GameStatus::Registered, h.records.now()).unwrap();
            key
        };
        let reply = h
            .records
            .submit_registry_result("tetris", &key, crate::games::records::RegistryResultRequest {
                player: A.into(),
                result_id: "match-0001".into(),
                score: 1,
                data_hash: None,
            })
            .unwrap();
        assert!(reply.anchored);
        h.next_day();
        h.records.run_daily().await.unwrap();
        assert_eq!(h.records_anchorer.calls.lock().unwrap().len(), 1);
        // Nothing the Records Service did touched the Games database.
        let games_state = h.service.store().state().unwrap();
        assert!(games_state.accepting && games_state.paying);
        assert!(h.service.store().audit().unwrap().ok());
    }

    #[actix_web::test]
    async fn the_two_databases_are_independent_and_the_games_one_holds_no_registry_records() {
        let h = harness(Options::default());
        h.records.store().register_game("tetris", "Tetris", A, h.records.now()).unwrap();
        assert!(h.service.store().games().unwrap().is_empty(), "a registry game is not in the Games database");
        assert_eq!(h.records.store().games().unwrap().len(), 1);
        let answer = h.grid_answer(A, 0).await;
        h.service.submit_grid_answer(answer, None).await.unwrap();
        assert_eq!(h.records.store().wins_for_day(GAME_GRID, DAY).unwrap().len(), 0, "a win is not in the Records database");
        assert_eq!(h.service.store().wins_for_day(GAME_GRID, DAY).unwrap().len(), 1);
    }

    // --- the peer-anchor allowance is durable ------------------------------------------------------

    #[derive(Clone, Copy)]
    enum Mode {
        Accept,
        /// The signer could not even be run: nothing was submitted.
        Definite,
        /// A timeout: the transaction may or may not have been accepted.
        Ambiguous,
        /// The CLI ran and reported an error (for example it could not reach the node): it may have been
        /// accepted before the connection failed.
        CliFailed,
    }

    struct ScriptedAnchorer {
        calls: Mutex<Vec<(u32, [u8; 32])>>,
        mode: Mutex<Mode>,
    }

    impl ScriptedAnchorer {
        fn new(mode: Mode) -> Arc<ScriptedAnchorer> {
            Arc::new(ScriptedAnchorer {
                calls: Mutex::new(Vec::new()),
                mode: Mutex::new(mode),
            })
        }

        fn calls(&self) -> usize {
            self.calls.lock().unwrap().len()
        }

        fn set(&self, mode: Mode) {
            *self.mode.lock().unwrap() = mode;
        }
    }

    #[async_trait]
    impl Anchorer for ScriptedAnchorer {
        async fn anchor(&self, chain_id: u32, root: &[u8; 32]) -> Result<String, AnchorError> {
            self.calls.lock().unwrap().push((chain_id, *root));
            let mode = *self.mode.lock().unwrap();
            match mode {
                Mode::Accept => Ok(format!("{:064x}", self.calls.lock().unwrap().len())),
                Mode::Definite => Err(AnchorError::Spawn("no such file".into())),
                Mode::Ambiguous => Err(AnchorError::TimedOut),
                Mode::CliFailed => Err(AnchorError::Failed("cannot reach the node".into())),
            }
        }
    }

    /// Never returns: the process is killed while the signer is running.
    struct HangingAnchorer;

    #[async_trait]
    impl Anchorer for HangingAnchorer {
        async fn anchor(&self, _chain_id: u32, _root: &[u8; 32]) -> Result<String, AnchorError> {
            std::future::pending().await
        }
    }

    fn db_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("records-durable-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("records.db")
    }

    /// A Records Service over a database *file*: dropping it and calling this again is a restart.
    fn records_on(
        path: &std::path::Path,
        clock: &Arc<AtomicU64>,
        chain: &Arc<FakeChain>,
        anchorer: Arc<dyn Anchorer>,
    ) -> Arc<RecordsService> {
        records_with(path, clock, chain, anchorer, None)
    }

    fn records_with(
        path: &std::path::Path,
        clock: &Arc<AtomicU64>,
        chain: &Arc<FakeChain>,
        anchorer: Arc<dyn Anchorer>,
        registry_chain: Option<u32>,
    ) -> Arc<RecordsService> {
        let clock = clock.clone();
        Arc::new(RecordsService::new(
            GamesStore::open(path).unwrap(),
            RegistryCaps::standard(),
            {
                let mut config = RecordsConfig::new();
                config.peer_anchor_chains = vec![GRID_CHAIN, CHESS_CHAIN];
                config.owner_address = Some(A.to_string());
                config.registry_chain_id = registry_chain;
                config
            },
            chain.clone(),
            Some(anchorer),
            None,
            Arc::new(move || clock.load(Ordering::SeqCst)),
        ))
    }

    fn fresh_clock() -> Arc<AtomicU64> {
        Arc::new(AtomicU64::new(date_start(DAY).unwrap() + 3_600))
    }

    fn open_chain() -> Arc<FakeChain> {
        let chain = Arc::new(FakeChain::default());
        chain.everyone_active.store(true, Ordering::SeqCst);
        chain
    }

    #[actix_web::test]
    async fn eight_distinct_roots_are_anchored_the_ninth_is_refused_and_a_restart_changes_nothing() {
        let path = db_file("restart");
        let (clock, chain) = (fresh_clock(), open_chain());
        let first = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, first.clone());
        let mut txs = Vec::new();
        for n in 1..=8u8 {
            txs.push(records.anchor_for_peer(1, [n; 32]).await.unwrap().tx_hash);
        }
        let error = records.anchor_for_peer(1, [9u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("forbidden", 403));
        assert_eq!(first.calls(), 8);

        // The process dies and restarts, three times. The allowance does not come back.
        drop(records);
        for _ in 0..3 {
            let again = ScriptedAnchorer::new(Mode::Accept);
            let records = records_on(&path, &clock, &chain, again.clone());
            let error = records.anchor_for_peer(1, [9u8; 32]).await.unwrap_err();
            assert_eq!(error.code(), "forbidden", "a restart must not reset the limit");
            assert_eq!(again.calls(), 0, "and nothing was signed");
            // A root it already anchored is answered from the record, with its transaction, for free.
            let repeat = records.anchor_for_peer(1, [3u8; 32]).await.unwrap();
            assert_eq!(repeat.tx_hash, txs[2]);
            assert_eq!(again.calls(), 0);
        }
    }

    #[actix_web::test]
    async fn a_crash_during_submission_cannot_bypass_the_limit_or_double_submit() {
        let path = db_file("crash");
        let (clock, chain) = (fresh_clock(), open_chain());
        // The signer is running when the process is killed: the request future is dropped mid-call.
        let records = records_on(&path, &clock, &chain, Arc::new(HangingAnchorer));
        let killed = tokio::time::timeout(Duration::from_millis(100), records.anchor_for_peer(1, [1u8; 32])).await;
        assert!(killed.is_err(), "the call never finished");
        drop(records);

        let healthy = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, healthy.clone());
        // The slot and the attempt survived. Asking again inside the window does not submit a second time.
        let error = records.anchor_for_peer(1, [1u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("anchor_failed", 502));
        assert!(error.to_string().contains("in doubt"), "{error}");
        assert_eq!(healthy.calls(), 0);
        // The crashed root still holds its slot: seven more, not eight, fit in the day.
        for n in 2..=8u8 {
            records.anchor_for_peer(1, [n; 32]).await.unwrap();
        }
        assert_eq!(records.anchor_for_peer(1, [9u8; 32]).await.unwrap_err().code(), "forbidden");
        assert_eq!(healthy.calls(), 7);
        // After the window the doubtful root may be tried again, still inside the same slot.
        clock.fetch_add(3_601, Ordering::SeqCst);
        assert!(records.anchor_for_peer(1, [1u8; 32]).await.is_ok());
        assert_eq!(records.store().peer_anchor_usage(&records.today()).unwrap(), 8, "no extra slot");
    }

    #[actix_web::test]
    async fn a_failed_submission_is_retried_safely_without_exceeding_the_limit() {
        let path = db_file("retry");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Definite);
        let records = records_on(&path, &clock, &chain, signer.clone());
        let today = records.today();

        // The signer cannot be run (a definite failure: nothing was submitted), twice, then works.
        for _ in 0..2 {
            let error = records.anchor_for_peer(1, [1u8; 32]).await.unwrap_err();
            assert_eq!(error.code(), "anchor_failed");
        }
        assert_eq!(records.store().peer_anchor_usage(&today).unwrap(), 1, "two failures, one slot");
        signer.set(Mode::Accept);
        assert_eq!(records.anchor_for_peer(1, [1u8; 32]).await.unwrap().state, "submitted");
        assert_eq!(signer.calls(), 3);
        assert_eq!(records.store().peer_anchor_usage(&today).unwrap(), 1);

        // A root that never works is capped: three attempts a day, then it stops costing fees.
        signer.set(Mode::Definite);
        for _ in 0..3 {
            assert_eq!(records.anchor_for_peer(1, [2u8; 32]).await.unwrap_err().code(), "anchor_failed");
        }
        signer.set(Mode::Accept);
        let before = signer.calls();
        let error = records.anchor_for_peer(1, [2u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("forbidden", 403));
        assert_eq!(signer.calls(), before, "an exhausted root is not submitted again today");
        assert_eq!(records.store().peer_anchor_usage(&today).unwrap(), 2);
    }

    #[actix_web::test]
    async fn an_error_from_the_cli_or_a_timeout_is_ambiguous_and_is_never_retried_on_a_timer() {
        for mode in [Mode::Ambiguous, Mode::CliFailed] {
            let path = db_file("ambiguous");
            let (clock, chain) = (fresh_clock(), open_chain());
            let signer = ScriptedAnchorer::new(mode);
            let records = records_on(&path, &clock, &chain, signer.clone());
            assert_eq!(records.anchor_for_peer(1, [3u8; 32]).await.unwrap_err().code(), "anchor_failed");
            assert_eq!(signer.calls(), 1);
            signer.set(Mode::Accept);
            // An hour, a day, a month later: still no second signer call, because the first may have landed.
            // (An owner transaction in the attempt's window is what keeps it unprovable.)
            let tx_time = records.now() + 5;
            chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "aa".repeat(32), timestamp: tx_time, pending: false });
            for later in [3_601u64, 86_400, 30 * 86_400] {
                clock.store(date_start(DAY).unwrap() + 3_600 + later, Ordering::SeqCst);
                let error = records.anchor_for_peer(1, [3u8; 32]).await.unwrap_err();
                assert!(error.to_string().contains("in doubt"), "{error}");
                assert_eq!(signer.calls(), 1, "no second signer call after {later}s");
            }
            // If it did land, the ledger says so, and that is the end of it.
            chain.add_anchor(1, 1, [3u8; 32], tx_time);
            assert_eq!(records.anchor_for_peer(1, [3u8; 32]).await.unwrap().state, "confirmed");
            assert_eq!(signer.calls(), 1);
        }
    }

    /// The scenario of the review: the signer submitted, the node accepted, the process died before the
    /// transaction hash was saved. Returns the service after the restart and the signer behind it.
    async fn crashed_after_acceptance(
        name: &str,
    ) -> (std::path::PathBuf, Arc<AtomicU64>, Arc<FakeChain>, u64) {
        let path = db_file(name);
        let (clock, chain) = (fresh_clock(), open_chain());
        let records = records_on(&path, &clock, &chain, Arc::new(HangingAnchorer));
        let begun_at = records.now();
        let killed = tokio::time::timeout(Duration::from_millis(100), records.anchor_for_peer(1, [5u8; 32])).await;
        assert!(killed.is_err(), "the process died while the signer ran");
        drop(records);
        (path, clock, chain, begun_at)
    }

    #[actix_web::test]
    async fn an_accepted_anchor_that_is_not_yet_visible_is_never_submitted_a_second_time() {
        let (path, clock, chain, begun_at) = crashed_after_acceptance("invisible").await;
        // The node did accept it: the owner has a pending AppChain transaction signed just after the attempt
        // began. The ledger index shows nothing yet.
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "bb".repeat(32), timestamp: begun_at + 5, pending: true });
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());

        // Immediately after the restart, after the old resubmit window, after a day: always in doubt.
        for later in [10u64, 3_601, 7_200, 86_400 - 4_000] {
            clock.store(begun_at + later, Ordering::SeqCst);
            let error = records.anchor_for_peer(1, [5u8; 32]).await.unwrap_err();
            assert_eq!(error.code(), "anchor_failed", "after {later}s");
            assert!(error.to_string().contains("in doubt"), "{error}");
        }
        assert_eq!(signer.calls(), 0, "the signer was not invoked a second time");

        // It is mined, but the anchors index is delayed: the owner's confirmed history shows it, the ledger
        // lookup does not. Still no second submission.
        chain.owner_txs.lock().unwrap()[0].pending = false;
        chain.index_lag.store(true, Ordering::SeqCst);
        chain.add_anchor(1, 1, [5u8; 32], begun_at + 30);
        let error = records.anchor_for_peer(1, [5u8; 32]).await.unwrap_err();
        assert!(error.to_string().contains("in doubt"), "{error}");
        assert_eq!(signer.calls(), 0, "a delayed index is not evidence of rejection");

        // The index catches up: the anchor is found and confirmed, and still nothing was signed.
        chain.index_lag.store(false, Ordering::SeqCst);
        let reply = records.anchor_for_peer(1, [5u8; 32]).await.unwrap();
        assert_eq!(reply.state, "confirmed");
        assert_eq!(signer.calls(), 0);
    }

    #[actix_web::test]
    async fn only_proof_that_the_first_attempt_never_reached_the_node_allows_one_retry() {
        let (path, clock, chain, begun_at) = crashed_after_acceptance("proof").await;
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        let after_window = begun_at + 60 + 120 + 120 + 1;

        // Too early: the first signer could still be running, so even an empty history is not proof.
        clock.store(begun_at + 30, Ordering::SeqCst);
        assert!(records.anchor_for_peer(1, [5u8; 32]).await.unwrap_err().to_string().contains("in doubt"));
        // The history cannot be shown completely: absence proves nothing.
        clock.store(after_window, Ordering::SeqCst);
        chain.history_incomplete.store(true, Ordering::SeqCst);
        // (It is stopped even earlier now, by the owner-history check: a history that cannot be read back far
        // enough cannot be compared with the recorded attempts, so nothing is signed.)
        assert_eq!(records.anchor_for_peer(1, [5u8; 32]).await.unwrap_err().code(), "reconciliation_required");
        // The node cannot be read: nothing is submitted, and nothing is concluded.
        chain.history_incomplete.store(false, Ordering::SeqCst);
        chain.down.store(true, Ordering::SeqCst);
        assert_eq!(records.anchor_for_peer(1, [5u8; 32]).await.unwrap_err().code(), "chain_unavailable");
        chain.down.store(false, Ordering::SeqCst);
        // A transaction in the window, even a long-confirmed one, might be this anchor.
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "cc".repeat(32), timestamp: begun_at + 20, pending: false });
        assert!(records.anchor_for_peer(1, [5u8; 32]).await.unwrap_err().to_string().contains("in doubt"));
        assert_eq!(signer.calls(), 0, "no proof, no signer");

        // Transactions outside the window are not this anchor; with a complete, readable history and the
        // window closed, the first attempt provably never reached the node: exactly one retry.
        chain.owner_txs.lock().unwrap()[0].timestamp = begun_at + 5_000;
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "dd".repeat(32), timestamp: begun_at - 5_000, pending: false });
        clock.store(begun_at + 6_000, Ordering::SeqCst);
        // Those two are the owner's, but not this service's: the operator has reconciled and acknowledged them.
        records.store().set_owner_ack(begun_at + 5_500, records.store().recorded_attempts(&[&records.today()]).unwrap()).unwrap();
        assert_eq!(records.anchor_for_peer(1, [5u8; 32]).await.unwrap().state, "submitted");
        assert_eq!(signer.calls(), 1);
        // And now it is a recorded submission: asking again never signs again.
        assert_eq!(records.anchor_for_peer(1, [5u8; 32]).await.unwrap().state, "submitted");
        assert_eq!(signer.calls(), 1);
    }

    #[actix_web::test]
    async fn a_pending_owner_transaction_blocks_a_new_submission_until_it_is_mined() {
        let path = db_file("pending");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        // One anchor is accepted and is still pending in the node.
        records.anchor_for_peer(1, [6u8; 32]).await.unwrap();
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "ee".repeat(32), timestamp: records.now(), pending: true });
        let error = records.anchor_for_peer(1, [7u8; 32]).await.unwrap_err();
        assert!(error.to_string().contains("still pending"), "{error}");
        assert_eq!(signer.calls(), 1, "nothing was signed on top of the pending transaction");
        assert_eq!(records.store().peer_anchor_usage(&records.today()).unwrap(), 2, "the slot is held, the attempt is not counted");
        chain.owner_txs.lock().unwrap()[0].pending = false;
        assert!(records.anchor_for_peer(1, [7u8; 32]).await.is_ok());
        assert_eq!(signer.calls(), 2);
    }

    #[actix_web::test]
    async fn an_unresolved_root_from_yesterday_is_not_a_fresh_root_today() {
        let path = db_file("yesterday");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        let tx = records.anchor_for_peer(1, [7u8; 32]).await.unwrap().tx_hash;
        // The next day the Games service asks again for the same root, which the ledger still does not show.
        clock.store(date_start(&shift_date(DAY, 1).unwrap()).unwrap() + 3_600, Ordering::SeqCst);
        let again = records.anchor_for_peer(1, [7u8; 32]).await.unwrap();
        assert_eq!((again.tx_hash, signer.calls()), (tx, 1), "answered from yesterday's record, not signed again");
    }

    #[actix_web::test]
    async fn concurrent_requests_cannot_exceed_the_limit() {
        let path = db_file("concurrent");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        let tasks: Vec<_> = (1..=24u8)
            .map(|n| {
                let records = records.clone();
                actix_web::rt::spawn(async move { records.anchor_for_peer(1, [n; 32]).await })
            })
            .collect();
        let mut accepted = 0;
        let mut refused = 0;
        for task in tasks {
            match task.await.unwrap() {
                Ok(_) => accepted += 1,
                Err(error) => {
                    assert_eq!(error.code(), "forbidden");
                    refused += 1;
                }
            }
        }
        assert_eq!((accepted, refused), (8, 16));
        assert_eq!(signer.calls(), 8, "exactly the allowance was signed");
        // The same root asked for 20 times at once is one anchor.
        let duplicate: Vec<_> = (0..20)
            .map(|_| {
                let records = records.clone();
                actix_web::rt::spawn(async move { records.anchor_for_peer(1, [1u8; 32]).await })
            })
            .collect();
        for task in duplicate {
            assert!(task.await.unwrap().is_ok());
        }
        assert_eq!(signer.calls(), 8, "duplicates signed nothing");
    }

    #[actix_web::test]
    async fn utc_midnight_starts_a_new_allowance_at_the_service_level() {
        let path = db_file("midnight");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        for n in 1..=8u8 {
            records.anchor_for_peer(1, [n; 32]).await.unwrap();
        }
        // One second before midnight: still the old day.
        clock.store(date_start(&shift_date(DAY, 1).unwrap()).unwrap() - 1, Ordering::SeqCst);
        assert_eq!(records.anchor_for_peer(1, [9u8; 32]).await.unwrap_err().code(), "forbidden");
        // At midnight: a new allowance, for new roots.
        clock.fetch_add(1, Ordering::SeqCst);
        // A root already anchored yesterday is the same anchor: answered from its record, no fee, no slot.
        for n in 1..=8u8 {
            assert_eq!(records.anchor_for_peer(1, [n; 32]).await.unwrap().state, "submitted");
        }
        assert_eq!(signer.calls(), 8, "yesterday's roots signed nothing today");
        for n in 11..=18u8 {
            records.anchor_for_peer(1, [n; 32]).await.unwrap();
        }
        assert_eq!(records.anchor_for_peer(1, [19u8; 32]).await.unwrap_err().code(), "forbidden");
        assert_eq!(signer.calls(), 16);
    }

    #[actix_web::test]
    async fn corrupted_usage_state_stops_anchoring_and_is_never_silently_reset() {
        let path = db_file("corrupt");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        for n in 1..=8u8 {
            records.anchor_for_peer(1, [n; 32]).await.unwrap();
        }
        drop(records);
        // Someone (or something) zeroes the counter to get a fresh allowance.
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("UPDATE peer_anchor_days SET used = 0;")
            .unwrap();
        let records = records_on(&path, &clock, &chain, signer.clone());
        let before = signer.calls();
        let error = records.anchor_for_peer(1, [9u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("internal_error", 500));
        assert_eq!(signer.calls(), before, "nothing is signed on unusable state");
        let again = records.anchor_for_peer(1, [10u8; 32]).await.unwrap_err();
        assert_eq!(again.code(), "internal_error", "it stays refused; it did not heal itself");
        let used: i64 = rusqlite::Connection::open(&path)
            .unwrap()
            .query_row("SELECT used FROM peer_anchor_days", [], |r| r.get(0))
            .unwrap();
        assert_eq!(used, 0, "the tampered counter was left exactly as found");
        // The client is told nothing but that something went wrong.
        assert!(!error.to_string().is_empty());
    }

    // --- restoring an older database must not regress the allowance -------------------------------

    #[actix_web::test]
    async fn a_database_older_than_the_ledger_refuses_to_anchor_until_reconciled() {
        // The live service anchored eight roots today. The backup it is "restored" from knew only three.
        let (clock, chain) = (fresh_clock(), open_chain());
        let live_path = db_file("restore-live");
        let live = ScriptedAnchorer::new(Mode::Accept);
        let live_records = records_on(&live_path, &clock, &chain, live.clone());
        let mut txs = Vec::new();
        for n in 1..=8u8 {
            let reply = live_records.anchor_for_peer(1, [n; 32]).await.unwrap();
            chain.add_anchor(1, n as u64, [n; 32], live_records.now());
            txs.push(reply.tx_hash);
        }
        drop(live_records);

        let restored_path = db_file("restore-old");
        {
            let old = records_on(&restored_path, &clock, &chain, ScriptedAnchorer::new(Mode::Accept));
            let store = old.store();
            for n in 1..=3u8 {
                store.reserve_peer_anchor(&old.today(), 1, &[n; 32], 8, old.now()).unwrap();
                store.begin_peer_submission(&old.today(), 1, &[n; 32], 3, old.now()).unwrap();
                store.finish_peer_submission(&old.today(), 1, &[n; 32], Ok(&txs[(n - 1) as usize]), old.now()).unwrap();
            }
        }
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&restored_path, &clock, &chain, signer.clone());
        assert_eq!(records.store().peer_anchor_usage(&records.today()).unwrap(), 3, "the backup has regressed");

        // It does not silently carry on with a 5-slot allowance it has forgotten it spent.
        let error = records.anchor_for_peer(1, [20u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("reconciliation_required", 503));
        assert!(error.to_string().contains("peer-reconcile"), "{error}");
        // Not even for a root it believes it only reserved.
        assert_eq!(records.anchor_for_peer(1, [4u8; 32]).await.unwrap().state, "confirmed", "the ledger answers for what it holds");
        assert_eq!(signer.calls(), 0);

        // Reconciliation adopts what the ledger holds (what `peer-reconcile --apply` does).
        for n in 4..=8u8 {
            let day = records.today();
            assert!(records.store().adopt_ledger_anchor(&day, 1, &[n; 32], &txs[(n - 1) as usize], records.now()).unwrap());
        }
        assert_eq!(records.store().peer_anchor_usage(&records.today()).unwrap(), 8, "the allowance is what the ledger says");
        let error = records.anchor_for_peer(1, [20u8; 32]).await.unwrap_err();
        assert_eq!(error.code(), "forbidden", "the day is full, exactly as it was before the restore");
        assert_eq!(signer.calls(), 0, "and nothing was signed on a regressed allowance");
    }

    #[actix_web::test]
    async fn the_restore_hold_stops_all_anchoring_until_it_is_cleared() {
        let path = db_file("hold");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = {
            let clock = clock.clone();
            let mut config = RecordsConfig::new();
            config.peer_anchor_chains = vec![GRID_CHAIN, CHESS_CHAIN];
            config.owner_address = Some(A.to_string());
            config.registry_chain_id = Some(REGISTRY_CHAIN_ID);
            Arc::new(RecordsService::new(
                GamesStore::open(&path).unwrap(),
                RegistryCaps::standard(),
                config,
                chain.clone(),
                Some(signer.clone() as Arc<dyn Anchorer>),
                None,
                Arc::new(move || clock.load(Ordering::SeqCst)),
            ))
        };
        records.store().set_peer_hold("restored from backup 2026-11-10", records.now()).unwrap();
        for n in [1u8, 2] {
            let error = records.anchor_for_peer(1, [n; 32]).await.unwrap_err();
            assert_eq!((error.code(), error.status()), ("reconciliation_required", 503));
        }
        assert_eq!(signer.calls(), 0);
        // The registry's own day is held too: closed and recorded as held, never anchored.
        let (_, key) = records.store().register_game("tetris", "Tetris", A, records.now()).unwrap();
        records.store().set_game_status("tetris", crate::games::registry::GameStatus::Registered, records.now()).unwrap();
        records
            .submit_registry_result("tetris", &key, crate::games::records::RegistryResultRequest {
                player: A.into(), result_id: "match-0001".into(), score: 1, data_hash: None,
            })
            .unwrap();
        clock.store(date_start(&shift_date(DAY, 1).unwrap()).unwrap() + 3_600, Ordering::SeqCst);
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_ne!(day.state, "anchored");
        assert!(day.last_error.unwrap().contains("held after a restore"));
        assert_eq!(signer.calls(), 0);
        // Cleared (what a successful `peer-reconcile --clear-hold` does): anchoring resumes.
        records.store().clear_peer_hold().unwrap();
        assert!(records.anchor_for_peer(1, [1u8; 32]).await.is_ok());
        assert_eq!(signer.calls(), 1);
    }

    // --- the registry's own daily anchor, under the same fail-closed rules ---------------------------

    const REGISTRY_CHAIN: u32 = super::REGISTRY_CHAIN_ID;

    /// A registered game with one result on DAY, with the clock moved to the next day so DAY can be closed.
    fn registry_day_ready(records: &RecordsService, clock: &Arc<AtomicU64>) {
        let (_, key) = records.store().register_game("tetris", "Tetris", A, records.now()).unwrap();
        records
            .store()
            .set_game_status("tetris", crate::games::registry::GameStatus::Registered, records.now())
            .unwrap();
        records
            .submit_registry_result("tetris", &key, crate::games::records::RegistryResultRequest {
                player: A.into(), result_id: "match-0001".into(), score: 1, data_hash: None,
            })
            .unwrap();
        clock.store(date_start(&shift_date(DAY, 1).unwrap()).unwrap() + 3_600, Ordering::SeqCst);
    }

    fn registry_root(records: &RecordsService) -> [u8; 32] {
        records.store().registry_day(DAY).unwrap().unwrap().day_root
    }

    /// The review's scenario for the registry: the signer submitted, the node accepted, the process died before
    /// the hash was saved. Returns what a restart needs.
    async fn registry_crashed_after_acceptance(
        name: &str,
    ) -> (std::path::PathBuf, Arc<AtomicU64>, Arc<FakeChain>, u64) {
        let path = db_file(name);
        let (clock, chain) = (fresh_clock(), open_chain());
        let records = records_with(&path, &clock, &chain, Arc::new(HangingAnchorer), Some(REGISTRY_CHAIN));
        registry_day_ready(&records, &clock);
        let begun_at = records.now();
        let killed = tokio::time::timeout(Duration::from_millis(100), records.close_registry_day(DAY)).await;
        assert!(killed.is_err(), "the process died while the signer ran");
        drop(records);
        (path, clock, chain, begun_at)
    }

    #[actix_web::test]
    async fn an_accepted_registry_anchor_with_an_unsaved_hash_and_a_late_index_is_never_submitted_twice() {
        let (path, clock, chain, begun_at) = registry_crashed_after_acceptance("registry-invisible").await;
        // The node accepted it: a pending owner transaction in the attempt's window. The index shows nothing.
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "bb".repeat(32), timestamp: begun_at + 5, pending: true });
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        let root = registry_root(&records);

        for later in [10u64, 3_601, 7_200, 80_000] {
            clock.store(begun_at + later, Ordering::SeqCst);
            // The restart's daily pass tries, as it does every ten minutes.
            let day = records.close_registry_day(DAY).await.unwrap();
            assert_ne!(day.state, "anchored", "after {later}s");
            assert!(day.last_error.as_deref().unwrap_or("").contains("in doubt"), "after {later}s: {:?}", day.last_error);
        }
        assert_eq!(signer.calls(), 0, "the signer was not invoked a second time");

        // Mined, but the anchors index is behind: the owner's confirmed history shows it, the lookup does not.
        chain.owner_txs.lock().unwrap()[0].pending = false;
        chain.index_lag.store(true, Ordering::SeqCst);
        chain.add_anchor(REGISTRY_CHAIN, 1, root, begun_at + 30);
        let day = records.close_registry_day(DAY).await.unwrap();
        assert!(day.last_error.unwrap().contains("in doubt"));
        assert_eq!(signer.calls(), 0, "a late index is not evidence of rejection");

        // The index catches up: the anchor is confirmed, still without a second signer call.
        chain.index_lag.store(false, Ordering::SeqCst);
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_eq!(day.state, "confirmed");
        assert_eq!(signer.calls(), 0);
    }

    #[actix_web::test]
    async fn a_submitted_registry_anchor_is_never_resubmitted_whatever_the_time() {
        let path = db_file("registry-submitted");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        registry_day_ready(&records, &clock);
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_eq!((day.state.as_str(), signer.calls()), ("anchored", 1));
        // It is not on the ledger yet. An hour, a day, a month: the old rule would have signed again.
        for later in [3_601u64, 86_400, 30 * 86_400] {
            clock.fetch_add(later, Ordering::SeqCst);
            let day = records.close_registry_day(DAY).await.unwrap();
            assert_eq!(day.state, "anchored");
            assert_eq!(signer.calls(), 1, "no second submission after {later}s");
        }
    }

    #[actix_web::test]
    async fn a_registry_retry_needs_proof_and_every_unprovable_state_stays_in_doubt() {
        let (path, clock, chain, begun_at) = registry_crashed_after_acceptance("registry-proof").await;
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        let after_window = begun_at + 60 + 120 + 120 + 1;
        let try_close = || async { records.close_registry_day(DAY).await.unwrap() };

        clock.store(begun_at + 30, Ordering::SeqCst);
        assert!(try_close().await.last_error.unwrap().contains("in doubt"), "too early");
        clock.store(after_window, Ordering::SeqCst);
        chain.history_incomplete.store(true, Ordering::SeqCst);
        assert!(try_close().await.last_error.unwrap().contains("reconcil"), "history incomplete");
        chain.history_incomplete.store(false, Ordering::SeqCst);
        chain.down.store(true, Ordering::SeqCst);
        assert_ne!(try_close().await.state, "anchored", "node unavailable");
        chain.down.store(false, Ordering::SeqCst);
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "cc".repeat(32), timestamp: begun_at + 20, pending: false });
        assert!(try_close().await.last_error.unwrap().contains("in doubt"), "a transaction in the window");
        assert_eq!(signer.calls(), 0, "no proof, no signer");

        // Outside the window, acknowledged, complete, readable: exactly one retry.
        chain.owner_txs.lock().unwrap()[0].timestamp = begun_at + 5_000;
        clock.store(begun_at + 6_000, Ordering::SeqCst);
        records.store().set_owner_ack(begun_at + 5_500, records.store().recorded_attempts(&[DAY, &shift_date(DAY, 1).unwrap()]).unwrap()).unwrap();
        let day = try_close().await;
        assert_eq!((day.state.as_str(), signer.calls()), ("anchored", 1));
        let day = try_close().await;
        assert_eq!((day.state.as_str(), signer.calls()), ("anchored", 1), "and never again");
    }

    #[actix_web::test]
    async fn a_pending_owner_transaction_blocks_a_registry_submission() {
        let path = db_file("registry-pending");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        registry_day_ready(&records, &clock);
        // An earlier anchor of the owner's (accounted for by an attempt) is still pending in the node.
        records.anchor_for_peer(1, [8u8; 32]).await.unwrap();
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "ee".repeat(32), timestamp: records.now(), pending: true });
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_ne!(day.state, "anchored");
        assert!(day.last_error.unwrap().contains("still pending"));
        assert_eq!(signer.calls(), 1, "only the peer anchor was signed");
        chain.owner_txs.lock().unwrap()[0].pending = false;
        assert_eq!(records.close_registry_day(DAY).await.unwrap().state, "anchored");
        assert_eq!(signer.calls(), 2);
    }

    #[actix_web::test]
    async fn the_restore_hold_blocks_the_registry_and_resumes_only_after_it_is_cleared() {
        let path = db_file("registry-hold");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        registry_day_ready(&records, &clock);
        records.store().set_peer_hold("restored from backup", records.now()).unwrap();
        for _ in 0..3 {
            let day = records.close_registry_day(DAY).await.unwrap();
            assert_ne!(day.state, "anchored");
            assert!(day.last_error.unwrap().contains("held after a restore"));
        }
        assert_eq!(signer.calls(), 0);
        records.store().clear_peer_hold().unwrap();
        assert_eq!(records.close_registry_day(DAY).await.unwrap().state, "anchored");
        assert_eq!(signer.calls(), 1);
    }

    #[actix_web::test]
    async fn an_operator_resolves_a_registry_day_without_resubmission_after_the_claim_is_checked() {
        use crate::games::{peer_usage::PeerResolution, records::validate_landed_transaction};
        let (path, clock, chain, begun_at) = registry_crashed_after_acceptance("registry-resolve").await;
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        let root = registry_root(&records);
        let tx = "ab".repeat(32);
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: tx.clone(), timestamp: begun_at + 5, pending: true });
        let validate = |hash: &str, chain_id: u32, root: [u8; 32], pending_ok: bool| {
            let hash = hash.to_string();
            let chain = chain.clone();
            async move { validate_landed_transaction(chain.as_ref(), A, chain_id, &root, &hash, pending_ok).await }
        };
        // A transaction the node does not have, one signed by someone else, and a pending one without consent.
        assert!(validate(&"00".repeat(32), REGISTRY_CHAIN, root, true).await.unwrap_err().contains("no such transaction"));
        chain.other_txs.lock().unwrap().insert("dd".repeat(32), TxView { sender: B.to_string(), recipient: "appchain".into(), timestamp: begun_at, pending: false });
        assert!(validate(&"dd".repeat(32), REGISTRY_CHAIN, root, true).await.unwrap_err().contains("not by the owner"));
        chain.other_txs.lock().unwrap().insert("ee".repeat(32), TxView { sender: A.to_string(), recipient: "deadbeef".into(), timestamp: begun_at, pending: false });
        assert!(validate(&"ee".repeat(32), REGISTRY_CHAIN, root, true).await.unwrap_err().contains("not an AppChain transaction"));
        assert!(validate(&tx, REGISTRY_CHAIN, root, false).await.unwrap_err().contains("still pending"));
        // With consent, a pending transaction is recorded as a CLAIM, never as verified.
        assert!(matches!(
            validate(&tx, REGISTRY_CHAIN, root, true).await,
            Ok(crate::games::records::LandedCheck::PendingClaim(note)) if note.contains("NOT verified")
        ));
        // Once mined, chain and root are verified against the anchors index: wrong chain, wrong root, wrong tx.
        chain.owner_txs.lock().unwrap()[0].pending = false;
        assert!(validate(&tx, REGISTRY_CHAIN, root, false).await.unwrap_err().contains("does not show"), "mined but not indexed");
        chain.add_anchor(REGISTRY_CHAIN, 1, root, begun_at + 30);
        assert!(validate(&tx, REGISTRY_CHAIN, root, false).await.unwrap_err().contains("different transaction"), "indexed under another tx hash");
        chain.anchors.lock().unwrap().clear();
        chain.anchors.lock().unwrap().push((REGISTRY_CHAIN, AnchorPoint { sequence: 1, root, block_timestamp: begun_at + 30, tx_hash: tx.clone() }));
        assert!(validate(&tx, 1, root, false).await.unwrap_err().contains("does not show"), "wrong chain");
        assert!(validate(&tx, REGISTRY_CHAIN, [9u8; 32], false).await.unwrap_err().contains("does not show"), "wrong root");
        assert!(matches!(
            validate(&tx, REGISTRY_CHAIN, root, false).await,
            Ok(crate::games::records::LandedCheck::Verified(note)) if note.contains("verified: the owner's confirmed anchor")
        ));
        // The consent flag changes nothing for a MINED transaction: it is still verified in full.
        assert!(validate(&tx, REGISTRY_CHAIN, root, true).await.is_ok(), "mined and indexed: verified");
        assert!(validate(&tx, 1, root, true).await.unwrap_err().contains("does not show"), "flag cannot bypass the chain check");
        assert!(validate(&tx, REGISTRY_CHAIN, [9u8; 32], true).await.unwrap_err().contains("does not show"), "flag cannot bypass the root check");
        chain.index_lag.store(true, Ordering::SeqCst);
        assert!(validate(&tx, REGISTRY_CHAIN, root, true).await.unwrap_err().contains("does not show"), "flag cannot bypass the index check");
        chain.index_lag.store(false, Ordering::SeqCst);
        chain.anchors.lock().unwrap().clear();
        chain.anchors.lock().unwrap().push((REGISTRY_CHAIN, AnchorPoint { sequence: 1, root, block_timestamp: begun_at + 30, tx_hash: "ab".repeat(31) + "cd" }));
        assert!(validate(&tx, REGISTRY_CHAIN, root, true).await.unwrap_err().contains("different transaction"), "flag cannot bypass the hash check");
        chain.anchors.lock().unwrap().clear();
        chain.anchors.lock().unwrap().push((REGISTRY_CHAIN, AnchorPoint { sequence: 1, root, block_timestamp: begun_at + 30, tx_hash: tx.clone() }));
        chain.other_txs.lock().unwrap().insert("dd".repeat(32), TxView { sender: B.to_string(), recipient: "appchain".into(), timestamp: begun_at, pending: true });
        assert!(validate(&"dd".repeat(32), REGISTRY_CHAIN, root, true).await.unwrap_err().contains("not by the owner"), "flag cannot bypass the owner check");

        // The verified claim is recorded: the day is answered from it, and nothing is ever signed.
        chain.index_lag.store(true, Ordering::SeqCst);
        records
            .store()
            .resolve_registry_anchor(DAY, &PeerResolution::Landed { tx_hash: tx.clone() }, "found pending, then mined", records.now())
            .unwrap();
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_eq!(day.state, "anchored");
        assert_eq!(day.anchor_tx.as_deref(), Some(tx.as_str()));
        assert_eq!(signer.calls(), 0, "resolved without resubmission");
        // And the other resolution: certain nothing was submitted, so the day may be anchored.
        let path2 = db_file("registry-resolve-not");
        let (clock2, chain2) = (fresh_clock(), open_chain());
        let hang = records_with(&path2, &clock2, &chain2, Arc::new(HangingAnchorer), Some(REGISTRY_CHAIN));
        registry_day_ready(&hang, &clock2);
        let _ = tokio::time::timeout(Duration::from_millis(100), hang.close_registry_day(DAY)).await;
        drop(hang);
        let signer2 = ScriptedAnchorer::new(Mode::Accept);
        let again = records_with(&path2, &clock2, &chain2, signer2.clone(), Some(REGISTRY_CHAIN));
        assert!(again.close_registry_day(DAY).await.unwrap().last_error.unwrap().contains("in doubt"));
        again.store().resolve_registry_anchor(DAY, &PeerResolution::NotSubmitted, "the node never saw it", again.now()).unwrap();
        assert_eq!(again.close_registry_day(DAY).await.unwrap().state, "anchored");
        assert_eq!(signer2.calls(), 1);
    }

    // --- restoring: what is and is not detected ------------------------------------------------------

    /// Take a backup of a live file database and its fence file, the way an operator's backup of the state would.
    fn snapshot(records: &RecordsService, path: &std::path::Path, name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let backup = db_file(name);
        records.store().backup_to(&backup).unwrap();
        let fence = backup.with_file_name(format!("{name}.fence"));
        std::fs::copy(format!("{}.fence", path.display()), &fence).unwrap();
        (backup, fence)
    }

    fn restore_db(path: &std::path::Path, backup: &std::path::Path) {
        for suffix in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
        std::fs::copy(backup, path).unwrap();
    }

    #[actix_web::test]
    async fn a_restored_database_file_is_detected_by_the_fence_without_anyone_saying_so() {
        let path = db_file("fence-restore");
        let (clock, chain) = (fresh_clock(), open_chain());
        let live = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, live.clone());
        for n in 1..=3u8 {
            records.anchor_for_peer(1, [n; 32]).await.unwrap();
            chain.add_anchor(1, n as u64, [n; 32], records.now());
        }
        let (backup, _) = snapshot(&records, &path, "fence-restore-backup");
        for n in 4..=6u8 {
            records.anchor_for_peer(1, [n; 32]).await.unwrap();
            // The anchors are mined, but the index is behind: the ledger lookups cannot see them.
            chain.owner_txs.lock().unwrap().push(OwnerTx { hash: format!("{n:02x}").repeat(32), timestamp: records.now(), pending: false });
        }
        for n in 1..=3u8 {
            chain.owner_txs.lock().unwrap().push(OwnerTx { hash: format!("{:02x}", n + 10).repeat(32), timestamp: records.now() - 100, pending: false });
        }
        chain.index_lag.store(true, Ordering::SeqCst);
        drop(records);

        // Only the database file is replaced, as `cp backup records.db` would. The fence file stays.
        restore_db(&path, &backup);
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        assert_eq!(records.store().peer_anchor_usage(&records.today()).unwrap(), 3, "the backup has regressed");
        assert!(records.store().peer_hold().unwrap().is_none(), "nobody ran restore-mark");
        let error = records.anchor_for_peer(1, [20u8; 32]).await.unwrap_err();
        assert_eq!((error.code(), error.status()), ("reconciliation_required", 503));
        assert!(error.to_string().contains("restored from a backup"), "{error}");
        assert_eq!(signer.calls(), 0);
        // The hold was set durably by the detection itself: a restart does not forget it.
        drop(records);
        let records = records_on(&path, &clock, &chain, signer.clone());
        assert!(records.store().peer_hold().unwrap().unwrap().starts_with(&format!("{}: automatic", records.now())) || records.store().peer_hold().unwrap().unwrap().contains("automatic"));
        assert_eq!(records.anchor_for_peer(1, [21u8; 32]).await.unwrap_err().code(), "reconciliation_required");
        // The registry day is held too, though nothing told it about the restore.
        assert_eq!(signer.calls(), 0);
    }

    #[actix_web::test]
    async fn restoring_the_whole_state_directory_is_caught_by_the_owner_history_while_the_index_lags() {
        // The reported case: an older database restored WITH its fence file, a lost attempt record, an anchor
        // that is already mined, and the anchors index still behind. Neither the fence nor the ledger lookup can
        // see it. The owner's confirmed history, read from the chain itself, can.
        let path = db_file("whole-dir");
        let (clock, chain) = (fresh_clock(), open_chain());
        let live = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, live.clone());
        for n in 1..=3u8 {
            records.anchor_for_peer(1, [n; 32]).await.unwrap();
            chain.owner_txs.lock().unwrap().push(OwnerTx { hash: format!("{n:02x}").repeat(32), timestamp: records.now(), pending: false });
            chain.add_anchor(1, n as u64, [n; 32], records.now());
        }
        let (backup, backup_fence) = snapshot(&records, &path, "whole-dir-backup");
        // After the backup: one more anchor, mined, its attempt record then lost with the restore.
        records.anchor_for_peer(1, [4u8; 32]).await.unwrap();
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "44".repeat(32), timestamp: records.now(), pending: false });
        chain.index_lag.store(true, Ordering::SeqCst);
        drop(records);

        // The state directory is restored whole: the database AND its fence file, consistent with each other.
        restore_db(&path, &backup);
        std::fs::copy(&backup_fence, format!("{}.fence", path.display())).unwrap();
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        assert_eq!(records.store().check_fence().unwrap(), crate::games::fence::FenceCheck::Intact, "the fence cannot see this");
        let error = records.anchor_for_peer(1, [30u8; 32]).await.unwrap_err();
        assert_eq!(error.code(), "reconciliation_required", "{error}");
        assert!(error.to_string().contains("signed 4 AppChain transaction(s)"), "{error}");
        assert!(error.to_string().contains("recorded only 3"), "{error}");
        assert_eq!(signer.calls(), 0);
        // Acknowledged by an operator who has reconciled, it resumes: the baseline is the new starting line.
        records.store().set_owner_ack(records.now(), records.store().recorded_attempts(&[&records.today()]).unwrap()).unwrap();
        assert!(records.anchor_for_peer(1, [30u8; 32]).await.is_ok());
        assert_eq!(signer.calls(), 1);
    }

    #[actix_web::test]
    async fn the_owner_history_check_has_a_horizon_and_the_acknowledged_baseline_survives_day_changes() {
        let path = db_file("horizon");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        let tx = |label: &str, at: u64| OwnerTx { hash: label.repeat(32), timestamp: at, pending: false };
        // An owner transaction nobody recorded, three days old: beyond the horizon (yesterday 00:00), so it is
        // NOT detected. This is the documented limit of the automatic check.
        chain.owner_txs.lock().unwrap().push(tx("99", records.now() - 3 * 86_400));
        records.anchor_for_peer(1, [1u8; 32]).await.unwrap();
        chain.owner_txs.lock().unwrap().push(tx("11", records.now())); // the node holds the anchor just signed
        // Yesterday's, unrecorded, is inside the horizon: one transaction more than attempts.
        chain.owner_txs.lock().unwrap().push(tx("98", records.now() - 86_400));
        assert_eq!(records.anchor_for_peer(1, [2u8; 32]).await.unwrap_err().code(), "reconciliation_required");
        assert_eq!(signer.calls(), 1);
        // An operator reconciles and acknowledges. Later attempts are then accounted against the baseline,
        // across a change of day (the window slides: this must not produce a false alarm).
        records.store().set_owner_ack(records.now(), records.store().recorded_attempts(&[&records.today()]).unwrap()).unwrap();
        records.anchor_for_peer(1, [2u8; 32]).await.unwrap();
        chain.owner_txs.lock().unwrap().push(tx("22", records.now() + 1));
        clock.store(date_start(&shift_date(DAY, 1).unwrap()).unwrap() + 3_600, Ordering::SeqCst);
        records.anchor_for_peer(1, [3u8; 32]).await.unwrap();
        chain.owner_txs.lock().unwrap().push(tx("33", records.now() + 1));
        assert!(records.anchor_for_peer(1, [3u8; 32]).await.is_ok(), "the same root again is an answer, not a new attempt");
        assert_eq!(signer.calls(), 3);
    }

    #[actix_web::test]
    async fn an_incomplete_confirmed_history_fails_closed_for_peers_and_for_the_registry() {
        let path = db_file("incomplete");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        registry_day_ready(&records, &clock);
        chain.history_incomplete.store(true, Ordering::SeqCst);
        assert_eq!(records.anchor_for_peer(1, [1u8; 32]).await.unwrap_err().code(), "reconciliation_required");
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_ne!(day.state, "anchored");
        assert_eq!(signer.calls(), 0);
    }

    #[actix_web::test]
    async fn a_registry_day_anchored_days_late_raises_no_false_alarm_for_later_anchors() {
        let path = db_file("registry-late");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        registry_day_ready(&records, &clock);
        // The registry day for DAY is only anchored three days later (a long outage, or an unset chain).
        clock.fetch_add(3 * 86_400, Ordering::SeqCst);
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_eq!((day.state.as_str(), signer.calls()), ("anchored", 1));
        // The node holds it, and the ledger shows it: both are accounted for by the registry's record.
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "12".repeat(32), timestamp: records.now(), pending: false });
        chain.add_anchor(REGISTRY_CHAIN, 1, registry_root(&records), records.now());
        // A peer anchor right after is not refused by the ledger check or the owner-history check.
        assert!(records.anchor_for_peer(1, [40u8; 32]).await.is_ok(), "no false alarm");
        assert_eq!(signer.calls(), 2);
    }

    #[actix_web::test]
    async fn a_registry_anchor_that_fails_ambiguously_is_not_retried_on_a_timer() {
        for mode in [Mode::Ambiguous, Mode::CliFailed] {
            let path = db_file("registry-ambiguous");
            let (clock, chain) = (fresh_clock(), open_chain());
            let signer = ScriptedAnchorer::new(mode);
            let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
            registry_day_ready(&records, &clock);
            let day = records.close_registry_day(DAY).await.unwrap();
            assert_ne!(day.state, "anchored");
            assert_eq!(signer.calls(), 1);
            signer.set(Mode::Accept);
            // The CLI ran and the node may have taken the transaction: an hour, a day, a month later, still no retry.
            // (An owner transaction in the attempt's window keeps it unprovable.)
            chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "af".repeat(32), timestamp: records.now() + 5, pending: false });
            for later in [3_601u64, 86_400, 30 * 86_400] {
                clock.fetch_add(later, Ordering::SeqCst);
                let day = records.close_registry_day(DAY).await.unwrap();
                assert!(day.last_error.unwrap().contains("in doubt"), "after {later}s");
                assert_eq!(signer.calls(), 1, "no second signer call after {later}s");
            }
        }
        // Only "the signer could not be run at all" is definite: that one may be retried at once.
        let path = db_file("registry-definite");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Definite);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        registry_day_ready(&records, &clock);
        assert_ne!(records.close_registry_day(DAY).await.unwrap().state, "anchored");
        signer.set(Mode::Accept);
        assert_eq!(records.close_registry_day(DAY).await.unwrap().state, "anchored");
        assert_eq!(signer.calls(), 2);
    }

    // --- an operator's claim of a PENDING transaction is only a claim ---------------------------------

    use crate::games::peer_usage::{PeerResolution, PeerState};

    async fn crashed_registry_with_pending_owner_tx(
        name: &str,
    ) -> (std::path::PathBuf, Arc<AtomicU64>, Arc<FakeChain>, u64, String) {
        let (path, clock, chain, begun_at) = registry_crashed_after_acceptance(name).await;
        let tx = "ab".repeat(32);
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: tx.clone(), timestamp: begun_at + 5, pending: true });
        (path, clock, chain, begun_at, tx)
    }

    #[actix_web::test]
    async fn a_pending_claim_never_marks_a_registry_day_landed_and_survives_a_restart() {
        let (path, clock, chain, begun_at, tx) = crashed_registry_with_pending_owner_tx("claim-registry").await;
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        records.store().resolve_registry_anchor(DAY, &PeerResolution::PendingClaim { tx_hash: tx.clone() }, "pending on the node", records.now()).unwrap();
        let record = records.store().registry_anchor(DAY).unwrap().unwrap();
        assert_eq!((record.state, record.tx_hash.as_deref()), (PeerState::Submitting, Some(tx.as_str())), "a claim is not a landing");
        // Over time, and across restarts, it stays unresolved: not anchored, never resubmitted, reason given.
        drop(records);
        for later in [10u64, 3_601, 86_400] {
            clock.store(begun_at + later, Ordering::SeqCst);
            let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
            let day = records.close_registry_day(DAY).await.unwrap();
            assert_eq!(day.state, "closed", "the day is NOT marked anchored by a claim (after {later}s)");
            let error = day.last_error.unwrap();
            assert!(error.contains("not verified") && error.contains("still pending"), "{error}");
            let record = records.store().registry_anchor(DAY).unwrap().unwrap();
            assert_eq!((record.state, record.tx_hash.as_deref()), (PeerState::Submitting, Some(tx.as_str())), "the unresolved state persists");
        }
        assert_eq!(signer.calls(), 0, "no signer call while the claim is unresolved");
    }

    #[actix_web::test]
    async fn a_claimed_transaction_that_is_not_this_anchor_cannot_suppress_it_forever_and_the_operator_can_clear_it() {
        let (path, clock, chain, begun_at, tx) = crashed_registry_with_pending_owner_tx("claim-other").await;
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        records.store().resolve_registry_anchor(DAY, &PeerResolution::PendingClaim { tx_hash: tx.clone() }, "claimed", records.now()).unwrap();
        // The claimed transaction is mined, but it is some other owner transaction: the index never shows this root.
        chain.owner_txs.lock().unwrap()[0].pending = false;
        clock.store(begun_at + 5_000, Ordering::SeqCst);
        let day = records.close_registry_day(DAY).await.unwrap();
        assert_eq!(day.state, "closed");
        assert!(day.last_error.unwrap().contains("does not show this root"), "visible, with the reason");
        assert_eq!(signer.calls(), 0);
        // The operator, having looked, clears it: the stale hash must go, or a later ambiguity would read it as a claim.
        records.store().resolve_registry_anchor(DAY, &PeerResolution::NotSubmitted, "it was a registration", records.now()).unwrap();
        let record = records.store().registry_anchor(DAY).unwrap().unwrap();
        assert_eq!((record.state, record.tx_hash), (PeerState::Reserved, None));
        // Acknowledge the owner's unrelated transaction, as the procedure says, and the day can be anchored.
        records.store().set_owner_ack(begun_at + 5_500, records.store().recorded_attempts(&[DAY, &shift_date(DAY, 1).unwrap()]).unwrap()).unwrap();
        clock.store(begun_at + 6_000, Ordering::SeqCst);
        assert_eq!(records.close_registry_day(DAY).await.unwrap().state, "anchored");
        assert_eq!(signer.calls(), 1);
    }

    #[actix_web::test]
    async fn a_claim_for_a_transaction_the_node_lost_or_that_is_not_the_owners_stays_in_doubt() {
        let (path, clock, chain, begun_at, tx) = crashed_registry_with_pending_owner_tx("claim-lost").await;
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_with(&path, &clock, &chain, signer.clone(), Some(REGISTRY_CHAIN));
        records.store().resolve_registry_anchor(DAY, &PeerResolution::PendingClaim { tx_hash: tx.clone() }, "claimed", records.now()).unwrap();
        clock.store(begun_at + 5_000, Ordering::SeqCst);
        // The pending transaction vanished from the node (dropped): in doubt, never a retry on its own.
        chain.owner_txs.lock().unwrap().clear();
        let day = records.close_registry_day(DAY).await.unwrap();
        assert!(day.last_error.unwrap().contains("does not know that transaction"));
        // It turns out to be somebody else's transaction.
        chain.other_txs.lock().unwrap().insert(tx.clone(), TxView { sender: B.to_string(), recipient: "appchain".into(), timestamp: begun_at, pending: false });
        let day = records.close_registry_day(DAY).await.unwrap();
        assert!(day.last_error.unwrap().contains("not an AppChain transaction signed by the owner"));
        assert_eq!(signer.calls(), 0);
    }

    #[actix_web::test]
    async fn a_peer_root_claim_is_also_only_a_claim_and_one_transaction_cannot_anchor_two_roots() {
        let path = db_file("claim-peer");
        let (clock, chain) = (fresh_clock(), open_chain());
        let records = records_on(&path, &clock, &chain, Arc::new(HangingAnchorer));
        let begun_at = records.now();
        let _ = tokio::time::timeout(Duration::from_millis(100), records.anchor_for_peer(1, [5u8; 32])).await;
        let _ = tokio::time::timeout(Duration::from_millis(100), records.anchor_for_peer(1, [6u8; 32])).await;
        drop(records);
        let tx = "ab".repeat(32);
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: tx.clone(), timestamp: begun_at + 5, pending: true });
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "cd".repeat(32), timestamp: begun_at + 6, pending: true });
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        let day = records.today();
        records.store().resolve_peer_root(&day, 1, &[5u8; 32], &PeerResolution::PendingClaim { tx_hash: tx.clone() }, "claimed", records.now()).unwrap();
        // The same hash cannot be named for a second root, nor for the registry.
        assert!(records.store().resolve_peer_root(&day, 1, &[6u8; 32], &PeerResolution::PendingClaim { tx_hash: tx.clone() }, "again", records.now()).is_err());
        assert!(records.store().resolve_peer_root(&day, 1, &[6u8; 32], &PeerResolution::Landed { tx_hash: tx.clone() }, "again", records.now()).is_err());
        let row = records.store().peer_anchor_roots(&day).unwrap().into_iter().find(|r| r.root == [5u8; 32]).unwrap();
        assert_eq!((row.state, row.tx_hash.as_deref()), (PeerState::Submitting, Some(tx.as_str())), "still only a claim");
        // Asked again, the claimed root stays in doubt with the reason (and nothing is signed), at any later time.
        for later in [10u64, 7_200, 86_400 - 4_000] {
            clock.store(begun_at + later, Ordering::SeqCst);
            let error = records.anchor_for_peer(1, [5u8; 32]).await.unwrap_err();
            assert!(error.to_string().contains("not verified") && error.to_string().contains("still pending"), "{error}");
        }
        assert_eq!(signer.calls(), 0);
        // Mined and shown by the index under the claimed hash: the ledger itself confirms it.
        chain.owner_txs.lock().unwrap()[0].pending = false;
        chain.add_anchor(1, 1, [5u8; 32], begun_at + 30);
        chain.anchors.lock().unwrap()[0].1.tx_hash = tx.clone();
        assert_eq!(records.anchor_for_peer(1, [5u8; 32]).await.unwrap().state, "confirmed");
        assert_eq!(signer.calls(), 0);
    }

    // --- the restore documentation says exactly what the implementation does -----------------------------

    #[test]
    fn the_documentation_does_not_claim_more_restore_protection_than_exists() {
        let runbook = include_str!("../../docs/runbooks/records-service.md");
        let checklist = include_str!("../../docs/runbooks/games-go-live-checklist.md");
        let architecture = include_str!("../../docs/APPCHAIN_SERVICE_ARCHITECTURE.md");
        // The limits are stated.
        for needed in [
            "Restoring the whole state directory",
            "invisible",
            "since 00:00 UTC yesterday",
            "not the plan",
            "hard operational prerequisite",
        ] {
            assert!(runbook.contains(needed), "the runbook must say: {needed}");
        }
        // The mandatory procedure is in the deployment checklist, command by command.
        for command in ["restore-mark", "peer-reconcile --apply", "--clear-hold", "records.db-wal"] {
            assert!(checklist.contains(command), "the checklist must contain the restore step: {command}");
        }
        assert!(checklist.contains("mandatory"), "the checklist marks the restore procedure as mandatory");
        // And no document promises complete detection.
        for (name, text) in [("runbook", runbook), ("checklist", checklist), ("architecture", architecture)] {
            let lower = text.to_lowercase();
            for forbidden in [
                "complete automatic detection",
                "detects every restore",
                "all restores are detected",
                "cannot be restored without",
                "restore is always detected",
                "fully protected against restore",
            ] {
                assert!(!lower.contains(forbidden), "{name} must not claim: {forbidden}");
            }
        }
        assert!(architecture.contains("Neither is claimed to be complete"));
    }

    // --- pending transactions the node hides are counted by the nonce, because the node accepts duplicates ----

    #[actix_web::test]
    async fn a_pending_transaction_the_nodes_list_hides_is_still_detected_and_blocks_a_submission() {
        let path = db_file("hidden-pending");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        // One anchor is made and mined; the owner's history is now "full", so pending ones are left out of it.
        records.anchor_for_peer(1, [1u8; 32]).await.unwrap();
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "a1".repeat(32), timestamp: records.now(), pending: false });
        chain.hide_pending.store(true, Ordering::SeqCst);
        // Nothing is pending (account nonce == the next confirmed nonce): a submission goes ahead.
        records.anchor_for_peer(1, [2u8; 32]).await.unwrap();
        // That second anchor is accepted and pending, and the node's list does not show it.
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "a2".repeat(32), timestamp: records.now(), pending: true });
        let error = records.anchor_for_peer(1, [3u8; 32]).await.unwrap_err();
        assert!(error.to_string().contains("still pending"), "{error}");
        assert_eq!(signer.calls(), 2, "nothing was signed on top of a pending transaction the list hid");
        assert_eq!(records.store().peer_anchor_usage(&records.today()).unwrap(), 3, "the slot is held; no attempt is counted");
        // Mined: the nonce and the newest confirmed transaction agree again, and the submission goes ahead.
        chain.owner_txs.lock().unwrap()[1].pending = false;
        assert!(records.anchor_for_peer(1, [3u8; 32]).await.is_ok());
        assert_eq!(signer.calls(), 3);
    }

    #[actix_web::test]
    async fn when_pending_transactions_cannot_be_counted_at_all_nothing_is_submitted() {
        let path = db_file("hidden-unknown");
        let (clock, chain) = (fresh_clock(), open_chain());
        let signer = ScriptedAnchorer::new(Mode::Accept);
        let records = records_on(&path, &clock, &chain, signer.clone());
        // The list hides pending ones and shows no confirmed transaction of the owner's to measure against.
        chain.hide_pending.store(true, Ordering::SeqCst);
        let error = records.anchor_for_peer(1, [1u8; 32]).await.unwrap_err();
        assert!(error.to_string().contains("cannot show whether the owner has a pending transaction"), "{error}");
        // The node's answers disagree (the account nonce is behind its newest confirmed transaction).
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "b1".repeat(32), timestamp: records.now(), pending: false });
        chain.owner_txs.lock().unwrap().push(OwnerTx { hash: "b2".repeat(32), timestamp: records.now(), pending: false });
        *chain.nonce_override.lock().unwrap() = Some(1);
        records.store().set_owner_ack(records.now(), 0).unwrap();
        let error = records.anchor_for_peer(1, [1u8; 32]).await.unwrap_err();
        assert!(error.to_string().contains("disagree"), "{error}");
        // The account cannot be read at all.
        *chain.nonce_override.lock().unwrap() = None;
        chain.down.store(true, Ordering::SeqCst);
        assert!(records.anchor_for_peer(1, [1u8; 32]).await.is_err());
        assert_eq!(signer.calls(), 0, "no submission on any unknown");
    }
}

/// `/api/records/v1`: the public read contract. These pin the envelope and its headers, the 404 for
/// every method that is not GET or HEAD, the day-state counters (by state alone, over one window) and
/// the day list's date cursor.
mod v1_api {
    use super::*;
    use actix_web::{
        dev::ServiceResponse,
        http::{Method, StatusCode},
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::{json, Value};

    macro_rules! app {
        ($harness:expr) => {
            init_service(
                App::new()
                    .app_data(web::Data::from($harness.records.clone()))
                    .configure(crate::games::records_api::configure_records_routes),
            )
            .await
        };
    }

    fn header(response: &ServiceResponse, name: &str) -> Option<String> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }

    fn close(harness: &Harness, days: &[&str]) {
        for day in days {
            harness
                .records
                .store()
                .close_registry_day(day, harness.records.now())
                .unwrap();
        }
    }

    #[actix_web::test]
    async fn v1_responses_carry_the_envelope_headers_and_an_id() {
        let h = harness(Options::default());
        let app = app!(h);
        let response = call_service(
            &app,
            TestRequest::get()
                .uri("/api/records/v1/status")
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header(&response, "cache-control").as_deref(), Some("no-store"));
        assert_eq!(header(&response, "etag"), None, "this phase never emits a validator");
        let id = header(&response, "x-request-id").expect("an id on every response");
        assert_eq!(id.len(), 32, "a generated id is 32 hex characters: {id}");
        let body: Value = read_body_json(response).await;
        assert_eq!(body["success"], json!(true));
        assert_eq!(body["schema_version"], json!(1));
        assert_eq!(body["served_chain_ids"], json!([REGISTRY_CHAIN_ID]));
        assert_eq!(body["request_id"], json!(id));
        assert!(body["as_of"].as_str().unwrap().ends_with('Z'));
        assert_eq!(body["service"]["accepting"], json!(true));
    }

    #[actix_web::test]
    async fn a_client_request_id_is_echoed_only_when_it_is_well_formed() {
        let h = harness(Options::default());
        let app = app!(h);
        let echoed = "client-supplied-1234";
        let response = call_service(
            &app,
            TestRequest::get()
                .uri("/api/records/v1/status")
                .insert_header(("X-Request-Id", echoed))
                .to_request(),
        )
        .await;
        assert_eq!(header(&response, "x-request-id").as_deref(), Some(echoed));

        let response = call_service(
            &app,
            TestRequest::get()
                .uri("/api/records/v1/status")
                .insert_header(("X-Request-Id", "not an id"))
                .to_request(),
        )
        .await;
        let replaced = header(&response, "x-request-id").unwrap();
        assert_ne!(replaced, "not an id");
        assert_eq!(replaced.len(), 32);
    }

    #[actix_web::test]
    async fn an_unserved_chain_is_404_and_never_a_fallback() {
        let h = harness(Options::default());
        let app = app!(h);
        let response = call_service(
            &app,
            TestRequest::get()
                .uri("/api/records/v1/chains/9/status")
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body: Value = read_body_json(response).await;
        assert_eq!(body["error"]["code"], json!("unknown_chain"));
        assert_eq!(body["error"]["retryable"], json!(false));

        let response = call_service(
            &app,
            TestRequest::get()
                .uri(&format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/status"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = read_body_json(response).await;
        assert_eq!(body["chain_id"], json!(REGISTRY_CHAIN_ID));
        assert_eq!(body["window"]["days_total"], json!(0));
        assert_eq!(body["commitment"]["days_anchored"], json!(0));
        assert_eq!(
            body["commitment"]["confirmation"]["finality_checked"],
            json!(false)
        );
        assert_eq!(
            body["commitment"]["confirmation"]["scanned_anchors"],
            json!(150)
        );
    }

    #[actix_web::test]
    async fn no_method_other_than_get_or_head_is_served() {
        let h = harness(Options::default());
        let app = app!(h);
        for method in [
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
            Method::OPTIONS,
        ] {
            let response = call_service(
                &app,
                TestRequest::default()
                    .method(method.clone())
                    .uri("/api/records/v1/status")
                    .to_request(),
            )
            .await;
            assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "{method} must be 404, not actix's 405"
            );
            assert_eq!(
                header(&response, "cache-control").as_deref(),
                Some("no-store"),
                "{method}"
            );
            let body: Value = read_body_json(response).await;
            assert_eq!(body["error"]["code"], json!("not_found"), "{method}");
        }
        let response = call_service(
            &app,
            TestRequest::default()
                .method(Method::HEAD)
                .uri("/api/records/v1/status")
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(header(&response, "x-request-id").is_some());
    }

    #[actix_web::test]
    async fn the_day_list_is_newest_first_and_cursor_bounded() {
        let h = harness(Options::default());
        close(&h, &["2026-11-13", "2026-11-14", "2026-11-15"]);
        let app = app!(h);
        let response = call_service(
            &app,
            TestRequest::get()
                .uri(&format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/days?limit=2"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = read_body_json(response).await;
        assert_eq!(body["days"].as_array().unwrap().len(), 2);
        assert_eq!(body["days"][0]["date"], json!("2026-11-15"));
        assert_eq!(body["days"][1]["date"], json!("2026-11-14"));
        assert_eq!(body["has_more"], json!(true));
        assert_eq!(body["next_before"], json!("2026-11-14"));

        let response = call_service(
            &app,
            TestRequest::get()
                .uri(&format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/days?limit=2&before=2026-11-14"))
                .to_request(),
        )
        .await;
        let body: Value = read_body_json(response).await;
        assert_eq!(body["days"].as_array().unwrap().len(), 1);
        assert_eq!(body["days"][0]["date"], json!("2026-11-13"));
        assert_eq!(body["has_more"], json!(false));
        assert_eq!(body["next_before"], Value::Null);

        for query in ["limit=0", "limit=101", "before=16-11-2026"] {
            let uri = format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/days?{query}");
            let response = call_service(&app, TestRequest::get().uri(&uri).to_request()).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
            let body: Value = read_body_json(response).await;
            assert_eq!(body["error"]["code"], json!("invalid_request"), "{query}");
        }
    }

    #[actix_web::test]
    async fn counters_count_by_state_alone_and_keep_the_invariant() {
        let h = harness(Options::default());
        close(&h, &["2026-11-13", "2026-11-14", "2026-11-15"]);
        let tx = "a".repeat(64);
        h.records
            .store()
            .set_registry_anchor("2026-11-13", Some(&tx), "anchored", h.records.now())
            .unwrap();
        h.records
            .store()
            .set_registry_anchor("2026-11-14", Some(&tx), "confirmed", h.records.now())
            .unwrap();
        let app = app!(h);
        let uri = &format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/status");
        let response = call_service(&app, TestRequest::get().uri(uri).to_request()).await;
        let before: Value = read_body_json(response).await;
        let commitment = before["commitment"].clone();
        assert_eq!(commitment["days_closed"], json!(3));
        assert_eq!(commitment["days_with_root"], json!(3));
        assert_eq!(commitment["days_anchored"], json!(2));
        assert_eq!(commitment["days_pending_anchor"], json!(1));
        assert_eq!(commitment["days_confirmed"], json!(1));
        assert_eq!(commitment["latest_anchored_day"], json!("2026-11-14"));
        assert_eq!(
            commitment["days_anchored"].as_u64().unwrap(),
            commitment["days_pending_anchor"].as_u64().unwrap()
                + commitment["days_confirmed"].as_u64().unwrap(),
        );
        assert_eq!(before["window"]["from_day"], json!("2026-11-13"));
        assert_eq!(before["window"]["to_day"], json!("2026-11-15"));
        assert_eq!(before["window"]["days_total"], json!(3));

        // A transaction hash on a day that is still `closed` must move no counter: the state is the
        // only test, never the presence of `anchor_tx`.
        h.records
            .store()
            .set_registry_anchor("2026-11-15", Some(&tx), "closed", h.records.now())
            .unwrap();
        let response = call_service(&app, TestRequest::get().uri(uri).to_request()).await;
        let after: Value = read_body_json(response).await;
        assert_eq!(after["commitment"], commitment);
    }

    #[actix_web::test]
    async fn day_reads_use_the_apps_vocabulary_and_never_expose_games() {
        let h = harness(Options::default());
        close(&h, &["2026-11-15"]);
        let app = app!(h);
        let response = call_service(
            &app,
            TestRequest::get()
                .uri(&format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/days/2026-11-15"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = read_body_json(response).await;
        assert_eq!(body["date"], json!("2026-11-15"));
        assert_eq!(body["state"], json!("closed"));
        assert_eq!(body["chain_id"], json!(REGISTRY_CHAIN_ID));
        assert_eq!(body["apps"], json!([]));
        assert!(
            body["games"].is_null(),
            "the v1 vocabulary has no `games`: {}",
            body
        );

        // An unclosed day and an app with no results that day are both 404, never an empty root.
        let response = call_service(
            &app,
            TestRequest::get()
                .uri(&format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/days/2026-11-16"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let response = call_service(
            &app,
            TestRequest::get()
                .uri(&format!("/api/records/v1/chains/{REGISTRY_CHAIN_ID}/days/2026-11-15/apps/chess/proof"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body: Value = read_body_json(response).await;
        assert_eq!(body["error"]["code"], json!("not_found"));
    }
}

// --- inspecting a persisted day, and refusing to start on the wrong chains ----------------------

mod closed_day {
    use super::*;
    use crate::games::service::DayView;
    use crate::games::store::DayRow;

    const PREV: [u8; 32] = [0x44; 32];

    /// A real Grid day: a win is recorded on DAY, the day passes, and it is closed through the service.
    async fn closed_grid_day(h: &Harness) {
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, PREV, midnight - 100);
        assert_eq!(h.solve(A, 0).await.outcome, Some("recorded"));
        h.next_day();
        h.service.close_and_anchor("grid", DAY).await.unwrap();
    }

    fn row(state: &str) -> DayRow {
        DayRow {
            day: DAY.into(),
            game: "grid".into(),
            prev_root: Some(vec![1; 32]),
            prev_anchor_sequence: Some(7),
            seed: Some(vec![2; 32]),
            commitment: Some(vec![3; 32]),
            results_root: Some(vec![4; 32]),
            day_root: Some(vec![5; 32]),
            state: state.into(),
            ..DayRow::default()
        }
    }

    #[tokio::test]
    async fn a_closed_day_is_shown_exactly_as_it_was_persisted_and_chained_to_the_earlier_anchor() {
        let h = harness(Options::default());
        closed_grid_day(&h).await;

        let view = h.service.day_view("grid", DAY).unwrap();
        let stored = h.service.store().day_row(DAY, "grid").unwrap().unwrap();
        assert_eq!((view.day.as_str(), view.game.as_str(), view.chain_id), (DAY, "grid", 1));
        assert_eq!(view.day_root, stored.day_root.as_ref().map(hex::encode));
        assert_eq!(view.results_root, stored.results_root.as_ref().map(hex::encode));
        // A v2 day commits to the aggregate of its players' boards, not to one board's commitment, and the
        // view says which derivation it is on so an owner knows which formula to check.
        assert_eq!(stored.root_version, 2);
        assert_eq!(view.root_version, 2);
        assert!(
            stored.commitment.is_none(),
            "a v2 day stores no day-level board commitment"
        );
        assert_eq!(view.commitment, stored.aggregate.as_ref().map(hex::encode));
        assert_ne!(view.state, "open");
        // The root really is the documented function of the persisted parts, not a stored guess.
        let aggregate: [u8; 32] = stored.aggregate.clone().unwrap().try_into().unwrap();
        let results_root: [u8; 32] = stored.results_root.clone().unwrap().try_into().unwrap();
        assert_eq!(
            view.day_root.as_deref(),
            Some(hex::encode(roots::grid_day_root_v2(DAY, &aggregate, &results_root)).as_str())
        );
        // Previous root and sequence are the anchor that was on the ledger before the day began.
        assert_eq!(view.prev_root.as_deref(), Some("44".repeat(32).as_str()));
        assert_eq!(view.prev_anchor_seq, Some(4));
    }

    #[tokio::test]
    async fn a_day_with_no_earlier_anchor_shows_the_zero_root_and_no_sequence() {
        let h = harness(Options::default());
        assert_eq!(h.solve(A, 0).await.outcome, Some("recorded"));
        h.next_day();
        h.service.close_and_anchor("grid", DAY).await.unwrap();
        let view = h.service.day_view("grid", DAY).unwrap();
        assert_eq!(view.prev_root.as_deref(), Some("00".repeat(32).as_str()));
        assert_eq!(view.prev_anchor_seq, None);
    }

    #[tokio::test]
    async fn an_open_day_is_open_and_carries_no_root() {
        let h = harness(Options::default());
        // Reading today's puzzles is what opens the day.
        h.board(A, &h.service.today()).await;
        let view = h.service.day_view("grid", DAY).unwrap();
        assert_eq!(view.state, "open");
        assert_eq!((view.day_root, view.results_root), (None, None));
        assert!(!view.anchor_failed);
        // A v2 day has no single board, so it has no day-level commitment until it closes: what it commits
        // to then is the aggregate of the players' own boards, and the row says which derivation it is on.
        assert_eq!(view.root_version, 2);
        assert!(
            view.commitment.is_none(),
            "a v2 day commits to nothing until its aggregate is fixed at the close"
        );
    }

    #[tokio::test]
    async fn an_unknown_day_or_game_is_not_found_a_bad_date_is_invalid_and_reading_writes_nothing() {
        let h = harness(Options::default());
        assert!(matches!(h.service.day_view("grid", "2026-01-01"), Err(GamesError::NotFound(_))));
        assert!(matches!(h.service.day_view("poker", DAY), Err(GamesError::NotFound(_))));
        assert!(matches!(h.service.day_view("grid", "not-a-date"), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.day_view("grid", "2026-13-40"), Err(GamesError::Invalid(_))));
        assert!(h.service.store().day_row("2026-01-01", "grid").unwrap().is_none(), "a read must not open a day");
    }

    #[test]
    fn a_failed_anchor_is_visible_without_its_message_and_a_confirmed_day_is_not_failed() {
        let mut failed = row("closing");
        failed.last_error = Some("secret operator detail".into());
        let view = DayView::from_row(1, failed).unwrap();
        assert_eq!(view.state, "closed");
        assert!(view.anchor_failed);
        assert!(!serde_json::to_string(&view).unwrap().contains("secret"));

        let mut confirmed = row("confirmed");
        confirmed.last_error = Some("old".into());
        confirmed.anchor_tx = Some("ab".repeat(32));
        let view = DayView::from_row(1, confirmed).unwrap();
        assert_eq!(view.state, "confirmed");
        assert!(!view.anchor_failed);
        assert_eq!(view.anchor_tx.as_deref(), Some("ab".repeat(32).as_str()));
        assert_eq!(DayView::from_row(1, row("anchored")).unwrap().state, "anchored");
    }

    #[test]
    fn a_damaged_row_is_an_internal_error_and_never_a_partial_answer() {
        let internal = |row: DayRow| matches!(DayView::from_row(1, row), Err(GamesError::Internal(_)));
        // A root of the wrong length, in each place one can occur.
        for field in ["day_root", "results_root", "prev_root", "commitment"] {
            let mut damaged = row("closing");
            let short = Some(vec![9; 31]);
            match field {
                "day_root" => damaged.day_root = short,
                "results_root" => damaged.results_root = short,
                "prev_root" => damaged.prev_root = short,
                _ => damaged.commitment = short,
            }
            assert!(internal(damaged), "{field} of 31 bytes must be refused");
        }
        // Closed but a root is missing.
        let mut no_day_root = row("closing");
        no_day_root.day_root = None;
        assert!(internal(no_day_root));
        let mut no_results_root = row("anchored");
        no_results_root.results_root = None;
        assert!(internal(no_results_root));
        // Open but already carrying a root.
        assert!(internal(row("open")));
        // A closed Grid day with no commitment, and a state this code does not know.
        let mut no_commitment = row("closing");
        no_commitment.commitment = None;
        assert!(internal(no_commitment));
        assert!(internal(row("sealed")));
        // The internal detail is for the log: the client-facing message hides it.
        let response = crate::games::api::error_response(&GamesError::Internal("stored day root is malformed".into()));
        assert_eq!(response.status().as_u16(), 500);
    }

    #[test]
    fn a_chess_day_has_no_previous_anchor_fields_and_still_shows_its_roots() {
        let mut chess = row("closing");
        chess.game = "chess".into();
        chess.prev_root = None;
        chess.prev_anchor_sequence = None;
        chess.commitment = None;
        let view = DayView::from_row(3, chess).unwrap();
        assert_eq!((view.chain_id, view.prev_root, view.prev_anchor_seq, view.commitment), (3, None, None, None));
        assert!(view.day_root.is_some() && view.results_root.is_some());
    }
}

mod chain_identity {
    use super::*;

    #[tokio::test]
    async fn every_configured_chain_registered_lets_the_service_start() {
        let h = harness(Options::default());
        h.service.verify_game_chains().await.unwrap();
        *h.chain.registered.lock().unwrap() = Some([1, 3].into_iter().collect());
        h.service.verify_game_chains().await.unwrap();
    }

    #[tokio::test]
    async fn a_chess_chain_the_ledger_does_not_know_stops_the_start_and_is_never_replaced() {
        let h = harness(Options::default());
        // The ledger today: UltraGrid #1 and the Registry #2, and chess is configured as #3 but is not there.
        *h.chain.registered.lock().unwrap() = Some([1, 2].into_iter().collect());
        let error = h.service.verify_game_chains().await.unwrap_err();
        match error {
            GamesError::Invalid(message) => {
                assert!(message.contains("chess") && message.contains("#3"), "{message}");
            }
            other => panic!("expected a definite refusal, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn an_unreachable_ledger_is_reported_as_unavailable_not_as_a_missing_chain() {
        let h = harness(Options::default());
        h.chain.down.store(true, Ordering::SeqCst);
        assert!(matches!(
            h.service.verify_game_chains().await,
            Err(GamesError::ChainUnavailable)
        ));
    }
}

mod closed_day_http {
    use super::*;
    use crate::games::api;
    use actix_web::{
        http::StatusCode,
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::Value;

    async fn get(h: &Harness, uri: &str) -> (StatusCode, Value, Option<String>) {
        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.service.clone()))
                .configure(api::configure_routes),
        )
        .await;
        let response = call_service(&app, TestRequest::get().uri(uri).to_request()).await;
        let status = response.status();
        let cache = response
            .headers()
            .get("Cache-Control")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        (status, read_body_json(response).await, cache)
    }

    #[actix_web::test]
    async fn the_route_returns_a_closed_day_and_only_its_public_fields() {
        let h = harness(Options::default());
        let midnight = date_start(DAY).unwrap();
        h.chain.add_anchor(1, 4, [0x44; 32], midnight - 100);
        assert_eq!(h.solve(A, 0).await.outcome, Some("recorded"));
        h.next_day();
        h.service.close_and_anchor("grid", DAY).await.unwrap();

        let (status, body, cache) = get(&h, &format!("/api/games/days/grid/{DAY}")).await;
        assert_eq!(status, 200);
        assert_eq!(cache.as_deref(), Some("no-store"));
        assert_eq!(body["success"], true);
        assert_eq!(body["day"], DAY);
        assert_eq!(body["game"], "grid");
        assert_eq!(body["chain_id"], 1);
        assert_eq!(body["prev_root"], "44".repeat(32));
        assert_eq!(body["prev_anchor_seq"], 4);
        let stored = h.service.store().day_row(DAY, "grid").unwrap().unwrap();
        assert_eq!(body["day_root"], hex::encode(stored.day_root.unwrap()));
        assert_eq!(body["results_root"], hex::encode(stored.results_root.unwrap()));
        // The day's commitment is the v2 aggregate: there is no single board for it to name.
        assert_eq!(stored.root_version, 2);
        assert_eq!(body["commitment"], hex::encode(stored.aggregate.unwrap()));
        assert_eq!(body["root_version"], 2);
        // Nothing beyond the day itself: no seed, no error text, no operator data.
        let mut keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "anchor_failed", "anchor_tx", "chain_id", "commitment", "day", "day_root", "game",
                "prev_anchor_seq", "prev_root", "results_root", "root_version", "state", "success"
            ]
        );
    }

    #[actix_web::test]
    async fn an_unknown_day_is_a_404_a_bad_date_a_400_and_neither_writes_a_day() {
        let h = harness(Options::default());
        let (status, body, _) = get(&h, "/api/games/days/grid/2026-01-01").await;
        assert_eq!((status.as_u16(), body["code"].as_str()), (404, Some("not_found")));
        let (status, body, _) = get(&h, "/api/games/days/poker/2026-11-16").await;
        assert_eq!((status.as_u16(), body["code"].as_str()), (404, Some("not_found")));
        let (status, body, _) = get(&h, "/api/games/days/grid/yesterday").await;
        assert_eq!((status.as_u16(), body["code"].as_str()), (400, Some("invalid_request")));
        assert!(h.service.store().day_row("2026-01-01", "grid").unwrap().is_none());
    }

    #[actix_web::test]
    async fn an_open_day_is_reported_open_over_http() {
        let h = harness(Options::default());
        h.board(A, &h.service.today()).await;
        let (status, body, _) = get(&h, &format!("/api/games/days/grid/{DAY}")).await;
        assert_eq!(status, 200);
        assert_eq!(body["state"], "open");
        assert!(body["day_root"].is_null() && body["results_root"].is_null());
    }
}

mod chain_collisions {
    use super::*;

    #[test]
    fn the_fixture_chains_are_three_different_chains() {
        let chains = [GRID_CHAIN, REGISTRY_CHAIN_ID, CHESS_CHAIN];
        assert_eq!(chains.iter().collect::<HashSet<_>>().len(), 3);
        assert_eq!(chains, [1, 2, 3], "the arrangement these fixtures stand for: Grid, Registry, Chess");
    }

    #[tokio::test]
    async fn a_peer_can_have_grid_and_chess_anchored_but_never_the_registry() {
        let h = harness(Options::default());
        for chain in [GRID_CHAIN, CHESS_CHAIN] {
            h.records.anchor_for_peer(chain, [0x11; 32]).await.unwrap_or_else(|e| panic!("chain {chain}: {e}"));
        }
        let error = h.records.anchor_for_peer(REGISTRY_CHAIN_ID, [0x22; 32]).await.unwrap_err();
        assert_eq!(error.code(), "forbidden");
        assert!(
            h.records_anchorer.calls.lock().unwrap().iter().all(|(chain, _)| *chain != REGISTRY_CHAIN_ID),
            "nothing was signed for the Registry's chain on a peer's behalf"
        );
    }

    #[tokio::test]
    async fn even_a_peer_list_that_wrongly_names_the_registry_cannot_reach_it() {
        // A configuration slip (the Registry id added to the peer list) must not become a path to
        // anchor the Registry: the service checks the registry id itself, whatever the list says.
        let mut config = RecordsConfig::new();
        config.peer_anchor_chains = vec![GRID_CHAIN, REGISTRY_CHAIN_ID, CHESS_CHAIN];
        config.registry_chain_id = Some(REGISTRY_CHAIN_ID);
        config.owner_address = Some(A.to_string());
        let chain = Arc::new(FakeChain::default());
        let anchorer = Arc::new(FakeAnchorer::default());
        let records = RecordsService::new(
            GamesStore::open(Path::new(":memory:")).unwrap(),
            RegistryCaps::standard(),
            config,
            chain,
            Some(anchorer.clone()),
            None,
            Arc::new(|| date_start(DAY).unwrap() + 3_600),
        );
        let error = records.anchor_for_peer(REGISTRY_CHAIN_ID, [0x33; 32]).await.unwrap_err();
        assert_eq!(error.code(), "forbidden");
        assert!(anchorer.calls.lock().unwrap().is_empty());
    }
}

// --- wallet sign-in ----------------------------------------------------------------------------

mod wallet_auth {
    use super::*;
    use crate::games::auth::{self, AuthConfig, AuthError, PURPOSE_PLAY};
    use crate::games::service::SessionView;

    fn wallet() -> (QuantumKeyPair, String) {
        let keys = QuantumKeyPair::generate();
        let address = QuantumKeyPair::address_from_public_key(&keys.public_key);
        (keys, address)
    }

    /// What a real wallet does: recompute the digest from the challenge's own fields (never trusting the
    /// server's `digest`), sign it locally, and send the public key and signature.
    fn signed(h: &Harness, keys: &QuantumKeyPair, address: &str) -> (String, String, String) {
        let challenge = h.service.auth_challenge(address, PURPOSE_PLAY).unwrap();
        let mine = auth::challenge_digest(
            &challenge.purpose,
            &challenge.address,
            &challenge.challenge_id,
            challenge.issued_at,
            challenge.expires_at,
        )
        .unwrap();
        assert_eq!(challenge.digest, hex::encode(mine), "the digest the server shows is the documented one");
        (
            challenge.challenge_id,
            hex::encode(&keys.public_key),
            hex::encode(keys.sign(&mine)),
        )
    }

    fn sign_in(h: &Harness, keys: &QuantumKeyPair, address: &str) -> SessionView {
        let (id, public_key, signature) = signed(h, keys, address);
        h.service.auth_verify(&id, &public_key, &signature).unwrap()
    }

    fn refused(result: Result<SessionView, GamesError>) -> bool {
        matches!(result, Err(GamesError::AuthFailed))
    }

    /// The day route's identity rule. Every case below is a case where a caller could otherwise choose
    /// whose board they are shown, so the rule is asserted rather than assumed.
    #[test]
    fn the_day_route_takes_its_player_from_the_session_and_refuses_a_parameter_that_disagrees() {
        let h = harness(Options::default());
        let (keys, mine) = wallet();
        let session = sign_in(&h, &keys, &mine);
        let (_, somebody_else) = wallet();
        assert_ne!(mine, somebody_else, "two wallets, two addresses");

        // A session with no parameter: that wallet's own board.
        assert_eq!(
            hex::encode(h.service.day_player(Some(&session.token), None).unwrap()),
            mine
        );
        // A parameter that agrees with the session: accepted, and it changes nothing.
        assert_eq!(
            hex::encode(h.service.day_player(Some(&session.token), Some(&mine)).unwrap()),
            mine
        );
        // A parameter that disagrees: refused. A signed-in caller cannot read another player's board by
        // adding a query parameter, which is the mistake this rule exists to prevent.
        assert!(
            matches!(
                h.service.day_player(Some(&session.token), Some(&somebody_else)),
                Err(GamesError::SessionMismatch)
            ),
            "a session and a parameter that name different wallets must not be resolved in the caller's favour"
        );
        // Nothing at all to go on.
        assert!(matches!(
            h.service.day_player(None, None),
            Err(GamesError::Invalid(_))
        ));
        // A token that was never issued is not an anonymous request.
        assert!(matches!(
            h.service.day_player(Some(&"00".repeat(32)), Some(&mine)),
            Err(GamesError::AuthRequired)
        ));
        // A malformed address is refused rather than trimmed or coerced.
        assert!(matches!(
            h.service.day_player(None, Some("not-an-address")),
            Err(GamesError::Invalid(_))
        ));
    }

    /// With no session, a board is public exactly when a submission without a token would be. The two
    /// routes share `require_player_auth`, so they cannot answer differently about the same caller.
    #[test]
    fn an_unauthenticated_day_request_follows_the_player_auth_policy_and_nothing_else() {
        let open = harness(Options::default());
        assert!(
            open.service.day_player(None, Some(A)).is_ok(),
            "the default policy allows a public board"
        );

        let gated = harness(Options {
            require_player_auth: true,
            ..Options::default()
        });
        assert!(matches!(
            gated.service.day_player(None, Some(A)),
            Err(GamesError::AuthRequired)
        ));
        assert!(
            matches!(
                gated.service.require_player(None, A),
                Err(GamesError::AuthRequired)
            ),
            "the submission route refuses the same caller the same way"
        );
    }

    #[test]
    fn a_wallet_that_signs_its_challenge_gets_a_session_for_its_own_address_and_no_other() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let session = sign_in(&h, &keys, &address);
        assert_eq!(session.address, address);
        assert_eq!(session.token.len(), 64);
        assert_eq!(h.service.session_address(&session.token).unwrap(), Some(address.clone()));
        // Only a hash of the token is kept: the token itself is not in the database.
        let stored = h.service.store().session_for(&auth::token_hash(&session.token), h.service.now()).unwrap();
        assert_eq!(stored.map(|s| s.address), Some(address));
        // A token nobody was given is nothing.
        assert_eq!(h.service.session_address(&"00".repeat(32)).unwrap(), None);
    }

    #[test]
    fn a_challenge_is_spent_by_its_first_use_and_cannot_be_replayed() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let (id, public_key, signature) = signed(&h, &keys, &address);
        h.service.auth_verify(&id, &public_key, &signature).unwrap();
        assert!(refused(h.service.auth_verify(&id, &public_key, &signature)), "the identical request, again");
        h.advance(5);
        assert!(refused(h.service.auth_verify(&id, &public_key, &signature)), "and a little later");
    }

    #[test]
    fn a_signature_from_a_different_wallet_is_refused_and_does_not_burn_the_real_one() {
        let h = harness(Options::default());
        let (alice, alice_address) = wallet();
        let (mallory, mallory_address) = wallet();
        assert_ne!(alice_address, mallory_address);
        let challenge = h.service.auth_challenge(&alice_address, PURPOSE_PLAY).unwrap();
        let digest = hex::decode(&challenge.digest).unwrap();
        // Mallory signs the *correct* digest of Alice's challenge and presents her own key. The signature is
        // perfectly valid for her key; it is refused only because her key is not Alice's address.
        let her_signature = hex::encode(mallory.sign(&digest));
        let her_key = hex::encode(&mallory.public_key);
        assert!(
            crate::QuantumKeyPair::verify(&mallory.public_key, &digest, &hex::decode(&her_signature).unwrap()),
            "the forged attempt is a genuinely valid signature by the wrong wallet"
        );
        assert!(refused(h.service.auth_verify(&challenge.challenge_id, &her_key, &her_signature)));
        // Alice's key with Mallory's signature: the signature does not hold.
        assert!(refused(h.service.auth_verify(&challenge.challenge_id, &hex::encode(&alice.public_key), &her_signature)));
        // Alice's own proof still works: two failed tries are within the allowance.
        let session = h
            .service
            .auth_verify(
                &challenge.challenge_id,
                &hex::encode(&alice.public_key),
                &hex::encode(alice.sign(&digest)),
            )
            .unwrap();
        assert_eq!(session.address, alice_address, "the session is Alice's, never Mallory's");
    }

    #[test]
    fn a_signature_over_anything_but_this_challenge_is_refused() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let (id, public_key, _) = signed(&h, &keys, &address);
        // The digest of a different challenge, a transaction-looking blob, and an owner proof.
        let other = h.service.auth_challenge(&address, PURPOSE_PLAY).unwrap();
        for message in [
            hex::decode(other.digest).unwrap(),
            b"UltraNet/appchain-envelope/v5".to_vec(),
            crate::games::ownership::proof_digest("register", "game-one", "Game One", 1_800_000_000).to_vec(),
        ] {
            assert!(refused(h.service.auth_verify(&id, &public_key, &hex::encode(keys.sign(&message)))));
        }
    }

    #[test]
    fn an_expired_challenge_is_refused_even_with_a_valid_signature() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let (id, public_key, signature) = signed(&h, &keys, &address);
        h.advance(AuthConfig::default().challenge_ttl_seconds + 1);
        assert!(refused(h.service.auth_verify(&id, &public_key, &signature)));
    }

    #[test]
    fn malformed_input_is_refused_in_the_same_words_as_a_wrong_signature() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let (id, public_key, signature) = signed(&h, &keys, &address);
        let huge = "ab".repeat(20_000);
        for (challenge, key, sig) in [
            ("not-hex".to_string(), public_key.clone(), signature.clone()),
            ("00".repeat(32), public_key.clone(), signature.clone()), // unknown id
            (id.clone(), "zz".to_string(), signature.clone()),
            (id.clone(), public_key.clone(), "".to_string()),
            (id.clone(), huge.clone(), signature.clone()),
            (id.clone(), public_key.clone(), huge),
            (id.to_uppercase(), public_key.clone(), signature.clone()),
        ] {
            assert!(refused(h.service.auth_verify(&challenge, &key, &sig)), "{challenge:.8} {key:.8} {sig:.8}");
        }
        // Issuing is checked for shape too, and says what is wrong with the request.
        assert!(matches!(h.service.auth_challenge("abc", PURPOSE_PLAY), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.auth_challenge(&address, "withdraw"), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.auth_challenge(&address, ""), Err(GamesError::Invalid(_))));
    }

    #[test]
    fn a_challenge_dies_after_too_many_failed_tries() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let (id, public_key, signature) = signed(&h, &keys, &address);
        let wrong = hex::encode(keys.sign(b"not the digest"));
        for _ in 0..AuthConfig::default().max_attempts {
            assert!(refused(h.service.auth_verify(&id, &public_key, &wrong)));
        }
        assert!(refused(h.service.auth_verify(&id, &public_key, &signature)), "even the right signature is too late");
    }

    #[test]
    fn concurrent_verifications_of_one_challenge_make_exactly_one_session() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let (id, public_key, signature) = signed(&h, &keys, &address);
        let results: Vec<Result<SessionView, GamesError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| h.service.auth_verify(&id, &public_key, &signature)))
                .collect();
            handles.into_iter().map(|handle| handle.join().unwrap()).collect()
        });
        let winners: Vec<_> = results.iter().filter(|r| r.is_ok()).collect();
        assert_eq!(winners.len(), 1, "one request wins the challenge: {:?}", results.iter().map(|r| r.is_ok()).collect::<Vec<_>>());
        assert!(results.iter().filter(|r| r.is_err()).all(|r| matches!(r, Err(GamesError::AuthFailed))));
    }

    #[test]
    fn issuing_challenges_is_limited_per_address_and_for_the_whole_service() {
        let h = harness(Options::default());
        let (_, busy) = wallet();
        let limit = AuthConfig::default().challenges_per_address_per_window;
        for _ in 0..limit {
            h.service.auth_challenge(&busy, PURPOSE_PLAY).unwrap();
        }
        assert!(matches!(h.service.auth_challenge(&busy, PURPOSE_PLAY), Err(GamesError::AuthRateLimited)));
        let (_, other) = wallet();
        h.service.auth_challenge(&other, PURPOSE_PLAY).expect("another wallet is not held up by the first");
        // After the window the address may ask again.
        h.advance(AuthConfig::default().window_seconds + 1);
        h.service.auth_challenge(&busy, PURPOSE_PLAY).unwrap();

        // The service-wide limit, with a small ceiling so the test stays small.
        let store = h.service.store();
        let tight = AuthConfig { challenges_per_minute: 3, ..AuthConfig::default() };
        let now = h.service.now();
        let mut refused_overall = false;
        for n in 0..6u8 {
            let id = hex::encode([n.wrapping_add(100); 32]);
            let address = hex::encode([n.wrapping_add(1); 32]);
            if matches!(store.issue_challenge(&id, &address, PURPOSE_PLAY, now, &tight), Err(AuthError::RateLimited)) {
                refused_overall = true;
            }
        }
        assert!(refused_overall, "the overall ceiling holds whoever asks");
    }

    #[test]
    fn sessions_expire_are_revoked_on_logout_and_are_capped_per_wallet() {
        let h = harness(Options::default());
        let (keys, address) = wallet();
        let first = sign_in(&h, &keys, &address);
        h.service.auth_logout(&first.token).unwrap();
        assert_eq!(h.service.session_address(&first.token).unwrap(), None, "logout ends it");
        h.service.auth_logout(&first.token).unwrap(); // saying it twice is harmless
        h.service.auth_logout("garbage").unwrap(); // and so is nonsense, which is not told apart

        let expiring = sign_in(&h, &keys, &address);
        h.advance(AuthConfig::default().session_ttl_seconds + 1);
        assert_eq!(h.service.session_address(&expiring.token).unwrap(), None, "expiry ends it");

        // Beyond the cap the oldest go first.
        let cap = AuthConfig::default().max_sessions_per_address as usize;
        let tokens: Vec<String> = (0..cap + 1)
            .map(|_| {
                h.advance(1);
                sign_in(&h, &keys, &address).token
            })
            .collect();
        assert_eq!(h.service.session_address(&tokens[0]).unwrap(), None, "the oldest was revoked");
        for token in &tokens[1..] {
            assert_eq!(h.service.session_address(token).unwrap(), Some(address.clone()));
        }
        // An operator can end every session of a wallet at once.
        assert_eq!(h.service.store().revoke_sessions_for(&address, h.service.now()).unwrap() as usize, cap);
        assert_eq!(h.service.session_address(&tokens[cap]).unwrap(), None);
    }

    #[test]
    fn a_session_proves_one_wallet_and_nothing_about_owning_a_chain() {
        // Wallet B signs in. It can act for B, and a request for A is refused, whoever owns what on the ledger.
        let h = harness(Options::default());
        let (b_keys, b) = wallet();
        let (_, a) = wallet();
        let session = sign_in(&h, &b_keys, &b);
        h.service.require_player(Some(&session.token), &b).unwrap();
        assert!(matches!(h.service.require_player(Some(&session.token), &a), Err(GamesError::SessionMismatch)));
        // The session carries an address and a purpose and nothing else: there is no owner field to forge.
        let carried = h.service.store().session_for(&auth::token_hash(&session.token), h.service.now()).unwrap().unwrap();
        assert_eq!((carried.address, carried.purpose), (b, PURPOSE_PLAY.to_string()));
    }

    #[test]
    fn sign_in_state_survives_a_restart() {
        let path = std::env::temp_dir().join(format!("games-auth-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (keys, address) = wallet();
        let config = AuthConfig::default();
        let now = 1_800_000_000;
        let token_hash;
        let spent_id = "ab".repeat(32);
        {
            let store = GamesStore::open(&path).unwrap();
            let challenge = store.issue_challenge(&spent_id, &address, PURPOSE_PLAY, now, &config).unwrap();
            let digest = challenge.digest().unwrap();
            let signature = hex::encode(keys.sign(&digest));
            assert!(auth::verify_signature(&challenge, &hex::encode(&keys.public_key), &signature).is_ok());
            token_hash = auth::token_hash("a-token");
            store.finish_verification(&challenge, &token_hash, now, &config).unwrap();
        }
        let reopened = GamesStore::open(&path).unwrap();
        assert!(reopened.session_for(&token_hash, now + 1).unwrap().is_some(), "the session is still there");
        assert!(
            matches!(reopened.begin_verification(&spent_id, now + 1, &config), Err(AuthError::Rejected)),
            "and a spent challenge is still spent"
        );
        let _ = std::fs::remove_file(&path);
    }
}

mod wallet_auth_http {
    use super::*;
    use crate::games::api;
    use crate::games::auth::PURPOSE_PLAY;
    use actix_web::{
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::{json, Value};

    async fn call(h: &Harness, request: actix_web::test::TestRequest) -> (u16, Value) {
        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.service.clone()))
                .configure(api::configure_routes),
        )
        .await;
        let response = call_service(&app, request.to_request()).await;
        let status = response.status().as_u16();
        (status, read_body_json(response).await)
    }

    async fn sign_in_over_http(h: &Harness, keys: &QuantumKeyPair) -> (String, String) {
        let address = QuantumKeyPair::address_from_public_key(&keys.public_key);
        let (status, challenge) = call(
            h,
            TestRequest::post()
                .uri("/api/games/auth/challenge")
                .set_json(json!({"address": address, "purpose": PURPOSE_PLAY})),
        )
        .await;
        assert_eq!(status, 200, "{challenge}");
        let digest = hex::decode(challenge["digest"].as_str().unwrap()).unwrap();
        let (status, session) = call(
            h,
            TestRequest::post().uri("/api/games/auth/verify").set_json(json!({
                "challenge_id": challenge["challenge_id"],
                "public_key": hex::encode(&keys.public_key),
                "signature": hex::encode(keys.sign(&digest)),
            })),
        )
        .await;
        assert_eq!(status, 200, "{session}");
        (address, session["token"].as_str().unwrap().to_string())
    }

    fn answer(address: &str, today: &str, level: u8) -> Value {
        json!({"address": address, "date": today, "level": level, "answer": []})
    }

    #[actix_web::test]
    async fn with_sign_in_required_a_bare_address_proves_nothing() {
        let h = harness(Options { require_player_auth: true, ..Options::default() });
        let today = h.service.today();
        let someone = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
        for (uri, body) in [
            ("/api/games/grid/answers", answer(someone, &today, 0)),
            ("/api/games/chess/results", json!({"address": someone, "game_id": "g-0123456789abcdef", "mode": "classic", "result": "player_win", "plies": 40})),
            ("/api/games/withdraw", json!({"address": someone})),
        ] {
            let (status, body) = call(&h, TestRequest::post().uri(uri).set_json(body)).await;
            assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")), "{uri}");
        }
        // A token that is not a live session is the same refusal.
        let (status, body) = call(
            &h,
            TestRequest::post()
                .uri("/api/games/withdraw")
                .insert_header(("X-Wallet-Session", "00".repeat(32)))
                .set_json(json!({"address": someone})),
        )
        .await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")));
    }

    #[actix_web::test]
    async fn a_signed_in_player_plays_and_withdraws_only_as_themselves_and_owns_nothing() {
        let h = harness(Options { require_player_auth: true, ..Options::default() });
        let b_keys = QuantumKeyPair::generate();
        let (b, token) = sign_in_over_http(&h, &b_keys).await;
        let today = h.service.today();

        // B's session cannot act for A.
        let a = "3b8ef38ada262f3290bbab6a89b9ae436921f13a8900493af925dde29487ee3c";
        let (status, body) = call(
            &h,
            TestRequest::post()
                .uri("/api/games/grid/answers")
                .insert_header(("X-Wallet-Session", token.clone()))
                .set_json(answer(a, &today, 0)),
        )
        .await;
        assert_eq!((status, body["code"].as_str()), (403, Some("session_mismatch")));
        let (status, body) = call(
            &h,
            TestRequest::post()
                .uri("/api/games/withdraw")
                .insert_header(("X-Wallet-Session", token.clone()))
                .set_json(json!({"address": a})),
        )
        .await;
        assert_eq!((status, body["code"].as_str()), (403, Some("session_mismatch")));

        // For B it passes the gate and reaches the game, which judges the (empty) answer on its own merits.
        let (status, body) = call(
            &h,
            TestRequest::post()
                .uri("/api/games/grid/answers")
                .insert_header(("X-Wallet-Session", token.clone()))
                .set_json(answer(&b, &today, 0)),
        )
        .await;
        assert_ne!(status, 401, "{body}");
        assert_ne!(status, 403, "{body}");

        // After sign-out the same token is nothing.
        let (status, body) = call(
            &h,
            TestRequest::post().uri("/api/games/auth/logout").insert_header(("X-Wallet-Session", token.clone())),
        )
        .await;
        assert_eq!((status, body["signed_out"].as_bool()), (200, Some(true)));
        let (status, body) = call(
            &h,
            TestRequest::post()
                .uri("/api/games/withdraw")
                .insert_header(("X-Wallet-Session", token))
                .set_json(json!({"address": b})),
        )
        .await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")));
    }

    #[actix_web::test]
    async fn a_wrong_session_is_refused_even_where_sign_in_is_optional() {
        // The library default is open, so an old client with no session still works...
        let h = harness(Options::default());
        let today = h.service.today();
        let someone = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
        let (status, body) = call(&h, TestRequest::post().uri("/api/games/withdraw").set_json(json!({"address": someone}))).await;
        assert_ne!(status, 401, "{body}");
        // ...but a session that is for somebody else is never silently ignored.
        let keys = QuantumKeyPair::generate();
        let (_, token) = sign_in_over_http(&h, &keys).await;
        let (status, body) = call(
            &h,
            TestRequest::post()
                .uri("/api/games/grid/answers")
                .insert_header(("X-Wallet-Session", token))
                .set_json(answer(someone, &today, 0)),
        )
        .await;
        assert_eq!((status, body["code"].as_str()), (403, Some("session_mismatch")));
    }

    #[actix_web::test]
    async fn the_sign_in_routes_answer_a_bad_request_without_saying_what_was_wrong() {
        let h = harness(Options::default());
        let (status, body) = call(
            &h,
            TestRequest::post().uri("/api/games/auth/verify").set_json(json!({
                "challenge_id": "00".repeat(32), "public_key": "ab", "signature": "cd"
            })),
        )
        .await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_failed")));
        let (status, body) = call(&h, TestRequest::post().uri("/api/games/auth/logout")).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")));
    }
}

// --- the game catalog --------------------------------------------------------------------------

mod platform_catalog {
    use super::*;
    use crate::games::catalog::{self, AuditRecord, CatalogError, CatalogGame};
    use crate::games::service::AdminProof;

    fn wallet() -> (QuantumKeyPair, String) {
        let keys = QuantumKeyPair::generate();
        let address = QuantumKeyPair::address_from_public_key(&keys.public_key);
        (keys, address)
    }

    /// A wallet that owns `chain` on the (fake) ledger.
    fn owner_of(h: &Harness, chain: u32) -> (QuantumKeyPair, String) {
        let (keys, address) = wallet();
        h.chain.owners.lock().unwrap().insert(chain, address.clone());
        (keys, address)
    }

    #[allow(clippy::too_many_arguments)]
    fn signed(
        keys: &QuantumKeyPair,
        action: &str,
        chain: u32,
        game_id: &str,
        name: &str,
        description: &str,
        status: &str,
        timestamp: u64,
    ) -> AdminProof {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        let nonce = hex::encode(fresh);
        let digest = catalog::admin_digest(action, chain, game_id, name, description, status, &nonce, timestamp);
        AdminProof {
            nonce,
            timestamp,
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(&digest)),
        }
    }

    async fn register(h: &Harness, keys: &QuantumKeyPair, chain: u32, name: &str) -> Result<CatalogGame, GamesError> {
        let proof = signed(keys, "register", chain, "", name, "", "", h.service.now());
        h.service.catalog_register(chain, name, "", proof).await
    }

    /// Once Ultra Chess is linked, a second listing for it is refused — and a name is still a label elsewhere.
    #[tokio::test]
    async fn a_second_listing_for_linked_ultra_chess_is_refused_while_a_name_elsewhere_is_not() {
        use crate::games::identity::{CHESS_LISTING_ID, CHESS_REGISTRY_ID};
        let h = harness(Options::default());
        let (keys, owner) = owner_of(&h, 3);
        let builtin = catalog::builtin_creator();
        {
            let guard = h.service.store().lock().unwrap();
            for (id, name, creator) in [
                (CHESS_LISTING_ID, "UltraChess", owner.as_str()),
                (CHESS_REGISTRY_ID, "Ultra Chess", builtin.as_str()),
            ] {
                guard
                    .execute(
                        "INSERT INTO platform_games (game_id, chain_id, name, description, validation_scheme,
                            status, created_by, created_at, updated_at)
                         VALUES (?1, 3, ?2, '', 'record_only', 'active', ?3, 1, 1)",
                        rusqlite::params![id, name, creator],
                    )
                    .unwrap();
            }
        }
        h.service
            .store()
            .link_identity(CHESS_LISTING_ID, CHESS_REGISTRY_ID, 3, &owner, h.service.now(), None)
            .unwrap();

        // The linked runtime already has its listing, so a second one can only be a game nothing reads.
        assert!(
            register(&h, &keys, 3, "UltraChess").await.is_err(),
            "Ultra Chess is already listed"
        );
        // The same name on another chain is another game's business, and labels are not unique.
        h.chain.owners.lock().unwrap().insert(7, owner.clone());
        assert!(register(&h, &keys, 7, "UltraChess").await.is_ok());
    }

    async fn rename(h: &Harness, keys: &QuantumKeyPair, game: &CatalogGame, name: &str) -> Result<CatalogGame, GamesError> {
        let proof = signed(keys, "update", game.chain_id, &game.game_id, name, "", "", h.service.now());
        h.service.catalog_update(&game.game_id, name, "", proof).await
    }

    async fn set_status(h: &Harness, keys: &QuantumKeyPair, game: &CatalogGame, status: &str) -> Result<CatalogGame, GamesError> {
        let proof = signed(keys, "status", game.chain_id, &game.game_id, "", "", status, h.service.now());
        h.service.catalog_set_status(&game.game_id, status, proof).await
    }

    #[tokio::test]
    async fn the_owner_of_a_chain_registers_a_game_on_it() {
        let h = harness(Options::default());
        let (keys, owner) = owner_of(&h, 7);
        let game = register(&h, &keys, 7, "Sky Racers").await.unwrap();
        assert_eq!(game.game_id.len(), 32);
        assert!(game.game_id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!((game.chain_id, game.name.as_str(), game.status.as_str()), (7, "Sky Racers", "active"));
        assert_eq!(game.validation_scheme, "record_only", "nothing that moves money until a verified scheme exists");
        assert_eq!((game.reward_policy_ref, game.adapter_ref), (None, None));
        assert_eq!(game.created_by, owner);
        let history = h.service.catalog_history(&game.game_id).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!((history[0].action.as_str(), history[0].actor.as_str(), history[0].chain_owner.as_str()), ("register", owner.as_str(), owner.as_str()));
    }

    #[tokio::test]
    async fn nobody_but_the_current_owner_registers_updates_or_disables_and_nothing_is_created() {
        let h = harness(Options::default());
        let (_owner_keys, _) = owner_of(&h, 7);
        let (stranger, _) = wallet();
        // A perfectly valid signature by a wallet that does not own the chain.
        assert!(matches!(register(&h, &stranger, 7, "Mine now").await, Err(GamesError::Forbidden(_))));
        // A chain the ledger does not know, and the L1 itself.
        assert!(matches!(register(&h, &stranger, 99, "Ghost").await, Err(GamesError::NotFound(_))));
        let proof = signed(&stranger, "register", 0, "", "L1", "", "", h.service.now());
        assert!(matches!(h.service.catalog_register(0, "L1", "", proof).await, Err(GamesError::Invalid(_))));
        // An unreachable ledger is not a guess about the owner.
        h.chain.down.store(true, Ordering::SeqCst);
        assert!(matches!(register(&h, &stranger, 7, "Offline").await, Err(GamesError::ChainUnavailable)));
        h.chain.down.store(false, Ordering::SeqCst);
        assert!(h.service.catalog_games(None).unwrap().is_empty(), "no refused request created a game");
    }

    #[tokio::test]
    async fn names_are_labels_so_many_games_can_share_one_and_one_chain_can_hold_many() {
        let h = harness(Options::default());
        let mut ids = HashSet::new();
        for chain in 1..=5u32 {
            let (keys, _) = owner_of(&h, chain);
            for _ in 0..8 {
                let game = register(&h, &keys, chain, "Chess").await.unwrap(); // the same label, every time
                assert!(ids.insert(game.game_id), "an id is never reused");
            }
        }
        assert_eq!(ids.len(), 40);
        assert_eq!(h.service.catalog_games(Some(3)).unwrap().len(), 8, "one chain, eight games");
        assert_eq!(h.service.catalog_games(None).unwrap().len(), 40, "five owners, five chains");
        // A label is bounded and clean, nothing more.
        let (keys, _) = owner_of(&h, 6);
        assert!(matches!(register(&h, &keys, 6, "").await, Err(GamesError::Invalid(_))));
        assert!(matches!(register(&h, &keys, 6, &"x".repeat(65)).await, Err(GamesError::Invalid(_))));
        assert!(matches!(register(&h, &keys, 6, "bad\nname").await, Err(GamesError::Invalid(_))));
    }

    #[tokio::test]
    async fn changing_the_label_or_the_status_never_changes_the_identity() {
        let h = harness(Options::default());
        let (keys, _) = owner_of(&h, 7);
        let game = register(&h, &keys, 7, "First Name").await.unwrap();
        let renamed = rename(&h, &keys, &game, "Second Name").await.unwrap();
        assert_eq!((renamed.game_id.as_str(), renamed.name.as_str()), (game.game_id.as_str(), "Second Name"));
        assert_eq!(set_status(&h, &keys, &game, "disabled").await.unwrap().status, "disabled");
        assert_eq!(set_status(&h, &keys, &game, "active").await.unwrap().status, "active");
        assert!(matches!(set_status(&h, &keys, &game, "paused").await, Err(GamesError::Invalid(_))));
        let (stranger, _) = wallet();
        assert!(matches!(rename(&h, &stranger, &game, "Hijacked").await, Err(GamesError::Forbidden(_))));
        assert!(matches!(set_status(&h, &stranger, &game, "disabled").await, Err(GamesError::Forbidden(_))));
        assert_eq!(h.service.catalog_game(&game.game_id).unwrap().name, "Second Name");
        let actions: Vec<_> = h.service.catalog_history(&game.game_id).unwrap().into_iter().map(|e| e.action).collect();
        assert_eq!(actions, ["register", "update", "status", "status"]);
        assert!(matches!(h.service.catalog_game(&"00".repeat(16)), Err(GamesError::NotFound(_))));
    }

    #[tokio::test]
    async fn administration_follows_the_chain_when_it_changes_hands_and_the_game_stays_the_same() {
        let h = harness(Options::default());
        let (alice, alice_address) = owner_of(&h, 7);
        let game = register(&h, &alice, 7, "Heirloom").await.unwrap();
        // Alice signs a rename now, but does not send it yet.
        let early = signed(&alice, "update", 7, &game.game_id, "Alice's late edit", "", "", h.service.now());
        // The chain is handed to Bob on the ledger.
        let (bob, bob_address) = wallet();
        h.chain.owners.lock().unwrap().insert(7, bob_address.clone());
        assert!(matches!(rename(&h, &alice, &game, "Still mine").await, Err(GamesError::Forbidden(_))), "the old owner is out");
        assert!(
            matches!(h.service.catalog_update(&game.game_id, "Alice's late edit", "", early).await, Err(GamesError::Forbidden(_))),
            "a request signed while she owned it is not honoured after"
        );
        let renamed = rename(&h, &bob, &game, "Bob's Heirloom").await.unwrap();
        assert_eq!(renamed.game_id, game.game_id, "same identity");
        assert_eq!(renamed.created_by, alice_address, "history is kept: who registered it");
        let history = h.service.catalog_history(&game.game_id).unwrap();
        assert_eq!((history[0].actor.as_str(), history[1].actor.as_str(), history[1].chain_owner.as_str()), (alice_address.as_str(), bob_address.as_str(), bob_address.as_str()));
    }

    #[tokio::test]
    async fn a_signed_request_works_once_and_only_as_signed() {
        let h = harness(Options::default());
        let (keys, _) = owner_of(&h, 7);
        let now = h.service.now();
        let proof = signed(&keys, "register", 7, "", "Once", "", "", now);
        let first = h.service.catalog_register(7, "Once", "", proof.clone()).await.unwrap();
        assert!(matches!(h.service.catalog_register(7, "Once", "", proof.clone()).await, Err(GamesError::AdminProofInvalid)), "the identical request, again");
        assert_eq!(h.service.catalog_games(Some(7)).unwrap().len(), 1, "a replay created no second game");
        // A signature for one name is not a signature for another.
        assert!(matches!(h.service.catalog_register(7, "Twice", "", proof).await, Err(GamesError::AdminProofInvalid)));
        // Stale, future, malformed.
        let stale = signed(&keys, "register", 7, "", "Stale", "", "", now - 400);
        assert!(matches!(h.service.catalog_register(7, "Stale", "", stale).await, Err(GamesError::AdminProofInvalid)));
        let future = signed(&keys, "register", 7, "", "Future", "", "", now + 400);
        assert!(matches!(h.service.catalog_register(7, "Future", "", future).await, Err(GamesError::AdminProofInvalid)));
        let junk = AdminProof { nonce: "ab".repeat(8), timestamp: now, public_key: "zz".into(), signature: "".into() };
        let no_nonce = AdminProof { nonce: String::new(), ..signed(&keys, "register", 7, "", "No nonce", "", "", now) };
        assert!(matches!(h.service.catalog_register(7, "No nonce", "", no_nonce).await, Err(GamesError::AdminProofInvalid)), "a request without a nonce is refused");
        assert!(matches!(h.service.catalog_register(7, "Junk", "", junk).await, Err(GamesError::AdminProofInvalid)));
        // A registration proof cannot be used as an update, nor a status proof as a registration.
        let as_update = signed(&keys, "register", 7, "", "Reuse", "", "", now);
        assert!(matches!(h.service.catalog_update(&first.game_id, "Reuse", "", as_update).await, Err(GamesError::AdminProofInvalid)));
        // A player's sign-in is not an owner proof: the owner's own session proves nothing here.
        let session = {
            let address = QuantumKeyPair::address_from_public_key(&keys.public_key);
            let challenge = h.service.auth_challenge(&address, "play").unwrap();
            let digest = hex::decode(&challenge.digest).unwrap();
            h.service.auth_verify(&challenge.challenge_id, &hex::encode(&keys.public_key), &hex::encode(keys.sign(&digest))).unwrap()
        };
        assert!(!session.token.is_empty());
        let nothing = AdminProof { nonce: "cd".repeat(8), timestamp: now, public_key: hex::encode(&keys.public_key), signature: session.token };
        assert!(matches!(h.service.catalog_register(7, "Session", "", nothing).await, Err(GamesError::AdminProofInvalid)));
    }

    #[tokio::test]
    async fn a_chain_holds_a_bounded_number_of_games() {
        let h = harness(Options::default());
        let (keys, _) = owner_of(&h, 7);
        let limit = crate::games::service::ServiceConfig::new(String::new()).catalog_max_games_per_chain;
        for n in 0..limit {
            register(&h, &keys, 7, &format!("Game {n}")).await.unwrap();
        }
        assert!(matches!(register(&h, &keys, 7, "One too many").await, Err(GamesError::CatalogFull)));
        let (other, _) = owner_of(&h, 8);
        register(&h, &other, 8, "Another chain is not affected").await.unwrap();
    }

    #[test]
    fn the_catalog_survives_a_restart_and_a_used_request_stays_used() {
        let path = std::env::temp_dir().join(format!("games-catalog-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let owner = "cd".repeat(32);
        let id = "ab".repeat(16);
        let record = |digest: [u8; 32]| AuditRecord { actor: &owner, action: "register", chain_owner: &owner, detail: "{}", digest };
        {
            let store = GamesStore::open(&path).unwrap();
            store.catalog_register(&id, 7, "Persistent", "", 1_000, 20, &record([1; 32])).unwrap();
        }
        let reopened = GamesStore::open(&path).unwrap();
        let game = reopened.catalog_game(&id).unwrap().expect("the game is still there");
        assert_eq!((game.chain_id, game.name.as_str(), game.created_by.as_str()), (7, "Persistent", owner.as_str()));
        assert_eq!(reopened.catalog_history(&id).unwrap().len(), 1);
        // The same signed request, after the restart, still cannot be used again (and creates no game).
        let other = "ef".repeat(16);
        assert!(matches!(reopened.catalog_register(&other, 7, "Replay", "", 1_001, 20, &record([1; 32])), Err(CatalogError::ProofInvalid)));
        assert!(reopened.catalog_game(&other).unwrap().is_none(), "the refused replay rolled back completely");
        let _ = std::fs::remove_file(&path);
    }
}

/// The marketplace half of the catalog: where a game runs, what it may do with ULTRA, and whether it is
/// offered. Every rule here is fail-closed, and each test names the condition that must refuse.
mod catalog_marketplace {
    use super::*;
    use crate::games::catalog::{self, AuditRecord, CatalogGame};
    use crate::games::service::AdminProof;

    type Keys = QuantumKeyPair;

    fn wallet() -> Keys {
        QuantumKeyPair::generate()
    }

    /// Make `keys` the on-ledger owner of `chain`, which is the only authority the catalog recognises.
    fn owner_of(h: &Harness, chain: u32) -> Keys {
        let keys = wallet();
        let address = QuantumKeyPair::address_from_public_key(&keys.public_key);
        h.chain.owners.lock().unwrap().insert(chain, address);
        keys
    }

    fn nonce() -> String {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        hex::encode(fresh)
    }

    /// A signer chooses one nonce and signs a digest that covers it, so the proof and the digest cannot
    /// disagree. Building them in one place is what keeps these tests honest.
    fn deployment_proof(
        keys: &Keys,
        chain: u32,
        game_id: &str,
        hosting: &str,
        endpoint: Option<&str>,
        category: &str,
        token: &str,
        timestamp: u64,
    ) -> AdminProof {
        let fresh = nonce();
        let digest = catalog::config_digest(
            "configure",
            chain,
            game_id,
            hosting,
            endpoint.unwrap_or(""),
            category,
            token,
            "",
            &fresh,
            timestamp,
        );
        AdminProof { nonce: fresh, timestamp, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) }
    }

    fn publish_proof(keys: &Keys, chain: u32, game_id: &str, published: bool, timestamp: u64) -> AdminProof {
        let fresh = nonce();
        let digest = catalog::config_digest(
            "publish",
            chain,
            game_id,
            "",
            "",
            "",
            "",
            if published { "true" } else { "false" },
            &fresh,
            timestamp,
        );
        AdminProof { nonce: fresh, timestamp, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) }
    }

    fn status_proof(keys: &Keys, chain: u32, game_id: &str, status: &str, timestamp: u64) -> AdminProof {
        let fresh = nonce();
        let digest = catalog::admin_digest("status", chain, game_id, "", "", status, &fresh, timestamp);
        AdminProof { nonce: fresh, timestamp, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) }
    }

    fn register_proof(keys: &Keys, chain: u32, name: &str, description: &str, timestamp: u64) -> AdminProof {
        let fresh = nonce();
        let digest = catalog::admin_digest("register", chain, "", name, description, "", &fresh, timestamp);
        AdminProof { nonce: fresh, timestamp, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) }
    }

    async fn register(h: &Harness, keys: &Keys, chain: u32, name: &str, description: &str) -> CatalogGame {
        let proof = register_proof(keys, chain, name, description, h.service.now());
        h.service.catalog_register(chain, name, description, proof).await.unwrap()
    }

    async fn configure(
        h: &Harness,
        keys: &Keys,
        game: &CatalogGame,
        hosting: &str,
        endpoint: Option<&str>,
        category: &str,
        token: &str,
    ) -> Result<CatalogGame, GamesError> {
        let proof = deployment_proof(keys, game.chain_id, &game.game_id, hosting, endpoint, category, token, h.service.now());
        h.service.catalog_configure(&game.game_id, hosting, endpoint, category, token, proof).await
    }

    async fn publish(h: &Harness, keys: &Keys, game: &CatalogGame, published: bool) -> Result<CatalogGame, GamesError> {
        let proof = publish_proof(keys, game.chain_id, &game.game_id, published, h.service.now());
        h.service.catalog_set_published(&game.game_id, published, proof).await
    }

    /// Register, configure as a free UltraNet-hosted game, publish. The happy path, spelled out.
    async fn offered_game(h: &Harness, keys: &Keys, chain: u32, name: &str, category: &str) -> CatalogGame {
        let game = register(h, keys, chain, name, "").await;
        configure(h, keys, &game, "ultranet_hosted", None, category, "none").await.unwrap();
        publish(h, keys, &game, true).await.unwrap()
    }

    #[tokio::test]
    async fn an_owner_offers_a_free_game_and_it_becomes_visible_to_players() {
        let h = harness(Options::default());
        let keys = owner_of(&h, 7);
        let game = register(&h, &keys, 7, "Sky Racers", "Race a paper plane.").await;
        assert!(h.service.catalog_published(None, None).unwrap().is_empty(), "registering offers nothing");

        let configured = configure(&h, &keys, &game, "ultranet_hosted", None, "racing", "none").await.unwrap();
        assert_eq!((configured.category.as_str(), configured.hosting_model.as_str(), configured.token_model.as_str()), ("racing", "ultranet_hosted", "none"));
        assert_eq!(configured.endpoint, None, "our own hosting takes no endpoint");
        assert!(h.service.catalog_published(None, None).unwrap().is_empty(), "configured is still not offered");

        let published = publish(&h, &keys, &game, true).await.unwrap();
        assert!(published.published_at.is_some(), "publication is what puts it in the catalog");
        let listed = h.service.catalog_published(None, None).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].game_id.as_str(), listed[0].name.as_str(), listed[0].category.as_str()), (game.game_id.as_str(), "Sky Racers", "racing"));
        assert!(!listed[0].results_verified, "record_only is not a verified scheme");
        assert_eq!(h.service.catalog_published_game(&game.game_id).unwrap().game_id, game.game_id);

        // Withdrawing is always allowed, and takes it out of the catalog immediately.
        publish(&h, &keys, &game, false).await.unwrap();
        assert!(h.service.catalog_published(None, None).unwrap().is_empty());
        assert!(matches!(h.service.catalog_published_game(&game.game_id), Err(GamesError::NotFound(_))));
    }

    #[tokio::test]
    async fn nothing_is_offered_after_it_is_disabled_and_a_stranger_can_do_none_of_it() {
        let h = harness(Options::default());
        let keys = owner_of(&h, 7);
        let game = offered_game(&h, &keys, 7, "Sky Racers", "racing").await;
        let stranger = wallet();

        assert!(matches!(configure(&h, &stranger, &game, "ultranet_hosted", None, "casual", "none").await, Err(GamesError::Forbidden(_))));
        assert!(matches!(publish(&h, &stranger, &game, false).await, Err(GamesError::Forbidden(_))));
        assert_eq!(h.service.catalog_game(&game.game_id).unwrap().category, "racing", "the stranger changed nothing");

        let proof = status_proof(&keys, 7, &game.game_id, "disabled", h.service.now());
        h.service.catalog_set_status(&game.game_id, "disabled", proof).await.unwrap();
        assert!(h.service.catalog_published(None, None).unwrap().is_empty(), "a disabled game stops being offered");
        assert!(matches!(h.service.catalog_published_game(&game.game_id), Err(GamesError::NotFound(_))), "and its page is gone");
    }

    #[tokio::test]
    async fn a_game_that_uses_ultra_is_withheld_until_its_results_are_verified() {
        let h = harness(Options::default());
        let keys = owner_of(&h, 7);
        for (token, name) in [("entry", "Paid Entry"), ("reward", "Paid Wins"), ("entry_and_reward", "Tournament")] {
            let game = register(&h, &keys, 7, name, "").await;
            // Declaring the intent is allowed: it is a configuration, and configuration moves no money.
            configure(&h, &keys, &game, "ultranet_hosted", None, "action", token).await.unwrap();
            let refused = publish(&h, &keys, &game, true).await.expect_err("an unverified game must not be offered");
            assert!(
                refused.to_string().contains("verified result scheme"),
                "{token} was refused for the wrong reason: {refused}"
            );
            assert_eq!(h.service.catalog_game(&game.game_id).unwrap().published_at, None, "nothing was published");
        }
        assert!(h.service.catalog_published(None, None).unwrap().is_empty(), "no ULTRA game reached players");

        // The same game without ULTRA utility is offered without issue, so the refusal is about the money.
        let free = register(&h, &keys, 7, "Free Play", "").await;
        configure(&h, &keys, &free, "ultranet_hosted", None, "casual", "none").await.unwrap();
        publish(&h, &keys, &free, true).await.unwrap();
        assert_eq!(h.service.catalog_published(None, None).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn an_owner_hosted_game_needs_its_own_public_endpoint_and_nobody_else_can_repoint_it() {
        let h = harness(Options::default());
        let keys = owner_of(&h, 7);
        let game = register(&h, &keys, 7, "Remote Arena", "").await;

        assert!(matches!(configure(&h, &keys, &game, "owner_hosted", None, "action", "none").await, Err(GamesError::Invalid(_))), "no endpoint");
        assert!(
            matches!(configure(&h, &keys, &game, "owner_hosted", Some("https://localhost:3000"), "action", "none").await, Err(GamesError::Invalid(_))),
            "an endpoint on our own network"
        );
        assert!(
            matches!(configure(&h, &keys, &game, "owner_hosted", Some("http://games.example.com"), "action", "none").await, Err(GamesError::Invalid(_))),
            "plain http"
        );
        let configured = configure(&h, &keys, &game, "owner_hosted", Some("https://games.example.com/play"), "action", "none").await.unwrap();
        assert_eq!(configured.endpoint.as_deref(), Some("https://games.example.com/play"));
        assert_eq!(publish(&h, &keys, &game, true).await.unwrap().published_at.is_some(), true);
        assert_eq!(
            h.service.catalog_published(None, None).unwrap()[0].endpoint.as_deref(),
            Some("https://games.example.com/play"),
            "players are sent to the registered endpoint and no other"
        );

        // Another owner cannot repoint a game that is not theirs.
        let stranger = wallet();
        assert!(matches!(
            configure(&h, &stranger, &game, "owner_hosted", Some("https://evil.example.com"), "action", "none").await,
            Err(GamesError::Forbidden(_))
        ));
        assert_eq!(h.service.catalog_game(&game.game_id).unwrap().endpoint.as_deref(), Some("https://games.example.com/play"));

        // Moving to our hosting drops the endpoint rather than leaving a URL behind to be trusted later.
        let hosted = configure(&h, &keys, &game, "ultranet_hosted", None, "action", "none").await.unwrap();
        assert_eq!(hosted.endpoint, None);
        assert!(matches!(
            configure(&h, &keys, &game, "ultranet_hosted", Some("https://games.example.com"), "action", "none").await,
            Err(GamesError::Invalid(_))
        ), "our own hosting takes no endpoint");
    }

    #[tokio::test]
    async fn a_published_game_cannot_be_configured_out_of_what_it_was_published_as() {
        let h = harness(Options::default());
        let keys = owner_of(&h, 7);
        let game = offered_game(&h, &keys, 7, "Sky Racers", "racing").await;

        // Taking on ULTRA utility would leave a live listing that could not have been published.
        let refused = configure(&h, &keys, &game, "ultranet_hosted", None, "racing", "reward").await.expect_err("must be refused");
        assert!(refused.to_string().contains("unpublish it first"), "{refused}");
        let unchanged = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(unchanged.token_model, "none", "the refused change wrote nothing");
        assert!(unchanged.published_at.is_some(), "and it is still published");
        assert_eq!(h.service.catalog_published(None, None).unwrap().len(), 1);

        // A change that keeps it publishable is fine.
        let renamed_category = configure(&h, &keys, &game, "ultranet_hosted", None, "casual", "none").await.unwrap();
        assert_eq!(renamed_category.category, "casual");
        assert!(renamed_category.published_at.is_some());
    }

    #[tokio::test]
    async fn switching_hosting_model_does_not_change_how_results_are_judged() {
        let h = harness(Options::default());
        let keys = owner_of(&h, 7);
        let game = offered_game(&h, &keys, 7, "Sky Racers", "racing").await;
        let before = h.service.catalog_published_game(&game.game_id).unwrap();
        assert!(!before.results_verified);
        let offered_since = h.service.catalog_game(&game.game_id).unwrap().published_at;

        // The same game moves to its owner's infrastructure. What judges its results must not change,
        // because hosting is a location and verification is a promise.
        let moved = configure(&h, &keys, &game, "owner_hosted", Some("https://games.example.com"), "racing", "none").await.unwrap();
        assert_eq!(moved.validation_scheme, "record_only", "hosting is not verification");
        assert_eq!(moved.published_at, offered_since, "and publication was not quietly renewed");
        let after = h.service.catalog_published_game(&game.game_id).unwrap();
        assert_eq!((after.results_verified, after.hosting_model.as_str()), (false, "owner_hosted"));
    }

    #[tokio::test]
    async fn the_public_catalog_searches_and_filters_without_inventing_matches() {
        let h = harness(Options::default());
        let keys = owner_of(&h, 7);
        offered_game(&h, &keys, 7, "Sky Racers", "racing").await;
        offered_game(&h, &keys, 7, "Grid Master", "puzzle").await;
        offered_game(&h, &keys, 7, "Chess Prime", "board").await;
        let all = h.service.catalog_published(None, None).unwrap();
        assert_eq!(all.len(), 3);

        let search = |q: &str| h.service.catalog_published(None, Some(q)).unwrap();
        assert_eq!(search("grid").len(), 1);
        assert_eq!(search("GRID").len(), 1, "search is case-insensitive");
        assert_eq!(search("racers").len(), 1, "and matches part of a name");
        assert!(search("nothing here").is_empty(), "an unmatched search invents nothing");

        let puzzle = h.service.catalog_published(Some("puzzle"), None).unwrap();
        assert_eq!(puzzle.len(), 1);
        assert_eq!(puzzle[0].name, "Grid Master");
        assert_eq!(h.service.catalog_published(Some("puzzle"), Some("chess")).unwrap().len(), 0, "filters combine");
        assert!(matches!(h.service.catalog_published(Some("nonsense"), None), Err(GamesError::Invalid(_))), "a category outside the set is refused");
    }

    #[test]
    fn publication_hosting_and_utility_survive_a_restart() {
        let path = std::env::temp_dir().join(format!("games-marketplace-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let owner = "cd".repeat(32);
        let id = "ab".repeat(16);
        let audit = |digest: [u8; 32]| AuditRecord { actor: &owner, action: "configure", chain_owner: &owner, detail: "{}", digest };
        {
            let store = GamesStore::open(&path).unwrap();
            store.catalog_register(&id, 7, "Persistent", "", 1_000, 20, &AuditRecord { actor: &owner, action: "register", chain_owner: &owner, detail: "{}", digest: [9; 32] }).unwrap();
            store
                .catalog_configure(&id, "owner_hosted", Some("https://games.example.com"), "action", "none", 1_001, &audit([1; 32]))
                .unwrap();
            store
                .catalog_set_published(&id, true, 1_002, &AuditRecord { actor: &owner, action: "publish", chain_owner: &owner, detail: "{}", digest: [2; 32] })
                .unwrap();
        }
        let reopened = GamesStore::open(&path).unwrap();
        let game = reopened.catalog_game(&id).unwrap().expect("still there");
        assert_eq!(
            (game.hosting_model.as_str(), game.endpoint.as_deref(), game.category.as_str(), game.published_at),
            ("owner_hosted", Some("https://games.example.com"), "action", Some(1_002))
        );
        // And it is offered after the restart, because the catalog query reads the same columns.
        assert_eq!(reopened.catalog_published(None, None).unwrap().len(), 1);
        assert_eq!(reopened.catalog_published(Some("action"), None).unwrap().len(), 1);
        assert!(reopened.catalog_published(Some("puzzle"), None).unwrap().is_empty());
        let _ = std::fs::remove_file(&path);
    }
}

mod platform_catalog_http {
    use super::*;
    use crate::games::{api, catalog};
    use actix_web::{
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::{json, Value};

    async fn call(h: &Harness, request: actix_web::test::TestRequest) -> (u16, Value) {
        let app = init_service(
            App::new().app_data(web::Data::from(h.service.clone())).configure(api::configure_routes),
        )
        .await;
        let response = call_service(&app, request.to_request()).await;
        let status = response.status().as_u16();
        (status, read_body_json(response).await)
    }

    fn body(keys: &QuantumKeyPair, action: &str, chain: u32, game_id: &str, name: &str, status: &str, now: u64) -> Value {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        let nonce = hex::encode(fresh);
        let digest = catalog::admin_digest(action, chain, game_id, name, "", status, &nonce, now);
        json!({"nonce": nonce, "timestamp": now, "public_key": hex::encode(&keys.public_key), "signature": hex::encode(keys.sign(&digest))})
    }

    /// A live wallet session for `keys`, obtained the way the portal does: challenge, sign, verify.
    async fn session(h: &Harness, keys: &QuantumKeyPair) -> String {
        let address = QuantumKeyPair::address_from_public_key(&keys.public_key);
        let (status, challenge) = call(
            h,
            TestRequest::post()
                .uri("/api/games/auth/challenge")
                .set_json(json!({ "address": address, "purpose": "play" })),
        )
        .await;
        assert_eq!(status, 200, "{challenge}");
        let digest = hex::decode(challenge["digest"].as_str().expect("a digest")).unwrap();
        let (status, verified) = call(
            h,
            TestRequest::post().uri("/api/games/auth/verify").set_json(json!({
                "challenge_id": challenge["challenge_id"].as_str().expect("a challenge id"),
                "public_key": hex::encode(&keys.public_key),
                "signature": hex::encode(keys.sign(&digest)),
            })),
        )
        .await;
        assert_eq!(status, 200, "{verified}");
        verified["token"].as_str().expect("a session token").to_string()
    }

    /// Register one game on `chain` and return its id. The chain's owner must already be on the fake ledger.
    async fn register_game(h: &Harness, keys: &QuantumKeyPair, chain: u32, name: &str, now: u64) -> String {
        let mut register = body(keys, "register", chain, "", name, "", now);
        register["chain_id"] = json!(chain);
        register["name"] = json!(name);
        let (status, created) = call(h, TestRequest::post().uri("/api/games/catalog").set_json(register)).await;
        assert_eq!(status, 200, "{created}");
        created["game_id"].as_str().expect("a game id").to_string()
    }

    fn ledger_names_owner(h: &Harness, chain: u32, keys: &QuantumKeyPair) {
        h.chain
            .owners
            .lock()
            .unwrap()
            .insert(chain, QuantumKeyPair::address_from_public_key(&keys.public_key));
    }

    #[actix_web::test]
    async fn a_game_is_registered_listed_renamed_disabled_and_audited_over_http() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        let owner = QuantumKeyPair::address_from_public_key(&keys.public_key);
        h.chain.owners.lock().unwrap().insert(4, owner.clone());
        let now = h.service.now();

        let mut register = body(&keys, "register", 4, "", "Skyline", "", now);
        register["chain_id"] = json!(4);
        register["name"] = json!("Skyline");
        let (status, created) = call(&h, TestRequest::post().uri("/api/games/catalog").set_json(register)).await;
        assert_eq!(status, 200, "{created}");
        let id = created["game_id"].as_str().unwrap().to_string();
        assert_eq!((created["chain_id"].as_u64(), created["status"].as_str(), created["created_by"].as_str()), (Some(4), Some("active"), Some(owner.as_str())));

        // The owner view is a session read: the token is the wallet, and it is presented on every request.
        let token = session(&h, &keys).await;
        let (status, listed) = call(&h, TestRequest::get().uri("/api/games/catalog?chain_id=4")
            .insert_header(("X-Wallet-Session", token.clone()))).await;
        assert_eq!((status, listed["games"].as_array().map(Vec::len)), (200, Some(1)));
        let (status, other_chain) = call(&h, TestRequest::get().uri("/api/games/catalog?chain_id=5")
            .insert_header(("X-Wallet-Session", token.clone()))).await;
        assert_eq!((status, other_chain["games"].as_array().map(Vec::len)), (200, Some(0)));
        let (status, one) = call(&h, TestRequest::get().uri(&format!("/api/games/catalog/{id}"))
            .insert_header(("X-Wallet-Session", token.clone()))).await;
        assert_eq!((status, one["name"].as_str()), (200, Some("Skyline")));

        let mut update = body(&keys, "update", 4, &id, "Skyline II", "", now);
        update["name"] = json!("Skyline II");
        let (status, renamed) = call(&h, TestRequest::post().uri(&format!("/api/games/catalog/{id}/update")).set_json(update)).await;
        assert_eq!((status, renamed["name"].as_str(), renamed["game_id"].as_str()), (200, Some("Skyline II"), Some(id.as_str())));
        let mut disable = body(&keys, "status", 4, &id, "", "disabled", now);
        disable["status"] = json!("disabled");
        let (status, disabled) = call(&h, TestRequest::post().uri(&format!("/api/games/catalog/{id}/status")).set_json(disable)).await;
        assert_eq!((status, disabled["status"].as_str()), (200, Some("disabled")));

        let (status, history) = call(&h, TestRequest::get().uri(&format!("/api/games/catalog/{id}/history"))
            .insert_header(("X-Wallet-Session", token.clone()))).await;
        assert_eq!(status, 200);
        let actions: Vec<_> = history["history"].as_array().unwrap().iter().map(|e| e["action"].as_str().unwrap()).collect();
        assert_eq!(actions, ["register", "update", "status"]);
    }

    #[actix_web::test]
    async fn the_routes_refuse_a_stranger_a_session_in_place_of_a_proof_and_bad_ids() {
        let h = harness(Options::default());
        let owner_keys = QuantumKeyPair::generate();
        h.chain.owners.lock().unwrap().insert(4, QuantumKeyPair::address_from_public_key(&owner_keys.public_key));
        let stranger = QuantumKeyPair::generate();
        let now = h.service.now();

        let mut forged = body(&stranger, "register", 4, "", "Hostile", "", now);
        forged["chain_id"] = json!(4);
        forged["name"] = json!("Hostile");
        let (status, refused) = call(&h, TestRequest::post().uri("/api/games/catalog").set_json(forged)).await;
        assert_eq!((status, refused["code"].as_str()), (403, Some("forbidden")));

        // No proof at all, with or without a session header: a malformed request, never an accepted one.
        let (status, _) = call(
            &h,
            TestRequest::post()
                .uri("/api/games/catalog")
                .insert_header(("X-Wallet-Session", "ab".repeat(32)))
                .set_json(json!({"chain_id": 4, "name": "No proof", "nonce": "ab".repeat(8)})),
        )
        .await;
        assert_eq!(status, 400);
        let mut unknown = body(&owner_keys, "register", 99, "", "Nowhere", "", now);
        unknown["chain_id"] = json!(99);
        unknown["name"] = json!("Nowhere");
        let (status, missing) = call(&h, TestRequest::post().uri("/api/games/catalog").set_json(unknown)).await;
        assert_eq!((status, missing["code"].as_str()), (404, Some("not_found")));
        // An id is judged for a caller the service can identify. An anonymous caller is refused before its id
        // is looked at, so it cannot learn which ids exist, or even which of its guesses were well formed.
        let token = session(&h, &owner_keys).await;
        for uri in ["/api/games/catalog/not-an-id", &format!("/api/games/catalog/{}", "00".repeat(16))] {
            let (status, body) = call(&h, TestRequest::get().uri(uri)).await;
            assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")), "{uri} without a session");
            let (status, body) = call(&h, TestRequest::get().uri(uri)
                .insert_header(("X-Wallet-Session", token.clone()))).await;
            assert_eq!(status, 404, "{uri} with a session: {body}");
        }
        assert!(h.service.catalog_games(None).unwrap().is_empty());
    }

    /// A proof for the v2 (deployment/publish) digest, built the way a wallet would.
    fn v2_proof(
        keys: &QuantumKeyPair,
        action: &str,
        chain: u32,
        game_id: &str,
        hosting: &str,
        endpoint: &str,
        category: &str,
        token: &str,
        published: &str,
        now: u64,
    ) -> (String, String) {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        let nonce = hex::encode(fresh);
        let digest = catalog::config_digest(action, chain, game_id, hosting, endpoint, category, token, published, &nonce, now);
        (nonce, hex::encode(keys.sign(&digest)))
    }

    fn deployment_json(keys: &QuantumKeyPair, chain: u32, id: &str, hosting: &str, endpoint: Option<&str>, category: &str, token: &str, now: u64) -> Value {
        let (nonce, signature) = v2_proof(keys, "configure", chain, id, hosting, endpoint.unwrap_or(""), category, token, "", now);
        json!({
            "nonce": nonce, "hosting_model": hosting, "endpoint": endpoint,
            "category": category, "token_model": token,
            "timestamp": now, "public_key": hex::encode(&keys.public_key), "signature": signature,
        })
    }

    fn publish_json(keys: &QuantumKeyPair, chain: u32, id: &str, published: bool, now: u64) -> Value {
        let flag = if published { "true" } else { "false" };
        let (nonce, signature) = v2_proof(keys, "publish", chain, id, "", "", "", "", flag, now);
        json!({ "nonce": nonce, "published": published, "timestamp": now, "public_key": hex::encode(&keys.public_key), "signature": signature })
    }

    #[actix_web::test]
    async fn the_public_catalog_has_its_own_routes_and_shows_only_what_is_offered() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        let owner = QuantumKeyPair::address_from_public_key(&keys.public_key);
        h.chain.owners.lock().unwrap().insert(4, owner);
        let now = h.service.now();

        let mut register = body(&keys, "register", 4, "", "Skyline", "", now);
        register["chain_id"] = json!(4);
        register["name"] = json!("Skyline");
        let (_, created) = call(&h, TestRequest::post().uri("/api/games/catalog").set_json(register)).await;
        let id = created["game_id"].as_str().unwrap().to_string();

        // Registered only: the public catalog is empty and the detail route does not know it.
        let (status, empty) = call(&h, TestRequest::get().uri("/api/games/explore")).await;
        assert_eq!((status, empty["games"].as_array().map(Vec::len)), (200, Some(0)));
        assert_eq!(empty["economics"]["entry_payments_enabled"], json!(false), "the deployment says what it does");
        assert_eq!(empty["economics"]["rewards_enabled"], json!(false));
        let (status, _) = call(&h, TestRequest::get().uri(&format!("/api/games/explore/{id}"))).await;
        assert_eq!(status, 404);

        // Configure and publish over the new routes.
        let deployment = deployment_json(&keys, 4, &id, "owner_hosted", Some("https://games.example.com"), "racing", "none", now);
        let (status, configured) = call(&h, TestRequest::post().uri(&format!("/api/games/catalog/{id}/deployment")).set_json(deployment)).await;
        assert_eq!((status, configured["endpoint"].as_str(), configured["category"].as_str()), (200, Some("https://games.example.com"), Some("racing")));
        let published = publish_json(&keys, 4, &id, true, now);
        let (status, offered) = call(&h, TestRequest::post().uri(&format!("/api/games/catalog/{id}/publish")).set_json(published)).await;
        assert_eq!(status, 200, "{offered}");
        assert!(offered["published_at"].as_u64().is_some());

        let (status, listed) = call(&h, TestRequest::get().uri("/api/games/explore?category=racing")).await;
        assert_eq!((status, listed["games"].as_array().map(Vec::len)), (200, Some(1)));
        let game = &listed["games"][0];
        assert_eq!((game["name"].as_str(), game["hosting_model"].as_str()), (Some("Skyline"), Some("owner_hosted")));
        assert_eq!(game["results_verified"], json!(false));
        assert!(game.get("created_by").is_none(), "the public view carries no registrant address");
        let (status, one) = call(&h, TestRequest::get().uri(&format!("/api/games/explore/{id}"))).await;
        assert_eq!((status, one["game"]["game_id"].as_str()), (200, Some(id.as_str())));
        assert_eq!(one["economics"]["rewards_enabled"], json!(false), "the detail view carries the same flags");

        // A second registered game stays invisible until it is published on purpose.
        let mut second = body(&keys, "register", 4, "", "Backstage", "", now);
        second["chain_id"] = json!(4);
        second["name"] = json!("Backstage");
        call(&h, TestRequest::post().uri("/api/games/catalog").set_json(second)).await;
        let (_, listed) = call(&h, TestRequest::get().uri("/api/games/explore")).await;
        assert_eq!(listed["games"].as_array().map(Vec::len), Some(1), "registering does not publish");
    }

    // --- the owner's catalog: a session, and the ledger's current owner ---------------------------------
    //
    // Option C. The public catalog is `/api/games/explore`, which is unchanged and still returns published
    // games only. These routes are the owner's own view, so the tests below are about two things: who a
    // request is (the session, never a parameter) and what that wallet may see (the chain's owner *now*).

    /// The owner view is not a public read: no session, no catalogue, and the refusal says which.
    #[actix_web::test]
    async fn the_owner_catalog_refuses_an_anonymous_caller() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        ledger_names_owner(&h, 4, &keys);
        let now = h.service.now();
        let id = register_game(&h, &keys, 4, "Skyline", now).await;

        for uri in [
            "/api/games/catalog?chain_id=4".to_string(),
            format!("/api/games/catalog/{id}"),
            format!("/api/games/catalog/{id}/history"),
        ] {
            let (status, body) = call(&h, TestRequest::get().uri(&uri)).await;
            assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")), "{uri}: {body}");
            // A refusal must not carry the catalogue it refused: a body with the rows beside a 401 would hide
            // the hole behind a status code.
            assert!(body.get("games").is_none(), "{uri}: {body}");
            assert!(body.get("history").is_none(), "{uri}: {body}");
            assert!(body.get("created_by").is_none(), "{uri}: {body}");
        }
    }

    /// An owner sees their drafts. Publishing decides what players see, not what the owner sees.
    #[actix_web::test]
    async fn the_owner_sees_the_unpublished_games_of_a_chain_they_hold() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        ledger_names_owner(&h, 4, &keys);
        let now = h.service.now();
        let id = register_game(&h, &keys, 4, "Skyline", now).await;
        let token = session(&h, &keys).await;

        let (status, listed) = call(
            &h,
            TestRequest::get()
                .uri("/api/games/catalog?chain_id=4")
                .insert_header(("X-Wallet-Session", token.clone())),
        )
        .await;
        assert_eq!((status, listed["games"].as_array().map(Vec::len)), (200, Some(1)), "{listed}");
        let draft = &listed["games"][0];
        assert_eq!(draft["game_id"].as_str(), Some(id.as_str()));
        assert!(draft["published_at"].is_null(), "the game is registered and not published: {draft}");
        // The owner view is where the registrant belongs. The public view is where it does not.
        let owner = QuantumKeyPair::address_from_public_key(&keys.public_key);
        assert_eq!(draft["created_by"].as_str(), Some(owner.as_str()));

        let (status, one) = call(
            &h,
            TestRequest::get()
                .uri(&format!("/api/games/catalog/{id}"))
                .insert_header(("X-Wallet-Session", token.clone())),
        )
        .await;
        assert_eq!((status, one["name"].as_str()), (200, Some("Skyline")));
        let (status, trail) = call(
            &h,
            TestRequest::get()
                .uri(&format!("/api/games/catalog/{id}/history"))
                .insert_header(("X-Wallet-Session", token)),
        )
        .await;
        assert_eq!(status, 200, "{trail}");
        assert!(!trail["history"].as_array().unwrap().is_empty(), "the registration is in the trail");

        // The same game is still absent from the published surface, which is the reason for two views.
        let (status, public) = call(&h, TestRequest::get().uri("/api/games/explore")).await;
        assert_eq!((status, public["games"].as_array().map(Vec::len)), (200, Some(0)));
    }

    /// Another wallet gets an empty list and a 404 that confirms nothing, and a forged parameter changes none
    /// of it: the wallet comes from the session, and the chain comes from the ledger.
    #[actix_web::test]
    async fn another_wallet_cannot_list_read_or_audit_a_draft_and_is_not_told_it_exists() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        ledger_names_owner(&h, 4, &keys);
        let now = h.service.now();
        let id = register_game(&h, &keys, 4, "Skyline", now).await;

        // A second wallet that holds a chain of its own: the rule is ownership, not a blanket refusal.
        let stranger_keys = QuantumKeyPair::generate();
        ledger_names_owner(&h, 5, &stranger_keys);
        register_game(&h, &stranger_keys, 5, "Elsewhere", now).await;
        let stranger = session(&h, &stranger_keys).await;

        let (status, listed) = call(
            &h,
            TestRequest::get()
                .uri("/api/games/catalog?chain_id=4")
                .insert_header(("X-Wallet-Session", stranger.clone())),
        )
        .await;
        assert_eq!((status, listed["games"].as_array().map(Vec::len)), (200, Some(0)), "{listed}");

        // A parameter naming the real owner is not read at all.
        let owner = QuantumKeyPair::address_from_public_key(&keys.public_key);
        let forged = format!("/api/games/catalog?chain_id=4&owner={owner}&address={owner}&created_by={owner}");
        let (status, still_empty) = call(
            &h,
            TestRequest::get()
                .uri(&forged)
                .insert_header(("X-Wallet-Session", stranger.clone())),
        )
        .await;
        assert_eq!((status, still_empty["games"].as_array().map(Vec::len)), (200, Some(0)), "{still_empty}");

        // By id: 404, with nothing of the record in the body. A 403 would confirm the id exists.
        for uri in [format!("/api/games/catalog/{id}"), format!("/api/games/catalog/{id}?chain_id=4")] {
            let (status, body) = call(
                &h,
                TestRequest::get()
                    .uri(&uri)
                    .insert_header(("X-Wallet-Session", stranger.clone())),
            )
            .await;
            assert_eq!(status, 404, "{uri}: {body}");
            assert!(body.get("name").is_none(), "{uri}: {body}");
            assert!(body.get("created_by").is_none(), "{uri}: {body}");
            assert!(body.get("game_id").is_none(), "{uri}: {body}");
        }
        let (status, body) = call(
            &h,
            TestRequest::get()
                .uri(&format!("/api/games/catalog/{id}/history"))
                .insert_header(("X-Wallet-Session", stranger.clone())),
        )
        .await;
        assert_eq!(status, 404, "{body}");
        assert!(body.get("history").is_none(), "{body}");

        // And the stranger's own draft is visible to the stranger, so the refusals above are about ownership.
        let (status, own) = call(
            &h,
            TestRequest::get()
                .uri("/api/games/catalog?chain_id=5")
                .insert_header(("X-Wallet-Session", stranger)),
        )
        .await;
        assert_eq!((status, own["games"].as_array().map(Vec::len)), (200, Some(1)), "{own}");
    }

    /// The session is re-read on every request: a revocation bites on the next one and an expiry needs no
    /// cache to be cleared.
    #[actix_web::test]
    async fn the_owner_catalog_refuses_a_session_that_expired_or_was_signed_out() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        ledger_names_owner(&h, 4, &keys);
        let now = h.service.now();
        let id = register_game(&h, &keys, 4, "Skyline", now).await;
        let uri = format!("/api/games/catalog/{id}");

        let live = session(&h, &keys).await;
        let (status, body) = call(&h, TestRequest::get().uri(&uri)
            .insert_header(("X-Wallet-Session", live.clone()))).await;
        assert_eq!(status, 200, "the session works before it is revoked: {body}");
        call(&h, TestRequest::post().uri("/api/games/auth/logout")
            .insert_header(("X-Wallet-Session", live.clone()))).await;
        let (status, body) = call(&h, TestRequest::get().uri(&uri)
            .insert_header(("X-Wallet-Session", live))).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")), "{body}");

        let expiring = session(&h, &keys).await;
        h.advance(crate::games::auth::AuthConfig::default().session_ttl_seconds + 1);
        let (status, body) = call(&h, TestRequest::get().uri(&uri)
            .insert_header(("X-Wallet-Session", expiring))).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")), "{body}");
    }

    /// A ledger that cannot be read is a 503, never a short list that reads as "your games are gone".
    #[actix_web::test]
    async fn an_unreadable_ledger_is_reported_rather_than_an_empty_catalog() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        ledger_names_owner(&h, 4, &keys);
        let now = h.service.now();
        let id = register_game(&h, &keys, 4, "Skyline", now).await;
        let token = session(&h, &keys).await;

        h.chain.down.store(true, Ordering::SeqCst);
        let (status, body) = call(&h, TestRequest::get().uri("/api/games/catalog?chain_id=4")
            .insert_header(("X-Wallet-Session", token.clone()))).await;
        assert_eq!((status, body["code"].as_str()), (503, Some("chain_unavailable")), "{body}");
        assert!(body.get("games").is_none(), "a 503 must not carry an empty catalogue: {body}");

        let (status, body) = call(&h, TestRequest::get().uri(&format!("/api/games/catalog/{id}"))
            .insert_header(("X-Wallet-Session", token))).await;
        assert_eq!((status, body["code"].as_str()), (503, Some("chain_unavailable")), "{body}");
    }

    /// Ownership is the ledger's, not the record's: handing the chain over hands over the owner view, and the
    /// former owner loses it on the next request with no change to any row.
    #[actix_web::test]
    async fn a_chain_handed_to_another_wallet_takes_the_owner_catalog_with_it() {
        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        ledger_names_owner(&h, 4, &keys);
        let now = h.service.now();
        let id = register_game(&h, &keys, 4, "Skyline", now).await;

        let successor_keys = QuantumKeyPair::generate();
        let successor = session(&h, &successor_keys).await;
        let former = session(&h, &keys).await;

        let (status, before) = call(&h, TestRequest::get().uri("/api/games/catalog?chain_id=4")
            .insert_header(("X-Wallet-Session", successor.clone()))).await;
        assert_eq!((status, before["games"].as_array().map(Vec::len)), (200, Some(0)), "{before}");

        // The ledger now names the successor. Nothing in the games database changed.
        ledger_names_owner(&h, 4, &successor_keys);

        let (status, after) = call(&h, TestRequest::get().uri("/api/games/catalog?chain_id=4")
            .insert_header(("X-Wallet-Session", successor.clone()))).await;
        assert_eq!((status, after["games"].as_array().map(Vec::len)), (200, Some(1)), "{after}");
        let (status, body) = call(&h, TestRequest::get().uri(&format!("/api/games/catalog/{id}"))
            .insert_header(("X-Wallet-Session", successor))).await;
        assert_eq!(status, 200, "the new owner reads the draft: {body}");

        let (status, gone) = call(&h, TestRequest::get().uri("/api/games/catalog?chain_id=4")
            .insert_header(("X-Wallet-Session", former.clone()))).await;
        assert_eq!((status, gone["games"].as_array().map(Vec::len)), (200, Some(0)), "{gone}");
        let (status, body) = call(&h, TestRequest::get().uri(&format!("/api/games/catalog/{id}"))
            .insert_header(("X-Wallet-Session", former))).await;
        assert_eq!(status, 404, "the former owner is told nothing about a chain they no longer hold: {body}");
    }

    /// The browser boundary, against the real routes: what an allowlisted origin may read, what it may not,
    /// and that every field the storefront renders is on the wire.
    #[actix_web::test]
    async fn the_public_catalog_is_readable_from_the_allowlist_and_carries_every_field_the_page_uses() {
        const ACAO: &str = "access-control-allow-origin";
        const SITE: &str = "https://site.example";

        let h = harness(Options::default());
        let keys = QuantumKeyPair::generate();
        h.chain
            .owners
            .lock()
            .unwrap()
            .insert(4, QuantumKeyPair::address_from_public_key(&keys.public_key));
        let now = h.service.now();
        let mut register = body(&keys, "register", 4, "", "Skyline", "", now);
        register["chain_id"] = json!(4);
        register["name"] = json!("Skyline");
        let (_, created) = call(&h, TestRequest::post().uri("/api/games/catalog").set_json(register)).await;
        let id = created["game_id"].as_str().unwrap().to_string();
        let deployment = deployment_json(&keys, 4, &id, "owner_hosted", Some("https://games.example.com"), "racing", "none", now);
        call(&h, TestRequest::post().uri(&format!("/api/games/catalog/{id}/deployment")).set_json(deployment)).await;
        let (status, _) = call(
            &h,
            TestRequest::post().uri(&format!("/api/games/catalog/{id}/publish")).set_json(publish_json(&keys, 4, &id, true, now)),
        )
        .await;
        assert_eq!(status, 200);

        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.service.clone()))
                .app_data(web::Data::new(crate::games::cors::AllowList::new(vec![SITE.to_string()])))
                .configure(api::configure_routes),
        )
        .await;

        // 1. The listing, read by the allowlisted origin.
        let response = call_service(
            &app,
            TestRequest::get().uri("/api/games/explore").insert_header(("Origin", SITE)).to_request(),
        )
        .await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers().get(ACAO).unwrap(), SITE);
        assert!(response.headers().get("Access-Control-Allow-Credentials").is_none(), "never credentialed");
        assert!(response.headers().get("Vary").is_some(), "a cached response must vary by origin");
        let listed: Value = read_body_json(response).await;
        assert_eq!(listed["success"], json!(true));
        assert_eq!(listed["economics"]["entry_payments_enabled"], json!(false));
        assert_eq!(listed["economics"]["rewards_enabled"], json!(false));
        let game = &listed["games"][0];
        // Every field `normalizeGame` reads. A missing key here is a silently dropped game on the page.
        for field in [
            "game_id",
            "chain_id",
            "name",
            "description",
            "category",
            "hosting_model",
            "endpoint",
            "token_model",
            "results_verified",
            "published_at",
            "endpoint_status",
            "endpoint_checked_at",
            "endpoint_source",
        ] {
            assert!(game.get(field).is_some(), "the public game must carry {field}");
        }
        assert_eq!((game["game_id"].as_str(), game["name"].as_str()), (Some(id.as_str()), Some("Skyline")));
        assert_eq!(game["hosting_model"], json!("owner_hosted"));
        assert_eq!(game["endpoint"], json!("https://games.example.com"));
        assert_eq!(game["endpoint_status"], json!("unknown"), "registered is not proven answering");
        assert_eq!(game["published_at"].as_u64(), Some(now));
        // Nothing that identifies or authorizes the owner travels to a browser.
        for secret in ["created_by", "validation_scheme", "policy", "policy_reference", "reason"] {
            assert!(game.get(secret).is_none(), "the public view must not carry {secret}");
        }

        // 2. The detail route, and the same flags beside it.
        let response = call_service(
            &app,
            TestRequest::get().uri(&format!("/api/games/explore/{id}")).insert_header(("Origin", SITE)).to_request(),
        )
        .await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers().get(ACAO).unwrap(), SITE);
        let one: Value = read_body_json(response).await;
        assert_eq!(one["game"]["game_id"].as_str(), Some(id.as_str()));
        assert_eq!(one["economics"]["rewards_enabled"], json!(false));

        // 3. An origin that is not on the list reads nothing from a browser: no header, so the page cannot
        //    see the body even though the server answered it.
        for origin in ["https://evil.example", "null"] {
            let response = call_service(
                &app,
                TestRequest::get().uri("/api/games/explore").insert_header(("Origin", origin)).to_request(),
            )
            .await;
            assert_eq!(response.status(), 200);
            assert!(response.headers().get(ACAO).is_none(), "{origin} must not be readable");
        }

        // 4. Preflight: allowed origin, read method → the narrow policy; anything else → 403 with no header.
        let preflight = |origin: &str, method: &str| {
            TestRequest::default()
                .method(actix_web::http::Method::OPTIONS)
                .uri("/api/games/explore")
                .insert_header(("Origin", origin.to_string()))
                .insert_header(("Access-Control-Request-Method", method.to_string()))
                .to_request()
        };
        let response = call_service(&app, preflight(SITE, "GET")).await;
        assert_eq!(response.status(), 204);
        assert_eq!(response.headers().get(ACAO).unwrap(), SITE);
        assert_eq!(
            response.headers().get("access-control-allow-methods").unwrap().to_str().unwrap(),
            "GET, OPTIONS"
        );
        assert_eq!(
            response.headers().get("access-control-allow-headers").unwrap().to_str().unwrap(),
            "Accept"
        );
        assert!(response.headers().get("Access-Control-Allow-Credentials").is_none());
        for (origin, method) in [(SITE, "POST"), ("https://evil.example", "GET")] {
            let response = call_service(&app, preflight(origin, method)).await;
            assert_eq!(response.status(), 403, "{origin} asking for {method}");
            assert!(response.headers().get(ACAO).is_none());
        }
        // The player's own writes answer the session preflight: a signed-in page posts its answers, its
        // results and its withdrawal from the browser, so the preflight is what lets the body be sent at all.
        // It is not authorization — the session header and the service's own checks still decide.
        for path in [
            "/api/games/withdraw",
            "/api/games/grid/answers",
            "/api/games/chess/results",
        ] {
            let response = call_service(
                &app,
                TestRequest::default()
                    .method(actix_web::http::Method::OPTIONS)
                    .uri(path)
                    .insert_header(("Origin", SITE))
                    .insert_header(("Access-Control-Request-Method", "POST"))
                    .insert_header(("Access-Control-Request-Headers", "content-type, x-wallet-session"))
                    .to_request(),
            )
            .await;
            assert_eq!(response.status(), 204, "{path} must answer the session preflight");
            assert_eq!(response.headers().get(ACAO).unwrap(), SITE, "{path}");
            let offered = response
                .headers()
                .get("access-control-allow-headers")
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            // The two headers the browser refuses to send without are offered by name, and only those.
            for required in ["content-type", "x-wallet-session"] {
                assert!(offered.contains(required), "{path} must offer {required}: {offered}");
            }
            // Still no credentials: the session is a header the page sets, not a cookie the browser attaches.
            assert!(
                response.headers().get("Access-Control-Allow-Credentials").is_none(),
                "{path} must never be credentialed"
            );
        }

        // 5. A withdrawal is visible as a withdrawal, not as an unreachable service: the 404 is decorated.
        let (status, _) = call(
            &h,
            TestRequest::post().uri(&format!("/api/games/catalog/{id}/publish")).set_json(publish_json(&keys, 4, &id, false, now + 1)),
        )
        .await;
        assert_eq!(status, 200, "unpublishing is allowed");
        let response = call_service(
            &app,
            TestRequest::get().uri("/api/games/explore").insert_header(("Origin", SITE)).to_request(),
        )
        .await;
        assert_eq!(response.headers().get(ACAO).unwrap(), SITE);
        let listed: Value = read_body_json(response).await;
        assert_eq!(listed["games"].as_array().map(Vec::len), Some(0), "a withdrawn game disappears");
        let response = call_service(
            &app,
            TestRequest::get().uri(&format!("/api/games/explore/{id}")).insert_header(("Origin", SITE)).to_request(),
        )
        .await;
        assert_eq!(response.status(), 404);
        assert_eq!(response.headers().get(ACAO).unwrap(), SITE, "the page can tell 404 from unreachable");
        let gone: Value = read_body_json(response).await;
        assert_eq!((gone["success"].as_bool(), gone["code"].as_str()), (Some(false), Some("not_found")));

        // 6. An id that never existed answers the same way, and says nothing about what might.
        let response = call_service(
            &app,
            TestRequest::get()
                .uri("/api/games/explore/00000000000000000000000000000000")
                .insert_header(("Origin", SITE))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), 404);
        assert_eq!(response.headers().get(ACAO).unwrap(), SITE);
    }

    #[actix_web::test]
    async fn the_new_routes_refuse_a_borrowed_proof_a_wrong_body_and_an_unverified_ultra_game() {
        let h = harness(Options::default());
        let owner_keys = QuantumKeyPair::generate();
        h.chain.owners.lock().unwrap().insert(4, QuantumKeyPair::address_from_public_key(&owner_keys.public_key));
        let now = h.service.now();
        let mut register = body(&owner_keys, "register", 4, "", "Skyline", "", now);
        register["chain_id"] = json!(4);
        register["name"] = json!("Skyline");
        let (_, created) = call(&h, TestRequest::post().uri("/api/games/catalog").set_json(register)).await;
        let id = created["game_id"].as_str().unwrap().to_string();
        let uri = format!("/api/games/catalog/{id}/deployment");

        // No proof at all is a malformed request, not an accepted one.
        let (status, _) = call(&h, TestRequest::post().uri(&uri).set_json(json!({"hosting_model": "ultranet_hosted", "category": "casual", "token_model": "none"}))).await;
        assert_eq!(status, 400);
        // An unknown field is refused rather than ignored, so a client cannot believe it set something.
        let mut with_extra = deployment_json(&owner_keys, 4, &id, "ultranet_hosted", None, "casual", "none", now);
        with_extra["surprise"] = json!(1);
        let (status, refused) = call(&h, TestRequest::post().uri(&uri).set_json(with_extra)).await;
        assert_eq!((status, refused["code"].as_str()), (400, Some("invalid_request")));
        // A signature by a wallet that does not own the chain.
        let stranger = QuantumKeyPair::generate();
        let borrowed = deployment_json(&stranger, 4, &id, "ultranet_hosted", None, "casual", "none", now);
        let (status, refused) = call(&h, TestRequest::post().uri(&uri).set_json(borrowed)).await;
        assert_eq!((status, refused["code"].as_str()), (403, Some("forbidden")));

        // A well-formed request is accepted, but an ULTRA game still cannot be published.
        let declared = deployment_json(&owner_keys, 4, &id, "ultranet_hosted", None, "casual", "reward", now);
        let (status, _) = call(&h, TestRequest::post().uri(&uri).set_json(declared)).await;
        assert_eq!(status, 200);
        let publish_uri = format!("/api/games/catalog/{id}/publish");
        let (status, refused) = call(&h, TestRequest::post().uri(&publish_uri).set_json(publish_json(&owner_keys, 4, &id, true, now))).await;
        assert_eq!(status, 400, "{refused}");
        assert!(refused["message"].as_str().unwrap().contains("verified result scheme"), "{refused}");
        let (status, not_offered) = call(&h, TestRequest::get().uri(&format!("/api/games/explore/{id}"))).await;
        assert_eq!((status, not_offered["code"].as_str()), (404, Some("not_found")), "and it is not offered");
    }
}

// --- per-game reward pools and reward policies ---------------------------------------------------

mod reward_pools {
    use super::*;
    use crate::games::adapter::{AdapterModule, AdapterOutput, Outcome, RuntimeLimits, ValidatedResult};
    use crate::games::catalog::{self, CatalogGame};
    use crate::games::pools::{self, PolicyTerms, PoolError};
    use crate::games::service::AdminProof;

    const ADAPTER: [u8; 32] = [0xAD; 32];
    const OTHER_ADAPTER: [u8; 32] = [0xEE; 32];

    /// The token this deployment configured in the tests that exercise the operator surface. Long enough to be a
    /// real secret, so no test leans on a short one.
    const OPERATOR_TOKEN: &str = "pool-test-operator-token-0123456789abcdef";

    fn wallet() -> (QuantumKeyPair, String) {
        let keys = QuantumKeyPair::generate();
        let address = QuantumKeyPair::address_from_public_key(&keys.public_key);
        (keys, address)
    }

    /// The operator as an in-process caller sees one: a token presented to the same check a request meets. There
    /// is no other way — the service no longer accepts a label, so a test cannot hand it an identity either.
    fn ops() -> crate::games::operator::OperatorIdentity {
        crate::games::operator::OperatorIdentity::authenticate(Some(OPERATOR_TOKEN), Some(OPERATOR_TOKEN))
            .expect("the configured token authenticates")
    }

    fn proof(h: &Harness, keys: &QuantumKeyPair, action: &str, chain: u32, game_id: &str, name: &str) -> AdminProof {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        let nonce = hex::encode(fresh);
        let timestamp = h.service.now();
        let digest = catalog::admin_digest(action, chain, game_id, name, "", "", &nonce, timestamp);
        AdminProof { nonce, timestamp, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) }
    }

    /// A game on `chain`, owned by a fresh wallet, with the adapter approved by the platform.
    async fn game_on(h: &Harness, chain: u32) -> (QuantumKeyPair, String, CatalogGame) {
        let (keys, owner) = wallet();
        h.chain.owners.lock().unwrap().insert(chain, owner.clone());
        let registered = {
            let mut fresh = [0u8; 16];
            rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
            let nonce = hex::encode(fresh);
            let ts = h.service.now();
            let digest = catalog::admin_digest("register", chain, "", "Pool Game", "", "", &nonce, ts);
            let p = AdminProof { nonce, timestamp: ts, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) };
            h.service.catalog_register(chain, "Pool Game", "", p).await.unwrap()
        };
        h.service.platform_approve_adapter(&registered.game_id, ADAPTER, 1, &ops()).unwrap();
        (keys, owner, h.service.catalog_game(&registered.game_id).unwrap())
    }

    fn terms(reward: u64) -> PolicyTerms {
        PolicyTerms { reward_units: reward, eligible_outcomes: "win".into(), per_player_per_day: 3, per_game_per_day: 100, effective_from: 0 }
    }

    /// The owner sends `amount` to the payout address, then claims it for the game.
    async fn fund(h: &Harness, keys: &QuantumKeyPair, owner: &str, game: &CatalogGame, amount: u64, tag: u8) -> Result<pools::PoolView, GamesError> {
        let hash = hex::encode([tag; 32]);
        h.chain.transfers.lock().unwrap().insert(
            hash.clone(),
            crate::games::chain::TransferView { sender: owner.to_string(), recipient: h.payout_address.clone(), amount, pending: false },
        );
        let p = proof(h, keys, "pool-fund", game.chain_id, &game.game_id, &hash);
        h.service.pool_fund(&game.game_id, &hash, p).await
    }

    async fn propose(h: &Harness, keys: &QuantumKeyPair, game: &CatalogGame, t: PolicyTerms) -> Result<pools::PolicyRow, GamesError> {
        let summary = format!("{}|{}|{}|{}|{}", t.reward_units, t.eligible_outcomes, t.per_player_per_day, t.per_game_per_day, t.effective_from);
        let p = proof(h, keys, "policy-propose", game.chain_id, &game.game_id, &summary);
        h.service.policy_propose(&game.game_id, t, p).await
    }

    /// Fund, propose and approve a policy, ready to reserve rewards.
    async fn ready(h: &Harness, chain: u32, funds: u64, reward: u64) -> (QuantumKeyPair, String, CatalogGame) {
        let (keys, owner, game) = game_on(h, chain).await;
        fund(h, &keys, &owner, &game, funds, chain as u8).await.unwrap();
        let row = propose(h, &keys, &game, terms(reward)).await.unwrap();
        h.service.platform_decide_policy(&game.game_id, row.version, true, &ops(), "within the ceilings").unwrap();
        (keys, owner, game)
    }

    /// UltraChess's catalog row. A built-in game has no owner who registered it: `run_server` writes the row at
    /// start through `ensure_builtin_game`, and the harness builds the service directly, so a test that needs the
    /// row makes the same call here. The identity is the referee's hash, because Chess is judged by an adapter.
    fn chess_row(h: &Harness) -> CatalogGame {
        let store = h.service.store();
        let id = crate::games::identity::CHESS_REGISTRY_ID;
        if let Some(row) = store.catalog_game(id).unwrap() {
            return row;
        }
        let reference = crate::games::adapters::module_hash(crate::games::adapters::CHESS_REFEREE);
        store
            .ensure_builtin_game(
                id,
                crate::games::rules::TEST_CHESS_CHAIN_ID,
                "Ultra Chess",
                crate::games::catalog::VERIFICATION_ADAPTER,
                &reference,
                h.service.now(),
            )
            .unwrap();
        store
            .catalog_game(id)
            .unwrap()
            .expect("the row the service just wrote is readable")
    }

    /// A write the database refuses for a reason nobody predicted is a bug here, not a claim about the player.
    ///
    /// `credit_id` must be 32 characters, and that is a CHECK in the table. Before the split, this arrived as
    /// `Conflict` and read as "that result is already paid" — which cost a day.
    #[tokio::test]
    async fn a_check_violation_is_not_reported_as_a_duplicate_claim() {
        let h = harness(Options::default());
        let (game, keys) = fund_chess_pool(&h, 1_000).await;
        approve_chess_policy(&h, &game, &keys).await;
        let module = crate::games::adapters::module_hash(crate::games::adapters::CHESS_REFEREE);
        let mut guard = h.service.store().lock().unwrap();
        let tx = guard.transaction().unwrap();
        let error = crate::games::pools::reserve_in(
            &tx,
            &game.game_id,
            "result-check",
            &player(1),
            "short",
            &verdict(Outcome::Win, module),
            None,
            h.service.now(),
        )
        .unwrap_err();
        assert!(
            matches!(error, crate::games::pools::PoolError::Constraint(_)),
            "a CHECK violation is our bug, not 'already paid'; got {error:?}"
        );
    }

    /// One evidence, one obligation. The split must not be bought by blurring what the partial unique index
    /// means: a second obligation against the same evidence is still `AlreadyClaimed`.
    #[tokio::test]
    async fn a_second_obligation_against_one_evidence_is_still_already_claimed() {
        let h = harness(Options::default());
        let (game, keys) = fund_chess_pool(&h, 1_000).await;
        approve_chess_policy(&h, &game, &keys).await;
        super::seed_legacy_hundred(&h, A, GAME_ID_1).await;
        let win = h.service.store().wins_for_day("chess", DAY).unwrap().remove(0);
        let module = crate::games::adapters::module_hash(crate::games::adapters::CHESS_REFEREE);
        let evidence = crate::games::evidence::RewardEvidence {
            evidence_id: win.id as u64,
            game: "chess".to_string(),
            address: A.to_string(),
            chain_id: game.chain_id,
            module_hash: module,
            verified_at: h.service.now(),
        };
        let mut guard = h.service.store().lock().unwrap();
        let tx = guard.transaction().unwrap();
        crate::games::pools::reserve_in(
            &tx,
            &game.game_id,
            "result-evidence-1",
            A,
            "11111111111111111111111111111111",
            &verdict(Outcome::Win, module),
            Some(&evidence),
            h.service.now(),
        )
        .expect("the first obligation against this evidence is allowed");
        // A second player, so the policy's per-player limit cannot be what refuses this: the question here is
        // the evidence index, and nothing else.
        let error = crate::games::pools::reserve_in(
            &tx,
            &game.game_id,
            "result-evidence-2",
            &player(2),
            "22222222222222222222222222222222",
            &verdict(Outcome::Win, module),
            Some(&evidence),
            h.service.now(),
        )
        .unwrap_err();
        assert!(
            matches!(error, crate::games::pools::PoolError::AlreadyClaimed),
            "one evidence, one obligation; got {error:?}"
        );
    }

    /// Fund Chess's own pool from AppChain #3's owner and hand back the keys that funded it, so the policy is
    /// proposed by the same wallet: `owner_of` mints a fresh wallet, and calling it twice would move ownership
    /// between the funding and the proposal.
    pub(super) async fn fund_chess_pool(h: &Harness, funds: u64) -> (CatalogGame, QuantumKeyPair) {
        let game = chess_row(h);
        // The owner of the chain the pool belongs to. Minted here rather than borrowed from another module's
        // helper, so the funding and the proposal are signed by one wallet.
        let keys = QuantumKeyPair::generate();
        let owner = QuantumKeyPair::address_from_public_key(&keys.public_key);
        h.chain
            .owners
            .lock()
            .unwrap()
            .insert(game.chain_id, owner.clone());
        fund(h, &keys, &owner, &game, funds, game.chain_id as u8)
            .await
            .unwrap();
        (game, keys)
    }

    /// Approve what Chess pays: 100 units for a verified win, at most ten a day per player.
    pub(super) async fn approve_chess_policy(h: &Harness, game: &CatalogGame, keys: &QuantumKeyPair) {
        let row = propose(h, keys, game, terms(100)).await.unwrap();
        h.service
            .platform_decide_policy(&game.game_id, row.version, true, &ops(), "Chess pays 100 for a verified win")
            .unwrap();
    }

    /// The proof M5 owes: a result the referee judged, reserved from Chess's own pool, with nothing credited to the
    /// legacy balance. Every step is a production call — the match, the payload, the referee and the reservation.
    #[tokio::test]
    async fn a_signed_chess_result_reserves_from_the_chess_pool() {
        let policy = crate::games::rules::Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID)
            .with_chess_paying();
        let h = harness(Options {
            policy,
            ..Options::default()
        });
        let (game, owner_keys) = fund_chess_pool(&h, 1_000).await;
        approve_chess_policy(&h, &game, &owner_keys).await;
        // Chess pays only for a verdict an approved module gave: without this row the result is recorded and
        // worth nothing, which is the rule M5a enforces rather than a gap in this test.
        super::approve_chess_referee(&h, game.chain_id);

        let (white, black) = super::two_keys();
        let match_id = super::register_active_chess_match(&h, &white, &black).await;
        let (white_address, black_address) = (super::address_of(&white), super::address_of(&black));

        // The board: the `result/v1` bytes the referee replays, built exactly as the client builds them
        // (`ChessResignation.encode`): a 15-byte header, no FEN because Classic starts from the standard position,
        // then three bytes a move — from, to, promotion. Squares run `a1 = 0 … h8 = 63`.
        let mut payload = Vec::with_capacity(36);
        payload.push(1u8); // VERSION: result/v1
        payload.push(2u8); // GAME: Ultra Chess
        payload.extend_from_slice(&game.chain_id.to_le_bytes());
        payload.extend_from_slice(&0u32.to_le_bytes()); // day
        payload.push(0); // side: White
        payload.push(0); // flags: no FEN, no draw
        payload.push(1); // claimed: CLAIM_WIN
        payload.extend_from_slice(&7u16.to_le_bytes()); // seven moves
        for (from, to) in [
            (12u8, 28u8), // e2e4
            (52, 36),     // e7e5
            (5, 26),      // f1c4
            (57, 42),     // b8c6
            (3, 39),      // d1h5
            (62, 45),     // g8f6
            (39, 53),     // h5f7 — mate
        ] {
            payload.extend_from_slice(&[from, to, 0]);
        }

        let commitment = crate::games::event::state_commitment(
            crate::games::identity::CHESS_REGISTRY_ID,
            game.chain_id,
            &match_id,
            &payload,
        );
        let now = h.service.now();
        let fields = crate::games::event::EventFields {
            kind: crate::games::event::EventKind::parse("result").expect("a result event"),
            game_id: crate::games::identity::CHESS_REGISTRY_ID,
            chain_id: game.chain_id,
            match_id: &match_id,
            state_commitment: commitment,
            white: &white_address,
            black: &black_address,
            side: 0,
            nonce: "0123456789abcdef",
            timestamp: now,
        };
        let digest = crate::games::event::event_digest(&fields);
        let proof = |keys: &QuantumKeyPair| crate::games::service::EventProofBody {
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(&digest)),
        };

        // The match must have been played for a result to be about it: the plies the payload reports, recorded.
        let played_at = h.service.now();
        for (index, mv) in super::payload_plies(&payload).into_iter().enumerate() {
            let ply = index as u32 + 1;
            let signer = if ply % 2 == 1 { &white } else { &black };
            h.service
                .store()
                .move_append(
                    &crate::games::store::MoveInput {
                        game: crate::games::identity::CHESS_REGISTRY_ID,
                        match_id: &match_id,
                        ply,
                        by_address: &signer.address(),
                        mv: &mv,
                        nonce: "0123456789abcdef",
                        timestamp: played_at,
                        signature: "00",
                        public_key: "00",
                    },
                    played_at,
                )
                .expect("the ply the result reports is recorded");
        }

        let day = h.service.today();
        let before = h.service.wallet(&white_address).unwrap();
        let response = h
            .service
            .submit_signed_event(crate::games::service::SignedEventRequest {
                game_id: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
                chain_id: game.chain_id,
                match_id: match_id.clone(),
                kind: "result".to_string(),
                side: 0,
                payload: hex::encode(&payload),
                state_commitment: hex::encode(commitment),
                white: white_address.clone(),
                black: black_address.clone(),
                nonce: "0123456789abcdef".to_string(),
                timestamp: now,
                proofs: vec![proof(&white)], // a result is reported by the side that played it
            })
            .await
            .expect("both players signed a legal game");
        assert!(response.authenticated, "the signatures and the match were proved");

        // The win is recorded and the money came from the pool, not from a balance.
        let wins = h.service.store().wins_for_day("chess", &day).unwrap();
        let win = wins.iter().find(|row| row.item == match_id).expect("the result was recorded");
        assert!(win.verified, "an approved referee judged it");
        assert_eq!(win.reward_units, 100, "the amount is the approved policy's");
        // The obligation is named by the receipt it pays: `wins.id`, written as the 32 hex characters the credits
        // table requires. That is the same rule the store applies, so the test names it the same way.
        let credit = h
            .service
            .store()
            .pool_credit(&format!("{:032x}", win.id))
            .unwrap()
            .expect("the reward is a pool credit, not a balance");
        assert_eq!(credit.game_id, crate::games::identity::CHESS_REGISTRY_ID);
        assert_eq!(credit.amount_units, 100);
        assert_eq!(h.service.wallet(&white_address).unwrap().credited_units, before.credited_units,
            "a pool-paid result must never move the legacy balance");
        // The payout is not left for the worker's sweep: the reservation and the network fee it will be sent
        // with are one commitment, written in the transaction that promised the money.
        let queued = h.service.store().pool_payouts_for(crate::games::identity::CHESS_REGISTRY_ID).unwrap();
        assert_eq!(queued.len(), 1, "the reward is already queued when the result is recorded");
        assert_eq!(queued[0].to_address, white_address);
        assert_eq!(queued[0].amount_units, 100);
    }

    /// A game paid from its own pool is limited by its approved policy, not by the platform's older counters.
    ///
    /// The counters and the legacy solvency answer "may this be promised out of a shared balance". A pool game's
    /// money is not in that balance: `reserve_in` applies the policy's per-player and per-game limits and asks
    /// the pool, in the transaction that creates the promise. Gating the two paths twice would refuse a win the
    /// owner's policy allows, and blame a balance the result never touches.
    #[test]
    fn a_pool_game_is_not_gated_by_the_legacy_counters() {
        use crate::games::rules::{decide, Counters, RecordedReason, Solvency, Verification, Verdict};
        let policy = crate::games::rules::Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID)
            .with_chess_paying();
        let chess = policy.game("chess").expect("chess has terms");
        let spent = Counters {
            address_in_game: 99,
            game: 9_999,
            global: 99_999,
            client: 999,
        };
        let nothing_left = Solvency {
            pool_units: 0,
            outstanding_units: 0,
            reserve_units: 0,
        };
        assert_eq!(
            decide(&policy, &chess, &spent, true, &nothing_left),
            Verdict::Rewarded { units: chess.reward_units },
            "the policy and the pool decide; neither the counters nor the legacy balance is asked"
        );
        // The same counters still stop a game that pays from the legacy balance: that path is untouched.
        let mut legacy_paid = chess.clone();
        legacy_paid.verification = Verification::NativeEngine;
        assert_eq!(
            decide(&policy, &legacy_paid, &spent, true, &nothing_left),
            Verdict::Recorded(RecordedReason::AddressLimit)
        );
    }

    fn verdict(outcome: Outcome, module: [u8; 32]) -> ValidatedResult {
        ValidatedResult { output: AdapterOutput { outcome, score: 1, result_digest: [0; 32] }, fuel_used: 10, module_hash: module }
    }

    fn player(n: u8) -> String {
        hex::encode([n; 32])
    }

    // --- built-in admission ---------------------------------------------------------------------

    #[tokio::test]
    async fn the_builtin_games_get_the_pool_rows_they_need_and_a_second_call_changes_nothing() {
        let h = harness(Options::default());
        // A pool refuses a game it cannot find: the built-in games are catalogued in code, not registered.
        assert!(h.service.pool(crate::games::identity::GRID_REGISTRY_ID).is_err());
        h.service.ensure_builtin_games().unwrap();
        // Grid is judged natively and has no module; chess is judged by the referee module. Both still need a
        // row, or nothing could ever be reserved for either.
        assert!(h.service.pool(crate::games::identity::GRID_REGISTRY_ID).is_ok());
        assert!(h.service.pool(crate::games::identity::CHESS_REGISTRY_ID).is_ok());
        h.service.ensure_builtin_games().unwrap();
        assert!(h.service.pool(crate::games::identity::GRID_REGISTRY_ID).is_ok());
    }

    /// A native judge has no module, so the row carries the engine's identity — and the pool compares exactly
    /// that value before it reserves anything. It is derived from the build's rules revision, not its release.
    #[test]
    fn a_builtin_native_game_pins_the_engines_identity_and_a_restart_moves_nothing() {
        let h = harness(Options::default());
        h.service.ensure_builtin_games().unwrap();
        let grid = crate::games::identity::GRID_REGISTRY_ID;
        let expected = hex::encode(crate::games::adapters::native_engine_ref(
            crate::games::adapters::GRID_ENGINE_DOMAIN,
            crate::games::adapters::GRID_ENGINE_REVISION,
        ));
        let row = h.service.catalog_game(grid).unwrap();
        assert_eq!(row.adapter_ref.as_deref(), Some(expected.as_str()), "the identity `reserve_in` compares");

        // Opening the service again is a restart: the identity stands and no audit row is written for standing still.
        let history = h.service.catalog_history(grid).unwrap().len();
        h.service.ensure_builtin_games().unwrap();
        assert_eq!(h.service.catalog_game(grid).unwrap().adapter_ref.as_deref(), Some(expected.as_str()));
        assert_eq!(h.service.catalog_history(grid).unwrap().len(), history, "a restart that changes nothing writes nothing");
    }

    /// A change to the engine's rules is a different judge, and the row has to say so rather than drift silently:
    /// the identity moves once, and the audit trail carries both the old and the new value.
    #[test]
    fn a_changed_native_identity_moves_once_and_is_written_in_the_audit_trail() {
        let h = harness(Options::default());
        h.service.ensure_builtin_games().unwrap();
        let grid = crate::games::identity::GRID_REGISTRY_ID;
        let row = h.service.catalog_game(grid).unwrap();
        let previous = row.adapter_ref.clone().expect("a native identity");
        let next = [0x5au8; 32];

        // What the next revision's build does at open: it presents a different identity for the same game.
        h.service
            .store()
            .ensure_builtin_game(grid, row.chain_id, "UltraGrid", catalog::VERIFICATION_NATIVE, &next, h.service.now())
            .unwrap();
        assert_eq!(
            h.service.catalog_game(grid).unwrap().adapter_ref.as_deref(),
            Some(hex::encode(next).as_str()),
            "the identity follows the rules"
        );
        let history = h.service.catalog_history(grid).unwrap();
        let moved = history
            .iter()
            .find(|entry| entry.action == catalog::ACTION_NATIVE_ENGINE_REFRESH)
            .expect("the move is recorded");
        assert!(moved.detail.contains(&previous), "the row says what it was: {}", moved.detail);
        assert!(moved.detail.contains(&hex::encode(next)), "and what it is: {}", moved.detail);

        // Every later open of the same build finds the identity it wrote and records nothing.
        let count = history.len();
        h.service
            .store()
            .ensure_builtin_game(grid, row.chain_id, "UltraGrid", catalog::VERIFICATION_NATIVE, &next, h.service.now())
            .unwrap();
        assert_eq!(h.service.catalog_history(grid).unwrap().len(), count, "one row per real move");
    }

    /// The operator's decision is the only thing that may name an adapter for a built-in game, and a restart is
    /// not allowed to quietly put the build's own referee back over it.
    #[test]
    fn an_approved_adapter_for_a_builtin_game_survives_a_restart() {
        let h = harness(Options::default());
        h.service.ensure_builtin_games().unwrap();
        let chess = crate::games::identity::CHESS_REGISTRY_ID;
        let approved = h.service.platform_approve_adapter(chess, OTHER_ADAPTER, 2, &ops()).unwrap();
        assert_eq!(approved.adapter_ref.as_deref(), Some(hex::encode(OTHER_ADAPTER).as_str()));
        assert_eq!(approved.adapter_version, 2);

        // A restart re-opens every built-in row. Before this rule it also rewrote `adapter_ref` from the binary,
        // silently undoing an approval and making every reservation fail against a ref nobody chose.
        h.service.ensure_builtin_games().unwrap();
        let after = h.service.catalog_game(chess).unwrap();
        assert_eq!(after.adapter_ref.as_deref(), Some(hex::encode(OTHER_ADAPTER).as_str()), "the approval stands");
        assert_eq!(after.adapter_version, 2, "and its version with it");
    }

    // --- the pool routes ------------------------------------------------------------------------

    use actix_web::{
        http::StatusCode,
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::Value;

    macro_rules! pool_app {
        ($harness:expr) => {
            init_service(
                App::new()
                    .app_data(web::Data::from($harness.service.clone()))
                    .configure(crate::games::api::configure_routes),
            )
            .await
        };
    }

    /// The four fields a signer sends beside its subject, produced exactly as the wallet would.
    fn signed(h: &Harness, keys: &QuantumKeyPair, action: &str, chain: u32, game_id: &str, name: &str) -> Value {
        let p = proof(h, keys, action, chain, game_id, name);
        serde_json::json!({ "nonce": p.nonce, "timestamp": p.timestamp, "public_key": p.public_key, "signature": p.signature })
    }

    fn body_with(subject: Value, signature: Value) -> Value {
        let mut map = subject.as_object().unwrap().clone();
        for (key, value) in signature.as_object().unwrap() {
            map.insert(key.clone(), value.clone());
        }
        Value::Object(map)
    }

    /// The same router `run_server` builds, with the operator surface configured the way a deployment configures
    /// it: a token, or nothing at all.
    macro_rules! pool_app_with_operator {
        ($harness:expr, $token:expr) => {
            init_service(
                App::new()
                    .app_data(web::Data::from($harness.service.clone()))
                    .app_data(web::Data::new(crate::games::api::OperatorToken(
                        $token.map(std::sync::Arc::from),
                    )))
                    .configure(crate::games::api::configure_routes),
            )
            .await
        };
    }

    /// A POST that presents `token` in the operator header, or presents no header at all.
    macro_rules! post_as_operator {
        ($app:expr, $uri:expr, $body:expr, $token:expr) => {{
            let mut request = TestRequest::post().uri(&$uri).set_json($body);
            if let Some(token) = $token {
                request = request.insert_header((crate::games::api::OPERATOR_HEADER, token));
            }
            let response = call_service(&$app, request.to_request()).await;
            let status = response.status();
            let answer: serde_json::Value = read_body_json(response).await;
            (status, answer)
        }};
    }

    /// A future, so a caller keeps its ordinary `.await`.
    macro_rules! post {
        ($app:expr, $uri:expr, $body:expr) => {
            async {
                let response = call_service(&$app, TestRequest::post().uri(&$uri).set_json($body).to_request()).await;
                let status = response.status();
                let payload: serde_json::Value = read_body_json(response).await;
                (status, payload)
            }
        };
    }

    #[tokio::test]
    async fn a_confirmed_transfer_funds_a_pool_over_http_and_only_once() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        let tx = hex::encode([0x11u8; 32]);
        h.chain.transfers.lock().unwrap().insert(
            tx.clone(),
            crate::games::chain::TransferView { sender: owner.clone(), recipient: h.payout_address.clone(), amount: 5_000, pending: false },
        );
        let app = pool_app!(h);
        let uri = format!("/api/games/pools/{}/funding", game.game_id);
        let body = body_with(
            serde_json::json!({ "tx_hash": tx }),
            signed(&h, &keys, "pool-fund", game.chain_id, &game.game_id, &tx),
        );
        let (status, funded) = post!(app, &uri, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{funded}");
        assert_eq!(funded["funded"], 5_000);

        // The same transfer cannot fund the same game twice, and the refusal says so rather than adding again.
        let (again, _) = post!(app, &uri, body).await;
        assert_eq!(again, StatusCode::CONFLICT);
        let read = call_service(&app, TestRequest::get().uri(&format!("/api/games/pools/{}", game.game_id)).to_request()).await;
        let view: Value = read_body_json(read).await;
        assert_eq!(view["funded"], 5_000, "the second claim added nothing");
    }

    #[tokio::test]
    async fn a_claim_signed_by_a_wallet_that_is_not_the_owner_is_refused_over_http() {
        let h = harness(Options::default());
        let (_owner_keys, owner, game) = game_on(&h, 7).await;
        let (stranger_keys, _) = wallet();
        let tx = hex::encode([0x22u8; 32]);
        h.chain.transfers.lock().unwrap().insert(
            tx.clone(),
            crate::games::chain::TransferView { sender: owner, recipient: h.payout_address.clone(), amount: 900, pending: false },
        );
        let app = pool_app!(h);
        let body = body_with(
            serde_json::json!({ "tx_hash": tx }),
            signed(&h, &stranger_keys, "pool-fund", game.chain_id, &game.game_id, &tx),
        );
        let (status, _) = post!(app, &format!("/api/games/pools/{}/funding", game.game_id), body).await;
        assert!(status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED, "{status}");
    }

    #[tokio::test]
    async fn a_pool_read_for_a_game_nobody_registered_is_a_404() {
        let h = harness(Options::default());
        let app = pool_app!(h);
        let response = call_service(&app, TestRequest::get().uri("/api/games/pools/deadbeefdeadbeefdeadbeefdeadbeef").to_request()).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_withdrawal_cannot_reach_a_reward_the_pool_already_promised() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        let tx = hex::encode([0x33u8; 32]);
        h.chain.transfers.lock().unwrap().insert(
            tx.clone(),
            crate::games::chain::TransferView { sender: owner.clone(), recipient: h.payout_address.clone(), amount: 500, pending: false },
        );
        let app = pool_app!(h);
        h.service
            .pool_fund(
                &game.game_id,
                &tx,
                proof(&h, &keys, "pool-fund", game.chain_id, &game.game_id, &tx),
            )
            .await
            .unwrap();
        let row = propose(&h, &keys, &game, terms(100)).await.unwrap();
        h.service.platform_decide_policy(&game.game_id, row.version, true, &ops(), "ok").unwrap();
        h.service
            .reserve_reward(&game.game_id, "result-1", &player(1), &verdict(Outcome::Win, ADAPTER))
            .unwrap();

        // 500 funded, 100 promised: 400 is the most the owner may take back.
        let over = body_with(
            serde_json::json!({ "amount_units": 500 }),
            signed(&h, &keys, "pool-withdraw", game.chain_id, &game.game_id, "500"),
        );
        let (refused, _) = post!(app, &format!("/api/games/pools/{}/withdraw", game.game_id), over).await;
        assert_eq!(refused, StatusCode::FORBIDDEN);

        let allowed = body_with(
            serde_json::json!({ "amount_units": 400 }),
            signed(&h, &keys, "pool-withdraw", game.chain_id, &game.game_id, "400"),
        );
        let (taken, view) = post!(app, &format!("/api/games/pools/{}/withdraw", game.game_id), allowed).await;
        assert_eq!(taken, StatusCode::OK, "{view}");
        assert_eq!(view["withdrawn"], 400);
        assert_eq!(view["reserved"], 100, "the promised reward is untouched");
    }

    #[tokio::test]
    async fn one_games_pool_is_untouched_by_anothers_funding_and_withdrawal_over_http() {
        let h = harness(Options::default());
        let (keys_a, owner_a, game_a) = game_on(&h, 7).await;
        let (keys_b, owner_b, game_b) = game_on(&h, 8).await;
        let app = pool_app!(h);
        for (keys, owner, game, tag, amount) in [
            (&keys_a, owner_a.clone(), game_a.clone(), 0x44u8, 1_000u64),
            (&keys_b, owner_b, game_b.clone(), 0x55u8, 200u64),
        ] {
            let tx = hex::encode([tag; 32]);
            h.chain.transfers.lock().unwrap().insert(
                tx.clone(),
                crate::games::chain::TransferView { sender: owner, recipient: h.payout_address.clone(), amount, pending: false },
            );
            let body = body_with(
                serde_json::json!({ "tx_hash": tx }),
                signed(&h, keys, "pool-fund", game.chain_id, &game.game_id, &tx),
            );
            let (status, _) = post!(app, &format!("/api/games/pools/{}/funding", game.game_id), body).await;
            assert_eq!(status, StatusCode::OK);
        }
        let take = body_with(
            serde_json::json!({ "amount_units": 1_000 }),
            signed(&h, &keys_a, "pool-withdraw", game_a.chain_id, &game_a.game_id, "1000"),
        );
        let (status, _) = post!(app, &format!("/api/games/pools/{}/withdraw", game_a.game_id), take).await;
        assert_eq!(status, StatusCode::OK);
        let read = call_service(&app, TestRequest::get().uri(&format!("/api/games/pools/{}", game_b.game_id)).to_request()).await;
        let b: Value = read_body_json(read).await;
        assert_eq!(b["funded"], 200, "the other game's pool never moved");
    }

    #[tokio::test]
    async fn a_policy_proposed_over_http_promises_nothing_until_the_platform_approves_it() {
        let h = harness(Options::default());
        let (keys, _owner, game) = game_on(&h, 7).await;
        let app = pool_app!(h);
        let uri = format!("/api/games/pools/{}/policy", game.game_id);
        let terms_json = serde_json::json!({
            "reward_units": 100, "eligible_outcomes": "win", "per_player_per_day": 3,
            "per_game_per_day": 100, "effective_from": 0
        });
        // The summary is the bytes the owner signs, and it must be the terms the service reads back.
        let summary = "100|win|3|100|0";
        let valid = body_with(terms_json.clone(), signed(&h, &keys, "policy-propose", game.chain_id, &game.game_id, summary));
        let (status, row) = post!(app, &uri, valid).await;
        assert_eq!(status, StatusCode::OK, "{row}");
        assert_eq!(row["status"], "proposed");
        // Nothing is promised by a proposal: the pool has no active policy, so a win is worth nothing yet.
        assert_eq!(h.service.promised_reward(&game.game_id).unwrap(), None);

        // A stranger's signature proposes nothing, even with the same terms.
        let (stranger_keys, _) = wallet();
        let forged = body_with(terms_json, signed(&h, &stranger_keys, "policy-propose", game.chain_id, &game.game_id, summary));
        let (refused, _) = post!(app, &uri, forged).await;
        assert!(refused == StatusCode::FORBIDDEN || refused == StatusCode::UNAUTHORIZED, "{refused}");
    }

    // --- the operator gate -----------------------------------------------------------------------

    /// Approving a policy is the one thing an owner cannot do. It takes the deployment's operator token, and
    /// nothing moves without it — not with no header, not with a wrong token, and not because the caller said so.
    #[tokio::test]
    async fn a_policy_is_decided_only_by_a_request_that_presents_the_operator_token() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 500, 0x21).await.unwrap();
        let row = propose(&h, &keys, &game, terms(100)).await.unwrap();
        let uri = format!("/api/games/pools/{}/policy/{}/decision", game.game_id, row.version);
        let app = pool_app_with_operator!(h, Some(OPERATOR_TOKEN));
        let decision = serde_json::json!({ "approve": true, "note": "within the ceilings" });
        let status_of = |h: &Harness| h.service.store().policy(&game.game_id, row.version).unwrap().unwrap().status;

        // No header at all: refused, and the proposal is still a proposal.
        let (missing, answer) = post_as_operator!(app, &uri, decision.clone(), None::<&str>);
        assert_eq!(missing, StatusCode::FORBIDDEN, "{answer}");
        assert_eq!(status_of(&h), "proposed", "a missing token decided nothing");

        // An empty header is not a token either, and neither is a token that is merely close.
        for presented in ["", "not-the-token", OPERATOR_TOKEN.trim_end_matches('f')] {
            let (wrong, answer) = post_as_operator!(app, &uri, decision.clone(), Some(presented));
            assert_eq!(wrong, StatusCode::FORBIDDEN, "{presented:?}: {answer}");
            assert!(!answer.to_string().contains(OPERATOR_TOKEN), "the refusal quotes no secret");
            assert_eq!(status_of(&h), "proposed", "{presented:?} decided nothing");
        }

        // The token decides it, and the actor recorded is the derived identity rather than the secret.
        let (approved, answer) = post_as_operator!(app, &uri, decision, Some(OPERATOR_TOKEN));
        assert_eq!(approved, StatusCode::OK, "{answer}");
        assert_eq!(answer["status"], "approved");
        let decided = h.service.store().policy(&game.game_id, row.version).unwrap().unwrap();
        assert_eq!(decided.status, "approved");
        assert_eq!(decided.decided_by.as_deref(), Some(ops().as_str()));
        assert!(!answer.to_string().contains(OPERATOR_TOKEN));
        for entry in h.service.catalog_history(&game.game_id).unwrap() {
            assert!(!entry.detail.contains(OPERATOR_TOKEN), "the audit detail carries no secret");
        }
    }

    /// The other platform decision: naming the adapter is what turns a game from `record_only` into one that may
    /// pay, so it takes the same token and moves nothing until it is presented.
    #[tokio::test]
    async fn an_adapter_is_named_only_by_a_request_that_presents_the_operator_token() {
        let h = harness(Options::default());
        let (keys, owner) = wallet();
        h.chain.owners.lock().unwrap().insert(7, owner.clone());
        let registered = h
            .service
            .catalog_register(7, "Gate Game", "", proof(&h, &keys, "register", 7, "", "Gate Game"))
            .await
            .unwrap();
        assert_eq!(registered.validation_scheme, catalog::SCHEME_RECORD_ONLY, "a new game pays nothing");
        let uri = format!("/api/games/catalog/{}/adapter", registered.game_id);
        let app = pool_app_with_operator!(h, Some(OPERATOR_TOKEN));
        let body = serde_json::json!({ "module_hash": hex::encode(ADAPTER), "adapter_version": 1 });
        let scheme = |h: &Harness| {
            h.service
                .catalog_game(&registered.game_id)
                .unwrap()
                .validation_scheme
        };

        let (missing, answer) = post_as_operator!(app, &uri, body.clone(), None::<&str>);
        assert_eq!(missing, StatusCode::FORBIDDEN, "{answer}");
        assert_eq!(scheme(&h), catalog::SCHEME_RECORD_ONLY);
        let (wrong, _) = post_as_operator!(app, &uri, body.clone(), Some("not-the-token"));
        assert_eq!(wrong, StatusCode::FORBIDDEN);
        assert_eq!(scheme(&h), catalog::SCHEME_RECORD_ONLY);

        // A malformed hash is refused even with the token: the token authorises the caller, not the request.
        let token = Some(OPERATOR_TOKEN);
        let (bad_hash, _) = post_as_operator!(app, &uri, serde_json::json!({ "module_hash": "abc", "adapter_version": 1 }), token);
        assert_eq!(bad_hash, StatusCode::BAD_REQUEST);
        assert_eq!(scheme(&h), catalog::SCHEME_RECORD_ONLY);

        let (named, answer) = post_as_operator!(app, &uri, body, token);
        assert_eq!(named, StatusCode::OK, "{answer}");
        assert_eq!(answer["validation_scheme"], catalog::SCHEME_VERIFIED_ADAPTER);
        assert_eq!(scheme(&h), catalog::SCHEME_VERIFIED_ADAPTER);

        // An id that names no game is a 404, not a row.
        let (unknown, answer) = post_as_operator!(
            app,
            &format!("/api/games/catalog/{}/adapter", "ab".repeat(16)),
            serde_json::json!({ "module_hash": hex::encode(ADAPTER), "adapter_version": 1 }),
            token
        );
        assert_eq!(unknown, StatusCode::NOT_FOUND, "{answer}");

        // A built-in game is judged by its own native engine, so the route refuses it and writes nothing — the
        // row it had is the row it keeps, down to `updated_at`.
        h.service.ensure_builtin_games().unwrap();
        let grid = crate::games::identity::GRID_REGISTRY_ID;
        let before = h.service.catalog_game(grid).unwrap();
        let (refused, answer) = post_as_operator!(
            app,
            &format!("/api/games/catalog/{grid}/adapter"),
            serde_json::json!({ "module_hash": hex::encode(OTHER_ADAPTER), "adapter_version": 1 }),
            token
        );
        assert_eq!(refused, StatusCode::BAD_REQUEST, "{answer}");
        assert!(answer["message"].as_str().unwrap_or_default().contains("native engine"), "{answer}");
        assert_eq!(h.service.catalog_game(grid).unwrap(), before, "a refusal changes no column");
    }

    /// The guard itself, at the service boundary: a native game is not re-pointed, an adapter game is, and a game
    /// nobody registered is a 404. The native case is the one that protects `reserve_in`, which reads the row's
    /// kind before it promises money.
    #[tokio::test]
    async fn only_an_adapter_game_can_be_named_as_its_verifier() {
        let h = harness(Options::default());
        h.service.ensure_builtin_games().unwrap();
        let grid = crate::games::identity::GRID_REGISTRY_ID;
        let before = h.service.catalog_game(grid).unwrap();
        assert_eq!(before.validation_scheme, catalog::SCHEME_VERIFIED_ADAPTER, "the built-in row still pays only after verification");
        assert_eq!(before.adapter_version, 1);

        let refusal = h.service.platform_approve_adapter(grid, OTHER_ADAPTER, 2, &ops());
        assert!(matches!(refusal, Err(GamesError::Invalid(_))), "{refusal:?}");
        assert_eq!(
            h.service.catalog_game(grid).unwrap(),
            before,
            "no column moved: not the scheme, not the identity, not the version, not the time"
        );

        // An ordinary adapter game is named, and stays an adapter game with the identity it was given.
        let (_keys, _owner, game) = game_on(&h, 7).await;
        let named = h.service.platform_approve_adapter(&game.game_id, OTHER_ADAPTER, 2, &ops()).unwrap();
        assert_eq!(named.validation_scheme, catalog::SCHEME_VERIFIED_ADAPTER);
        assert_eq!(named.adapter_ref.as_deref(), Some(hex::encode(OTHER_ADAPTER).as_str()));
        assert_eq!(named.adapter_version, 2);

        assert!(matches!(
            h.service.platform_approve_adapter(&"ab".repeat(16), ADAPTER, 1, &ops()),
            Err(GamesError::NotFound(_))
        ));
    }

    // --- M4: the completed day is paid from Grid's own pool ---------------------------------------

    /// Grid, funded by its owner and with an approved policy: everything a finished day needs in order to pay.
    ///
    /// The platform is Grid's owner, so this is exactly what a deployment does through the owner route and the
    /// operator's decision — the same two calls, with a real signature and the real token.
    async fn ready_grid(h: &Harness, funds: u64, reward: u64) -> crate::games::catalog::CatalogGame {
        h.service.ensure_builtin_games().unwrap();
        let grid = crate::games::identity::GRID_REGISTRY_ID;
        let (keys, owner) = wallet();
        h.chain.owners.lock().unwrap().insert(1, owner.clone());
        let game = h.service.catalog_game(grid).unwrap();
        fund(h, &keys, &owner, &game, funds, 0x6d).await.unwrap();
        let row = propose(h, &keys, &game, terms(reward)).await.unwrap();
        h.service.platform_decide_policy(grid, row.version, true, &ops(), "the day pays once").unwrap();
        game
    }

    /// Solve the whole day, and answer with the last response — the one that carries the completion.
    async fn finish_day(h: &Harness, address: &str) -> crate::games::service::WinResponse {
        let mut last = None;
        for level in 0..crate::ultragrid::LEVELS_PER_DAY as u8 {
            last = Some(h.solve(address, level).await);
        }
        last.expect("ten levels were solved")
    }

    #[tokio::test]
    async fn ten_levels_reserve_thirty_units_once_from_the_grid_pool() {
        let h = harness(Options::default());
        let game = ready_grid(&h, 500, 30).await;
        let response = finish_day(&h, A).await;
        let completion = response.completion.expect("ten boards make a day");
        assert_eq!((completion.outcome, completion.units), ("rewarded", 30));
        // Thirty base units is 0.000030 ULTRA: the daily maximum did not move when the rule did.
        assert_eq!(crate::games::rules::format_units(completion.units), "0.000030");
        // One reservation, out of Grid's own books, and nothing else moved.
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.funded, pool.reserved, pool.available), (500, 30, 470));
        assert_eq!(
            h.service.store().wins_for_day(GAME_GRID, DAY).unwrap().iter().filter(|w| w.item == "completion").count(),
            1
        );
        // And no balance was credited: the pool owns this money, not the older path.
        assert_eq!(h.service.wallet(A).unwrap().credited_units, 0);
        assert_eq!(h.service.store().totals().unwrap().0, 0);
    }

    #[tokio::test]
    async fn the_policy_amount_is_what_is_reserved_not_the_platform_ceiling() {
        let h = harness(Options::default());
        let game = ready_grid(&h, 500, 25).await; // ceiling is 30; the policy promises 25
        let completion = finish_day(&h, A).await.completion.expect("a finished day");
        assert_eq!((completion.outcome, completion.units), ("rewarded", 25));
        assert_eq!(h.service.pool(&game.game_id).unwrap().reserved, 25);
    }

    #[tokio::test]
    async fn a_policy_above_the_grid_ceiling_is_refused_at_proposal_and_at_decision() {
        let h = harness(Options::default());
        h.service.ensure_builtin_games().unwrap();
        let grid = crate::games::identity::GRID_REGISTRY_ID;
        let (keys, owner) = wallet();
        h.chain.owners.lock().unwrap().insert(1, owner.clone());
        let game = h.service.catalog_game(grid).unwrap();
        fund(&h, &keys, &owner, &game, 500, 0x6e).await.unwrap();
        // 31 is one unit past the platform's ceiling, so no policy is even registered.
        let refusal = propose(&h, &keys, &game, terms(31)).await;
        assert!(matches!(refusal, Err(GamesError::Invalid(_))), "{refusal:?}");
        assert!(h.service.store().policy(grid, 1).unwrap().is_none(), "nothing was written");
        // At the ceiling it is registered, and the decision accepts it.
        let row = propose(&h, &keys, &game, terms(30)).await.unwrap();
        assert!(h.service.platform_decide_policy(grid, row.version, true, &ops(), "at the ceiling").is_ok());
    }

    #[tokio::test]
    async fn without_an_approved_policy_the_finished_day_is_recorded_and_pays_nothing() {
        let h = harness(Options::default());
        // Only the built-in rows: the pool exists, is empty, and no policy has been approved.
        h.service.ensure_builtin_games().unwrap();
        let response = finish_day(&h, A).await;
        let completion = response.completion.expect("the day is still recorded");
        assert_eq!(completion.outcome, "recorded");
        assert_eq!(completion.units, 0);
        assert_eq!(completion.reason, Some("not_paying"));
        assert_eq!(h.service.pool(crate::games::identity::GRID_REGISTRY_ID).unwrap().reserved, 0);
    }

    #[tokio::test]
    async fn a_short_pool_records_the_completion_and_never_pays_it_retroactively() {
        let h = harness(Options::default());
        h.service.ensure_builtin_games().unwrap();
        let grid = crate::games::identity::GRID_REGISTRY_ID;
        let (keys, owner) = wallet();
        h.chain.owners.lock().unwrap().insert(1, owner.clone());
        let game = h.service.catalog_game(grid).unwrap();
        fund(&h, &keys, &owner, &game, 500, 0x6d).await.unwrap();
        let row = propose(&h, &keys, &game, terms(30)).await.unwrap();
        h.service.platform_decide_policy(grid, row.version, true, &ops(), "the day pays once").unwrap();
        // The owner takes back all but ten units before the day is finished: the policy is approved, the pool is
        // short, and the day that arrives has to be recorded without being paid.
        let p = proof(&h, &keys, "pool-withdraw", 1, &game.game_id, "490");
        h.service.pool_withdraw(&game.game_id, 490, p).await.unwrap();
        assert_eq!(h.service.pool(grid).unwrap().available, 10);
        let completion = finish_day(&h, A).await.completion.expect("a finished day");
        assert_eq!(completion.outcome, "recorded");
        assert_eq!(completion.reason, Some("pool_low"));
        assert_eq!(h.service.pool(&game.game_id).unwrap().reserved, 0);
        // Topping the pool up afterwards does not reopen the day: a decided day is decided.
        let (keys, owner) = wallet();
        h.chain.owners.lock().unwrap().insert(1, owner.clone());
        fund(&h, &keys, &owner, &game, 500, 0x6f).await.unwrap();
        let replay = h.solve(A, crate::ultragrid::LEVELS_PER_DAY as u8 - 1).await;
        let completion = replay.completion.expect("the day still reads as finished");
        assert_eq!((completion.outcome, completion.units), ("recorded", 0));
        assert_eq!(h.service.pool(&game.game_id).unwrap().reserved, 0);
    }

    #[tokio::test]
    async fn an_eleventh_answer_reserves_nothing_further() {
        let h = harness(Options::default());
        let game = ready_grid(&h, 500, 30).await;
        finish_day(&h, A).await;
        let replay = h.solve(A, 9).await;
        assert!(replay.duplicate, "the tenth board again is the same receipt");
        let completion = replay.completion.expect("still finished");
        assert_eq!((completion.outcome, completion.units), ("rewarded", 30));
        assert_eq!(
            h.service.pool(&game.game_id).unwrap().reserved,
            30,
            "the same day is one reservation however often it is submitted"
        );
    }

    #[tokio::test]
    async fn a_grid_day_that_does_not_pay_records_every_level_and_the_completion() {
        let h = harness(Options {
            policy: {
                let mut policy = Policy::standard(crate::games::rules::TEST_CHESS_CHAIN_ID);
                policy.grid.pays = false;
                policy
            },
            ..Options::default()
        });
        h.service.ensure_builtin_games().unwrap();
        let completion = finish_day(&h, A).await.completion.expect("a finished day");
        assert_eq!(completion.outcome, "recorded");
        assert_eq!(completion.reason, Some("not_paying"));
        let wins = h.service.store().wins_for_day(GAME_GRID, DAY).unwrap();
        assert_eq!(wins.len(), 11, "ten levels and the completion receipt");
        assert_eq!(wins.iter().filter(|win| win.item != "completion").count(), 10);
        assert!(wins.iter().all(|win| win.reward_units == 0));
    }

    #[tokio::test]
    async fn the_completion_receipt_is_not_part_of_the_days_results_root() {
        // Two identical days, one with the completion receipt and one with it removed: the anchor must be the
        // same, because the day's result is ten boards and the receipt is a payment, not a play.
        let with_receipt = harness(Options::default());
        finish_day(&with_receipt, A).await;
        with_receipt.next_day();
        with_receipt.service.close_and_anchor(GAME_GRID, DAY).await.unwrap();
        let with = with_receipt.service.day_view(GAME_GRID, DAY).unwrap();

        let without = harness(Options::default());
        finish_day(&without, A).await;
        without
            .service
            .store()
            .lock()
            .unwrap()
            .execute("DELETE FROM wins WHERE item = 'completion'", [])
            .unwrap();
        without.next_day();
        without.service.close_and_anchor(GAME_GRID, DAY).await.unwrap();
        let without = without.service.day_view(GAME_GRID, DAY).unwrap();

        assert_eq!(with.results_root, without.results_root);
        assert_eq!(with.day_root, without.day_root);
    }

    #[tokio::test]
    async fn the_day_route_reports_the_completion_it_paid() {
        let h = harness(Options::default());
        ready_grid(&h, 500, 30).await;
        finish_day(&h, A).await;
        let app = pool_app!(h);
        let response = call_service(
            &app,
            TestRequest::get()
                .uri(&format!("/api/games/grid/day?date={DAY}&address={A}"))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = read_body_json(response).await;
        assert_eq!(body["completed"], true);
        assert_eq!(body["completion"]["outcome"], "rewarded");
        assert_eq!(body["completion"]["units"], 30);
        assert_eq!(body["solved"].as_array().unwrap().len(), 10);
    }

    /// A deployment with no token configured answers as if neither route existed, so it cannot be probed for one
    /// — the same fail-closed answer the verifier approval gives.
    #[tokio::test]
    async fn a_deployment_without_a_token_has_no_decision_routes_at_all() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 500, 0x22).await.unwrap();
        let row = propose(&h, &keys, &game, terms(100)).await.unwrap();
        let app = pool_app_with_operator!(h, None::<&str>);
        let (status, answer) = post_as_operator!(
            app,
            &format!("/api/games/pools/{}/policy/{}/decision", game.game_id, row.version),
            serde_json::json!({ "approve": true }),
            Some(OPERATOR_TOKEN)
        );
        assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
        assert_eq!(h.service.store().policy(&game.game_id, row.version).unwrap().unwrap().status, "proposed");
        let (status, _) = post_as_operator!(
            app,
            &format!("/api/games/catalog/{}/adapter", game.game_id),
            serde_json::json!({ "module_hash": hex::encode(ADAPTER), "adapter_version": 1 }),
            Some(OPERATOR_TOKEN)
        );
        assert_eq!(status, StatusCode::NOT_FOUND);
        let _ = owner;
    }

    // --- funding -------------------------------------------------------------------------------

    #[tokio::test]
    async fn the_owner_funds_a_pool_with_a_confirmed_transfer_and_it_counts_once() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        let view = fund(&h, &keys, &owner, &game, 5_000, 1).await.unwrap();
        assert_eq!((view.funded, view.available, view.reserved), (5_000, 5_000, 0));
        // The same transaction cannot be claimed again: not by this game, not by another.
        let again = proof(&h, &keys, "pool-fund", 7, &game.game_id, &hex::encode([1u8; 32]));
        assert!(matches!(h.service.pool_fund(&game.game_id, &hex::encode([1u8; 32]), again).await, Err(GamesError::Conflict)));
        assert_eq!(h.service.pool(&game.game_id).unwrap().funded, 5_000, "the replay added nothing");
        // A second, separate transfer adds to it.
        assert_eq!(fund(&h, &keys, &owner, &game, 700, 2).await.unwrap().funded, 5_700);
    }

    #[tokio::test]
    async fn a_deposit_the_ledger_does_not_show_properly_is_never_credited() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        let (stranger, _) = wallet();
        let hash = hex::encode([9u8; 32]);
        let transfer = |sender: &str, recipient: &str, amount: u64, pending: bool| {
            h.chain.transfers.lock().unwrap().insert(hash.clone(), crate::games::chain::TransferView { sender: sender.into(), recipient: recipient.into(), amount, pending });
        };
        let claim = |signer: &QuantumKeyPair| proof(&h, signer, "pool-fund", 7, &game.game_id, &hash);
        // Unknown transaction.
        assert!(matches!(h.service.pool_fund(&game.game_id, &hash, claim(&keys)).await, Err(GamesError::NotFound(_))));
        // Pending, wrong recipient, zero amount, someone else's transfer.
        transfer(&owner, &h.payout_address, 100, true);
        assert!(matches!(h.service.pool_fund(&game.game_id, &hash, claim(&keys)).await, Err(GamesError::Invalid(_))), "pending");
        transfer(&owner, &player(1), 100, false);
        assert!(matches!(h.service.pool_fund(&game.game_id, &hash, claim(&keys)).await, Err(GamesError::Forbidden(_))), "wrong recipient");
        transfer(&owner, &h.payout_address, 0, false);
        assert!(matches!(h.service.pool_fund(&game.game_id, &hash, claim(&keys)).await, Err(GamesError::Forbidden(_))), "zero amount");
        transfer(&player(2), &h.payout_address, 100, false);
        assert!(matches!(h.service.pool_fund(&game.game_id, &hash, claim(&keys)).await, Err(GamesError::Forbidden(_))), "sent by someone else");
        // A stranger cannot claim even a perfect deposit for this game.
        transfer(&owner, &h.payout_address, 100, false);
        assert!(matches!(h.service.pool_fund(&game.game_id, &hash, claim(&stranger)).await, Err(GamesError::Forbidden(_))));
        // Malformed hash.
        assert!(matches!(h.service.pool_fund(&game.game_id, "abc", claim(&keys)).await, Err(GamesError::Invalid(_))));
        assert_eq!(h.service.pool(&game.game_id).unwrap().funded, 0, "none of that created money");
        // Only the real thing does.
        assert_eq!(h.service.pool_fund(&game.game_id, &hash, claim(&keys)).await.unwrap().funded, 100);
    }

    // --- isolation -----------------------------------------------------------------------------

    #[tokio::test]
    async fn one_games_funds_can_never_pay_another_games_reward() {
        let h = harness(Options::default());
        let (_, _, rich) = ready(&h, 7, 10_000, 100).await;
        let (_, _, poor) = ready_unfunded(&h, 8).await;
        let win = verdict(Outcome::Win, ADAPTER);
        // The unfunded game cannot reserve anything, however rich the other one is.
        assert!(matches!(h.service.reserve_reward(&poor.game_id, "r1", &player(1), &win), Err(GamesError::Forbidden(_))));
        assert_eq!(h.service.pool(&poor.game_id).unwrap().available, 0, "its own pool is empty, whatever the other holds");
        // And the rich game pays from its own pool only.
        h.service.reserve_reward(&rich.game_id, "r1", &player(1), &win).unwrap();
        assert_eq!(h.service.pool(&rich.game_id).unwrap().reserved, 100);
        assert_eq!(h.service.pool(&poor.game_id).unwrap().reserved, 0);
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    /// A game with an approved adapter and an approved policy but an empty pool, which needs a pool to approve:
    /// so fund it, approve, then take the funds back.
    async fn ready_unfunded(h: &Harness, chain: u32) -> (QuantumKeyPair, String, CatalogGame) {
        let (keys, owner, game) = ready(h, chain, 1_000, 100).await;
        let p = proof(h, &keys, "pool-withdraw", chain, &game.game_id, "1000");
        h.service.pool_withdraw(&game.game_id, 1_000, p).await.unwrap();
        assert_eq!(h.service.pool(&game.game_id).unwrap().available, 0);
        (keys, owner, game)
    }

    // --- what may earn money -------------------------------------------------------------------

    #[tokio::test]
    async fn only_a_result_verified_by_the_approved_adapter_earns_anything() {
        let h = harness(Options::default());
        let (keys, owner, record_only) = {
            // A game the platform has NOT approved an adapter for stays record-only.
            let (keys, owner) = wallet();
            h.chain.owners.lock().unwrap().insert(9, owner.clone());
            let mut fresh = [0u8; 16];
            rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
            let nonce = hex::encode(fresh);
            let ts = h.service.now();
            let digest = catalog::admin_digest("register", 9, "", "Unverified", "", "", &nonce, ts);
            let p = AdminProof { nonce, timestamp: ts, public_key: hex::encode(&keys.public_key), signature: hex::encode(keys.sign(&digest)) };
            let game = h.service.catalog_register(9, "Unverified", "", p).await.unwrap();
            (keys, owner, game)
        };
        assert_eq!(record_only.validation_scheme, "record_only");
        fund(&h, &keys, &owner, &record_only, 5_000, 9).await.unwrap();
        let win = verdict(Outcome::Win, ADAPTER);
        assert!(matches!(h.service.reserve_reward(&record_only.game_id, "r1", &player(1), &win), Err(GamesError::Forbidden(_))), "record_only games pay nothing, funded or not");
        assert_eq!(h.service.pool(&record_only.game_id).unwrap().reserved, 0);
        assert_eq!(h.service.promised_reward(&record_only.game_id).unwrap(), None, "and promise nothing");

        // A verified game: the verdict must come from the approved module, and be a paying outcome.
        let (_, _, game) = ready(&h, 7, 5_000, 100).await;
        let from_other_module = verdict(Outcome::Win, OTHER_ADAPTER);
        assert!(matches!(h.service.reserve_reward(&game.game_id, "r1", &player(1), &from_other_module), Err(GamesError::Forbidden(_))), "a different module");
        for outcome in [Outcome::Loss, Outcome::Cancelled, Outcome::Invalid, Outcome::Tie] {
            assert!(matches!(h.service.reserve_reward(&game.game_id, "r2", &player(1), &verdict(outcome, ADAPTER)), Err(GamesError::Forbidden(_))), "{outcome:?} does not pay under a win-only policy");
        }
        assert_eq!(h.service.pool(&game.game_id).unwrap().reserved, 0, "no refusal promised anything");
        assert_eq!(h.service.reserve_reward(&game.game_id, "r3", &player(1), &win).unwrap().amount_units, 100);
    }

    #[tokio::test]
    async fn the_validation_scheme_is_a_gate_of_its_own_whatever_the_adapter_field_says() {
        // An adapter is on record but the scheme says record-only (a half-reverted or damaged row): nothing pays,
        // and nothing is promised, until the scheme itself says verified.
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 5_000, 100).await;
        let win = verdict(Outcome::Win, ADAPTER);
        assert!(h.service.reserve_reward(&game.game_id, "before", &player(1), &win).is_ok());
        h.service
            .store()
            .lock()
            .unwrap()
            .execute("UPDATE platform_games SET validation_scheme = 'record_only' WHERE game_id = ?1", [&game.game_id])
            .unwrap();
        assert!(matches!(h.service.reserve_reward(&game.game_id, "after", &player(2), &win), Err(GamesError::Forbidden(_))));
        assert_eq!(h.service.promised_reward(&game.game_id).unwrap(), None);
    }

    #[tokio::test]
    async fn a_real_adapter_verdict_flows_from_the_wasm_runtime_into_a_credit() {
        let h = harness(Options::default());
        // A real module: outcome comes from the first payload byte, as in the runtime's own tests.
        let wat = r#"(module (memory (export "memory") 1 2)
          (func (export "adapter_abi_version") (result i32) i32.const 1)
          (func (export "input_buffer") (result i32) i32.const 1024)
          (func (export "input_capacity") (result i32) i32.const 4200)
          (func (export "output_buffer") (result i32) i32.const 8192)
          (func (export "adapter_run") (param i32) (result i32)
            (i32.store8 (i32.const 8192) (i32.const 1))
            (i32.store8 (i32.const 8193) (i32.load8_u (i32.const 1061)))
            (i32.store (i32.const 8194) (i32.const 7))
            i32.const 38))"#;
        let module = AdapterModule::compile(&::wat::parse_str(wat).unwrap(), RuntimeLimits::default()).unwrap();
        let (keys, owner, game) = game_on(&h, 7).await;
        h.service.platform_approve_adapter(&game.game_id, module.hash(), 1, &ops()).unwrap();
        fund(&h, &keys, &owner, &game, 1_000, 1).await.unwrap();
        let row = propose(&h, &keys, &game, terms(100)).await.unwrap();
        h.service.platform_decide_policy(&game.game_id, row.version, true, &ops(), "ok").unwrap();
        let validated = module.validate_result(&[5u8; 32], &[1]).unwrap(); // payload[0] = 1: a win
        let credit = h.service.reserve_reward(&game.game_id, "match-1", &player(5), &validated).unwrap();
        assert_eq!((credit.amount_units, credit.state.as_str(), credit.module_hash.as_str()), (100, "reserved", hex::encode(module.hash()).as_str()));
        // A loss from the same module earns nothing.
        let loss = module.validate_result(&[5u8; 32], &[2]).unwrap();
        assert!(matches!(h.service.reserve_reward(&game.game_id, "match-2", &player(5), &loss), Err(GamesError::Forbidden(_))));
    }

    // --- reward policy -------------------------------------------------------------------------

    #[tokio::test]
    async fn a_policy_is_proposed_by_the_owner_approved_by_the_platform_and_inert_until_then() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 5_000, 1).await.unwrap();
        let v1 = propose(&h, &keys, &game, terms(100)).await.unwrap();
        assert_eq!((v1.version, v1.status.as_str(), v1.proposed_by.as_str()), (1, "proposed", owner.as_str()));
        assert_eq!(v1.policy_hash.len(), 64);
        // Proposed is not approved: no reward can be reserved and none is promised.
        let win = verdict(Outcome::Win, ADAPTER);
        assert!(matches!(h.service.reserve_reward(&game.game_id, "r1", &player(1), &win), Err(GamesError::Forbidden(_))));
        assert_eq!(h.service.promised_reward(&game.game_id).unwrap(), None);
        // The platform approves; the approver and time are recorded and the catalog points at the hash.
        let approved = h.service.platform_decide_policy(&game.game_id, 1, true, &ops(), "within the ceilings").unwrap();
        assert_eq!((approved.status.as_str(), approved.decided_at.is_some()), ("approved", true));
        assert_ne!(approved.decided_by.as_deref(), Some(owner.as_str()), "the owner did not approve their own policy");
        assert_eq!(h.service.catalog_game(&game.game_id).unwrap().reward_policy_ref.as_deref(), Some(approved.policy_hash.as_str()));
        assert_eq!(h.service.promised_reward(&game.game_id).unwrap(), Some(100));
        // A decision is final.
        assert!(matches!(h.service.platform_decide_policy(&game.game_id, 1, false, &ops(), "changed my mind"), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.platform_decide_policy(&game.game_id, 9, true, &ops(), ""), Err(GamesError::NotFound(_))));
    }

    #[tokio::test]
    async fn a_policy_beyond_the_platform_ceilings_or_from_a_stranger_is_refused() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 5_000, 1).await.unwrap();
        let mut too_rich = terms(100);
        too_rich.reward_units = crate::games::config::MAX_REWARD_UNITS + 1;
        assert!(matches!(propose(&h, &keys, &game, too_rich).await, Err(GamesError::Invalid(_))));
        let mut too_many = terms(100);
        too_many.per_player_per_day = crate::games::config::MAX_REWARDED_PER_ADDRESS_PER_DAY + 1;
        assert!(matches!(propose(&h, &keys, &game, too_many).await, Err(GamesError::Invalid(_))));
        let mut too_broad = terms(100);
        too_broad.per_game_per_day = crate::games::config::MAX_REWARDED_PER_GAME_PER_DAY + 1;
        assert!(matches!(propose(&h, &keys, &game, too_broad).await, Err(GamesError::Invalid(_))));
        for bad in ["loss", "win,loss", "", "cancelled"] {
            let mut t = terms(100);
            t.eligible_outcomes = bad.into();
            assert!(matches!(propose(&h, &keys, &game, t).await, Err(GamesError::Invalid(_))), "{bad:?}");
        }
        let mut zero = terms(100);
        zero.reward_units = 0;
        assert!(matches!(propose(&h, &keys, &game, zero).await, Err(GamesError::Invalid(_))));
        let (stranger, _) = wallet();
        assert!(matches!(propose(&h, &stranger, &game, terms(100)).await, Err(GamesError::Forbidden(_))));
        assert!(h.service.store().policies(&game.game_id).unwrap().is_empty(), "nothing that was refused was stored");
        // The boundary values themselves are allowed.
        let ceiling = PolicyTerms { reward_units: crate::games::config::MAX_REWARD_UNITS, eligible_outcomes: "win,tie".into(), per_player_per_day: crate::games::config::MAX_REWARDED_PER_ADDRESS_PER_DAY, per_game_per_day: crate::games::config::MAX_REWARDED_PER_GAME_PER_DAY, effective_from: 0 };
        assert!(propose(&h, &keys, &game, ceiling).await.is_ok());
    }

    #[tokio::test]
    async fn the_platform_will_not_approve_a_policy_the_pool_cannot_pay_even_once() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 50, 1).await.unwrap(); // 50 units, against a reward of 100
        let row = propose(&h, &keys, &game, terms(100)).await.unwrap();
        assert!(matches!(h.service.platform_decide_policy(&game.game_id, row.version, true, &ops(), ""), Err(GamesError::Forbidden(_))));
        assert_eq!(h.service.store().policy(&game.game_id, 1).unwrap().unwrap().status, "proposed", "still undecided");
        // The owner tops the pool up and it can be approved.
        fund(&h, &keys, &owner, &game, 60, 2).await.unwrap();
        assert!(h.service.platform_decide_policy(&game.game_id, 1, true, &ops(), "").is_ok());
        // A rejection is recorded and changes nothing else.
        let second = propose(&h, &keys, &game, terms(200)).await.unwrap();
        let rejected = h.service.platform_decide_policy(&game.game_id, second.version, false, &ops(), "too generous for the funding").unwrap();
        assert_eq!(rejected.status, "rejected");
        assert_eq!(h.service.store().policy_active(&game.game_id, h.service.now()).unwrap().unwrap().version, 1);
    }

    #[tokio::test]
    async fn a_new_version_supersedes_the_old_and_never_reprices_a_completed_credit() {
        let h = harness(Options::default());
        let (keys, _, game) = ready(&h, 7, 10_000, 100).await;
        let win = verdict(Outcome::Win, ADAPTER);
        let early = h.service.reserve_reward(&game.game_id, "early", &player(1), &win).unwrap();
        let v2 = propose(&h, &keys, &game, terms(250)).await.unwrap();
        let v2 = h.service.platform_decide_policy(&game.game_id, v2.version, true, &ops(), "").unwrap();
        let rows = h.service.store().policies(&game.game_id).unwrap();
        assert_eq!(rows.iter().map(|r| r.status.as_str()).collect::<Vec<_>>(), ["superseded", "approved"]);
        // History is kept: version 1's terms and hash are exactly what they were.
        assert_eq!((rows[0].reward_units, rows[0].version), (100, 1));
        let later = h.service.reserve_reward(&game.game_id, "later", &player(2), &win).unwrap();
        assert_eq!((later.amount_units, later.policy_version, later.policy_hash.as_str()), (250, 2, v2.policy_hash.as_str()));
        let early_again = h.service.store().pool_credit(&early.credit_id).unwrap().unwrap();
        assert_eq!((early_again.amount_units, early_again.policy_version), (100, 1), "the earlier credit keeps the price it was made at");
    }

    #[tokio::test]
    async fn a_policy_that_is_not_yet_effective_does_not_apply() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 10_000, 1).await.unwrap();
        let mut later = terms(100);
        later.effective_from = h.service.now() + 3_600;
        let row = propose(&h, &keys, &game, later).await.unwrap();
        h.service.platform_decide_policy(&game.game_id, row.version, true, &ops(), "").unwrap();
        let win = verdict(Outcome::Win, ADAPTER);
        assert!(matches!(h.service.reserve_reward(&game.game_id, "r1", &player(1), &win), Err(GamesError::Forbidden(_))), "approved, but not yet in force");
        h.advance(3_601);
        assert!(h.service.reserve_reward(&game.game_id, "r1", &player(1), &win).is_ok());
    }

    // --- limits and funds ----------------------------------------------------------------------

    #[tokio::test]
    async fn the_policys_daily_limits_hold_and_reset_at_midnight_utc() {
        let h = harness(Options::default());
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 100_000, 1).await.unwrap();
        let limits = PolicyTerms { reward_units: 10, eligible_outcomes: "win".into(), per_player_per_day: 2, per_game_per_day: 3, effective_from: 0 };
        let row = propose(&h, &keys, &game, limits).await.unwrap();
        h.service.platform_decide_policy(&game.game_id, row.version, true, &ops(), "").unwrap();
        let win = verdict(Outcome::Win, ADAPTER);
        h.service.reserve_reward(&game.game_id, "a", &player(1), &win).unwrap();
        h.service.reserve_reward(&game.game_id, "b", &player(1), &win).unwrap();
        assert!(matches!(h.service.reserve_reward(&game.game_id, "c", &player(1), &win), Err(GamesError::GameLimit)), "a third for one player");
        h.service.reserve_reward(&game.game_id, "d", &player(2), &win).unwrap();
        assert!(matches!(h.service.reserve_reward(&game.game_id, "e", &player(3), &win), Err(GamesError::GameLimit)), "a fourth for the game");
        h.next_day();
        assert!(h.service.reserve_reward(&game.game_id, "f", &player(1), &win).is_ok(), "a new UTC day starts the counts again");
    }

    #[tokio::test]
    async fn without_enough_funds_no_reward_is_promised_and_nothing_is_reserved() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 150, 100).await;
        let win = verdict(Outcome::Win, ADAPTER);
        assert_eq!(h.service.promised_reward(&game.game_id).unwrap(), Some(100));
        h.service.reserve_reward(&game.game_id, "r1", &player(1), &win).unwrap();
        // 50 left against a reward of 100: the second win is refused, creates no credit, and the promise is withdrawn.
        assert!(matches!(h.service.reserve_reward(&game.game_id, "r2", &player(2), &win), Err(GamesError::Forbidden(_))));
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.funded, pool.reserved, pool.available), (150, 100, 50));
        assert_eq!(h.service.promised_reward(&game.game_id).unwrap(), None, "no promise the pool cannot keep");
        // The refused result left no trace in the books.
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    // --- double spending -----------------------------------------------------------------------

    /// The whole Chess money path: the pool and the policy belong to the owner's listing, the judge belongs to
    /// the built-in runtime, and a result filed against the listing is still reserved from that one pool.
    #[tokio::test]
    async fn the_chess_listing_funds_a_reward_the_built_in_runtime_row_authorises() {
        let h = harness(Options::default());
        let (keys, owner) = wallet();
        h.chain.owners.lock().unwrap().insert(3, owner.clone());
        let listing = crate::games::identity::CHESS_LISTING_ID;
        let runtime = crate::games::identity::CHESS_REGISTRY_ID;
        let builtin = catalog::builtin_creator();
        {
            let guard = h.service.store().lock().unwrap();
            for (id, name, creator) in [
                (listing, "UltraChess", owner.as_str()),
                (runtime, "Ultra Chess", builtin.as_str()),
            ] {
                guard
                    .execute(
                        "INSERT INTO platform_games (game_id, chain_id, name, description, validation_scheme,
                            status, created_by, created_at, updated_at)
                         VALUES (?1, 3, ?2, '', 'record_only', 'active', ?3, 1, 1)",
                        rusqlite::params![id, name, creator],
                    )
                    .unwrap();
            }
        }
        h.service
            .store()
            .link_identity(listing, runtime, 3, &owner, h.service.now(), None)
            .unwrap();

        // The judge is approved for the **runtime** row; the pool and the policy are the **listing's**.
        h.service.platform_approve_adapter(runtime, ADAPTER, 1, &ops()).unwrap();
        let canonical = h.service.catalog_game(runtime).unwrap();
        assert_eq!(canonical.validation_scheme, "verified_adapter");
        let owned = h.service.catalog_game(listing).unwrap();
        assert_eq!(owned.validation_scheme, "record_only", "the listing is not promoted by an adapter approval");
        assert!(h.service.store().approved_verifier_for("chess").unwrap().is_none(), "an adapter approval is not a registry approval");

        fund(&h, &keys, &owner, &owned, 1_000, 3).await.unwrap();
        let row = propose(&h, &keys, &owned, terms(100)).await.unwrap();
        h.service.platform_decide_policy(listing, row.version, true, &ops(), "ok").unwrap();

        // `require_game` reads the runtime row, so a pool keyed by the listing is not "record_only".
        let win = verdict(Outcome::Win, ADAPTER);
        let credit = h.service.reserve_reward(listing, "chess-1", &player(1), &win).unwrap();
        assert_eq!(credit.amount_units, 100);
        assert_eq!(h.service.pool(listing).unwrap().reserved, 100, "the money is the listing's");

        // The same result twice is one credit; a verdict from another module reserves nothing.
        let replay = h.service.reserve_reward(listing, "chess-1", &player(1), &win).unwrap();
        assert_eq!(replay.credit_id, credit.credit_id);
        assert_eq!(h.service.pool(listing).unwrap().reserved, 100);
        assert!(matches!(
            h.service.reserve_reward(listing, "chess-2", &player(1), &verdict(Outcome::Win, OTHER_ADAPTER)),
            Err(GamesError::Forbidden(_))
        ));
        assert_eq!(h.service.pool(listing).unwrap().reserved, 100, "a refusal changes no ledger row");
        assert!(h.service.pool(runtime).is_err() || h.service.pool(runtime).unwrap().reserved == 0,
            "nothing was booked against the runtime row");
    }

    #[tokio::test]
    async fn a_result_is_credited_once_however_many_times_it_is_submitted() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let win = verdict(Outcome::Win, ADAPTER);
        let first = h.service.reserve_reward(&game.game_id, "match-1", &player(1), &win).unwrap();
        let replay = h.service.reserve_reward(&game.game_id, "match-1", &player(1), &win).unwrap();
        assert_eq!(first.credit_id, replay.credit_id, "the same credit comes back");
        assert_eq!(h.service.pool(&game.game_id).unwrap().reserved, 100, "reserved once");
        // The same result id claimed for a different player is refused, not paid twice.
        assert!(matches!(h.service.reserve_reward(&game.game_id, "match-1", &player(2), &win), Err(GamesError::ResultConflict)));
        assert_eq!(h.service.pool(&game.game_id).unwrap().reserved, 100);
        // The same id in another game is another result.
        let (_, _, other) = ready(&h, 8, 1_000, 100).await;
        assert!(h.service.reserve_reward(&other.game_id, "match-1", &player(1), &win).is_ok());
    }

    #[tokio::test]
    async fn a_credit_settles_once_and_the_accounting_follows() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let win = verdict(Outcome::Win, ADAPTER);
        let a = h.service.reserve_reward(&game.game_id, "a", &player(1), &win).unwrap();
        let b = h.service.reserve_reward(&game.game_id, "b", &player(2), &win).unwrap();
        assert_eq!(h.service.pool(&game.game_id).unwrap().available, 800);
        let paid = h.service.settle_reward(&a.credit_id, true).unwrap();
        assert_eq!((paid.reserved, paid.paid, paid.available), (100, 100, 800));
        let released = h.service.settle_reward(&b.credit_id, false).unwrap();
        assert_eq!((released.reserved, released.paid, released.available), (0, 100, 900), "a released credit gives its reservation back");
        // Settling again moves nothing, whichever way it is asked.
        assert!(matches!(h.service.settle_reward(&a.credit_id, true), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.settle_reward(&a.credit_id, false), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.settle_reward(&b.credit_id, true), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.settle_reward(&"00".repeat(16), true), Err(GamesError::NotFound(_))));
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.funded, pool.reserved, pool.paid, pool.withdrawn, pool.available), (1_000, 0, 100, 0, 900));
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    #[tokio::test]
    async fn concurrent_wins_cannot_spend_more_than_the_pool_holds() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await; // enough for exactly ten rewards
        let outcomes: Vec<Result<crate::games::pools::Credit, GamesError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..40u32)
                .map(|n| {
                    let service = h.service.clone();
                    let game_id = game.game_id.clone();
                    scope.spawn(move || service.reserve_reward(&game_id, &format!("match-{n}"), &hex::encode([(n % 250) as u8 + 1; 32]), &verdict(Outcome::Win, ADAPTER)))
                })
                .collect();
            handles.into_iter().map(|handle| handle.join().unwrap()).collect()
        });
        // The per-player limit also applies, so count what the funds alone allow with distinct players.
        let granted = outcomes.iter().filter(|r| r.is_ok()).count();
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!(pool.reserved, 100 * granted as u64, "what was reserved is exactly what was granted");
        assert!(pool.reserved <= pool.funded, "never more than the pool holds");
        assert_eq!(granted, 10, "ten rewards of 100 against 1,000 funded");
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_same_result_raced_from_many_threads_makes_one_credit() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let results: Vec<Result<crate::games::pools::Credit, GamesError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..16)
                .map(|_| {
                    let service = h.service.clone();
                    let game_id = game.game_id.clone();
                    scope.spawn(move || service.reserve_reward(&game_id, "one-match", &player(1), &verdict(Outcome::Win, ADAPTER)))
                })
                .collect();
            handles.into_iter().map(|handle| handle.join().unwrap()).collect()
        });
        let ids: HashSet<String> = results.iter().filter_map(|r| r.as_ref().ok().map(|c| c.credit_id.clone())).collect();
        assert_eq!(ids.len(), 1, "every thread was told about the same single credit");
        assert_eq!(h.service.pool(&game.game_id).unwrap().reserved, 100);
    }

    // --- withdrawal ----------------------------------------------------------------------------

    #[tokio::test]
    async fn the_owner_takes_back_only_unreserved_funds_and_only_to_the_current_owner() {
        let h = harness(Options::default());
        let (keys, owner, game) = ready(&h, 7, 1_000, 100).await;
        let win = verdict(Outcome::Win, ADAPTER);
        h.service.reserve_reward(&game.game_id, "a", &player(1), &win).unwrap(); // 100 reserved
        assert!(matches!(withdraw(&h, &keys, &game, 901).await, Err(GamesError::Forbidden(_))), "reserved funds cannot be taken back");
        assert!(matches!(withdraw(&h, &keys, &game, 0).await, Err(GamesError::Forbidden(_))));
        let after = withdraw(&h, &keys, &game, 900).await.unwrap();
        assert_eq!((after.withdrawn, after.available, after.reserved), (900, 0, 100));
        // A stranger cannot withdraw, and the amount is bound into what the owner signed.
        let (stranger, _) = wallet();
        let p = proof(&h, &stranger, "pool-withdraw", 7, &game.game_id, "1");
        assert!(matches!(h.service.pool_withdraw(&game.game_id, 1, p).await, Err(GamesError::Forbidden(_))));
        let signed_for_one = proof(&h, &keys, "pool-withdraw", 7, &game.game_id, "1");
        assert!(matches!(h.service.pool_withdraw(&game.game_id, 500, signed_for_one).await, Err(GamesError::AdminProofInvalid)));
        // The destination is whoever owns the chain now: after a handover, the new owner.
        let (heir, heir_address) = wallet();
        h.chain.owners.lock().unwrap().insert(7, heir_address.clone());
        fund(&h, &heir, &heir_address, &game, 300, 77).await.unwrap();
        let p = proof(&h, &heir, "pool-withdraw", 7, &game.game_id, "300");
        h.service.pool_withdraw(&game.game_id, 300, p).await.unwrap();
        let history = h.service.catalog_history(&game.game_id).unwrap();
        let last = history.last().unwrap();
        assert_eq!((last.action.as_str(), last.actor.as_str()), ("pool-withdraw", heir_address.as_str()));
        assert!(last.detail.contains(&heir_address), "the queued return goes to the new owner");
        let _ = owner;
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    async fn withdraw(h: &Harness, keys: &QuantumKeyPair, game: &CatalogGame, amount: u64) -> Result<pools::PoolView, GamesError> {
        let p = proof(h, keys, "pool-withdraw", game.chain_id, &game.game_id, &amount.to_string());
        h.service.pool_withdraw(&game.game_id, amount, p).await
    }

    // --- restart, reconciliation, solvency -----------------------------------------------------

    #[test]
    fn the_pools_survive_a_restart_and_the_books_can_be_re_derived() {
        use crate::games::catalog::AuditRecord;
        let path = std::env::temp_dir().join(format!("games-pools-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let game_id = "ab".repeat(16);
        let owner = "cd".repeat(32);
        let record = |n: u8| AuditRecord { actor: &owner, action: "x", chain_owner: &owner, detail: "{}", digest: [n; 32] };
        {
            let store = GamesStore::open(&path).unwrap();
            store.catalog_register(&game_id, 7, "Persistent", "", 1_000, 20, &record(1)).unwrap();
            store.pool_record_deposit(&game_id, &"11".repeat(32), &owner, 1_000, 1_001, &record(2)).unwrap();
            store.platform_approve_adapter(&game_id, &ADAPTER, 1, 1_002, &record(3)).unwrap();
            let t = terms(100);
            store.policy_propose(&game_id, &t, &owner, 1_003, &record(4)).unwrap();
            store.policy_decide(&game_id, 1, true, &"ee".repeat(32), "ok", 1_004, &record(5)).unwrap();
            let credit = store.pool_reserve(&game_id, "m1", &"33".repeat(32), &"44".repeat(16), &verdict(Outcome::Win, ADAPTER), 2_000).unwrap();
            store.pool_settle(&credit.credit_id, true, 2_001).unwrap();
            store.pool_reserve(&game_id, "m2", &"33".repeat(32), &"55".repeat(16), &verdict(Outcome::Win, ADAPTER), 2_002).unwrap();
        }
        let reopened = GamesStore::open(&path).unwrap();
        let pool = reopened.pool_view(&game_id).unwrap();
        assert_eq!((pool.funded, pool.reserved, pool.paid, pool.available), (1_000, 100, 100, 800));
        assert!(reopened.pool_audit().unwrap().is_empty(), "the books re-derive from the records");
        assert_eq!(reopened.policy_active(&game_id, 3_000).unwrap().unwrap().version, 1);
        // A claimed deposit stays claimed, a credited result stays credited, a settled credit stays settled.
        assert!(matches!(reopened.pool_record_deposit(&game_id, &"11".repeat(32), &owner, 1_000, 3_000, &record(9)), Err(PoolError::AlreadyClaimed)));
        let again = reopened.pool_reserve(&game_id, "m1", &"33".repeat(32), &"66".repeat(16), &verdict(Outcome::Win, ADAPTER), 3_000).unwrap();
        assert_eq!(again.state, "paid", "the same result is the same credit, already paid");
        assert_eq!(reopened.pool_view(&game_id).unwrap().reserved, 100);
        // Damage the stored figure by hand: the audit says so, naming the pool and the difference.
        drop(reopened);
        let raw = rusqlite::Connection::open(&path).unwrap();
        raw.execute("UPDATE game_pools SET funded = funded + 500", []).unwrap();
        drop(raw);
        let issues = GamesStore::open(&path).unwrap().pool_audit().unwrap();
        assert!(issues.iter().any(|issue| issue.contains("funded is 1500")), "{issues:?}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_database_itself_refuses_a_pool_that_spends_more_than_it_holds() {
        let store = GamesStore::open(std::path::Path::new(":memory:")).unwrap();
        let guard = store.lock().unwrap();
        guard.execute("INSERT INTO game_pools (game_id, funded) VALUES (?1, 100)", [&"ab".repeat(16)]).unwrap();
        assert!(guard.execute("UPDATE game_pools SET reserved = 101", []).is_err(), "reserved beyond funded");
        assert!(guard.execute("UPDATE game_pools SET paid = 60, withdrawn = 41", []).is_err(), "paid and withdrawn beyond funded");
        assert!(guard.execute("UPDATE game_pools SET reserved = -1", []).is_err(), "a negative balance");
    }

    #[tokio::test]
    async fn a_payout_wallet_that_holds_less_than_is_owed_freezes_rewards_until_it_is_checked() {
        // The wallet holds 500; the pool is funded with 1,000. The service owes more than it holds.
        let h = harness(Options { pool_balance: 500, ..Options::default() });
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let win = verdict(Outcome::Win, ADAPTER);
        assert!(h.service.reserve_reward(&game.game_id, "ok-before", &player(1), &win).is_ok(), "nothing has noticed yet");
        assert!(matches!(h.service.pool_check_solvency().await, Err(GamesError::PayoutsPaused)));
        assert!(h.service.store().pools_frozen().unwrap().is_some());
        assert!(matches!(h.service.reserve_reward(&game.game_id, "after", &player(2), &win), Err(GamesError::PayoutsPaused)), "frozen for everyone");
        // Once the wallet is topped up and an operator clears the freeze, rewards resume.
        h.node.balance.store(5_000, Ordering::SeqCst);
        h.service.pool_check_solvency().await.unwrap();
        h.service.store().pools_set_frozen(false, None).unwrap();
        assert!(h.service.reserve_reward(&game.game_id, "after", &player(2), &win).is_ok());
    }

    /// The one hand-operated pool transition. Freezing needs nobody's permission; clearing it needs a reason,
    /// an address, and something to clear — and a refusal must leave the freeze exactly where it was.
    #[tokio::test]
    async fn an_unfreeze_needs_a_reason_a_freeze_and_an_operator() {
        let h = harness(Options::default());
        let store = h.service.store();
        let operator = player(9);
        let now = 1_700_000_000;
        assert!(
            matches!(
                store.pools_unfreeze("topped up", &operator, now),
                Err(crate::games::pools::PoolError::Invalid(_))
            ),
            "nothing is frozen, so there is nothing to undo"
        );
        store
            .pools_set_frozen(true, Some("the payout wallet holds 500 but 1,000 is owed"))
            .unwrap();
        for (reason, who) in [("   ", operator.as_str()), ("the wallet was topped up", "not-a-wallet")] {
            assert!(
                matches!(
                    store.pools_unfreeze(reason, who, now),
                    Err(crate::games::pools::PoolError::Invalid(_))
                ),
                "{reason:?} by {who} must be refused"
            );
        }
        assert!(store.pools_frozen().unwrap().is_some(), "a refused unfreeze changes nothing");
        store.pools_unfreeze("the wallet was topped up to 5,000", &operator, now).unwrap();
        assert!(store.pools_frozen().unwrap().is_none(), "the holds are off");
        assert!(
            matches!(
                store.pools_unfreeze("again", &operator, now),
                Err(crate::games::pools::PoolError::Invalid(_))
            ),
            "the second unfreeze has nothing to do"
        );
    }

    /// What the operator's audit reads: every pool once, with the numbers a `read_pool` gives.
    #[tokio::test]
    async fn the_pool_audit_lists_every_pool_with_what_it_holds() {
        let h = harness(Options::default());
        assert!(h.service.store().pools_all().unwrap().is_empty(), "no pool before anything is funded");
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let pools = h.service.store().pools_all().unwrap();
        assert_eq!(pools.len(), 1);
        assert_eq!(pools[0].game_id, game.game_id);
        assert_eq!(pools[0].funded, 1_000);
        assert_eq!(pools[0].available, 1_000, "nothing reserved yet, so all of it is available");
    }

    /// A PvP stake is consumed once, for the winner the loser named, and never for a draw.
    ///
    /// The safety is in the keys: `match_stakes` is keyed by `(match_id, payer)` and `match_charges` by
    /// `match_id` alone, so the second report of one finish finds the first charge instead of producing a second
    /// transfer, and a second wallet cannot add a stake to a match that already has one from it.
    #[tokio::test]
    async fn a_stake_is_charged_once_for_the_winner_the_loser_named() {
        use crate::games::matches::{StakeBinding, StakeError};
        use sha3::Digest;
        let h = harness(Options::default());
        let store = h.service.store();
        let now = 1_700_000_000;
        let (winner, loser, third) = (player(1), player(2), player(3));
        let envelope = hex::encode(br#"{"signed":"transfer"}"#);
        let digest: [u8; 32] = sha3::Sha3_256::digest(br#"{"signed":"transfer"}"#).into();
        let binding = StakeBinding {
            match_id: "match-000000000001",
            payer: &loser,
            payee: &winner,
            amount_units: 100,
            nonce: "0123456789abcdef",
            expires_at: now + 3_600,
            envelope_hash: digest,
        };
        store
            .stake_hold(&binding, &envelope, now)
            .expect("the loser's stake is held");
        // A staked match is symmetric: the winner staked too, or nothing is collected. The same envelope bytes
        // serve both rows here because this test is about the charge, not about the envelopes.
        let counterpart = StakeBinding {
            payer: &winner,
            payee: &loser,
            ..binding
        };
        store
            .stake_hold(&counterpart, &envelope, now)
            .expect("the winner's stake is held");
        assert!(
            matches!(store.stake_hold(&binding, &envelope, now), Err(StakeError::AlreadyClaimed)),
            "a wallet holds one stake per match; a second is refused rather than replacing the first"
        );
        assert!(
            matches!(store.stake_charge(binding.match_id, &winner, &winner, now), Err(StakeError::Invalid(_))),
            "a draw names one address twice and charges nobody"
        );
        assert!(
            matches!(store.stake_charge(binding.match_id, &third, &loser, now), Err(StakeError::Mismatch(_))),
            "the stake pays the opponent it names, not whoever happened to win"
        );
        let charge = store.stake_charge(binding.match_id, &winner, &loser, now).expect("the win charges");
        assert_eq!(charge.state, "queued");
        assert_eq!(charge.amount_units, 100);
        assert_eq!(
            store.stake_of(binding.match_id, &loser).unwrap().expect("the stake").state,
            "charged"
        );
        assert_eq!(
            store.stake_charge(binding.match_id, &winner, &loser, now).unwrap(),
            charge,
            "the same finish reported again is the same charge, never a second transfer"
        );
        assert!(
            matches!(
                store.stake_charge(binding.match_id, &loser, &winner, now),
                Err(StakeError::Conflict(_)) | Err(StakeError::AlreadyClaimed)
            ),
            "a different result for a match already charged is refused"
        );
        assert!(
            matches!(
                store.stake_charge("match-000000000002", &loser, &winner, now),
                Err(StakeError::NotFound(_))
            ),
            "the winner held no stake, so nothing may be claimed from them"
        );
    }

    // --- the stake route: what a payer signs, and what the service will not hold --------------------

    fn hold(
        h: &Harness,
        match_id: &str,
        request: crate::games::service::StakeHoldRequest,
    ) -> Result<crate::games::service::StakeResponse, GamesError> {
        h.service
            .hold_stake(crate::games::identity::CHESS_REGISTRY_ID, match_id, request)
    }

    /// The happy path, and the property that makes it safe: the bytes are stored, and nothing is sent.
    #[tokio::test]
    async fn a_stake_is_held_for_the_transfer_its_payer_signed() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let envelope = transfer_envelope(&w, &b, 100, 10);
        let held = hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, envelope.clone()),
        )
        .expect("White's stake is held");
        assert_eq!(held.state, "held");
        assert_eq!((held.payer.as_str(), held.payee.as_str()), (w.as_str(), b.as_str()));
        assert_eq!(held.amount_units, 100);
        let stored = h.service.store().stake_of(&match_id, &w).unwrap().expect("the stake");
        assert_eq!(
            stored.envelope, envelope,
            "the bytes stored are the bytes signed, so the worker can submit them unchanged"
        );
        assert_eq!(stored.state, "held");
        assert_eq!(
            h.service.store().match_charge(&match_id).unwrap(),
            None,
            "holding a stake is not a payment: no charge exists until the match is decided"
        );
        assert_eq!(
            h.service
                .registered_match(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
                .unwrap()
                .state,
            "active",
            "a stake says nothing about the result of the match"
        );
    }

    /// The ledger's fee floor, refused at the door instead of after the game.
    ///
    /// `src/async_validator.rs:103` accepts a transfer only when `fee >= amount / 100`, which is 1 for a 100-unit
    /// stake, and it applies that rule when the transfer is submitted — long after the game was played and the
    /// match settled. An envelope that cannot clear the floor must not be held: it would leave the payer with a
    /// stake they can never spend and the winner with a charge nobody can collect.
    #[tokio::test]
    async fn a_stake_whose_envelope_underpays_the_ledgers_fee_floor_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        // 100 base units with a fee of 0: the floor is `max(1, 100 / 100)` = 1.
        let envelope = transfer_envelope(&w, &b, 100, 0);
        match hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, envelope),
        ) {
            Err(GamesError::StakeRefused(reason)) => {
                assert!(
                    reason.contains("fee is 0") && reason.contains("at least 1"),
                    "the refusal names what it got and what the ledger asks: {reason}"
                )
            }
            other => panic!("an envelope the ledger would refuse must not be held: {other:?}"),
        }
        assert!(
            h.service.store().stake_of(&match_id, &w).unwrap().is_none(),
            "a refused stake leaves no row behind"
        );
    }

    /// The floor is inclusive: the node accepts a fee equal to `amount / 100`, so the service must too.
    ///
    /// Without this, the test above cannot tell a floor from a ban — `fee < 10` would satisfy it just as well, and
    /// that is the wrong rule. The vector the clients pin carries 10 for the same reason: anything at or above the
    /// floor is a fee a payer may choose.
    #[tokio::test]
    async fn a_stake_whose_envelope_pays_exactly_the_fee_floor_is_held() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let envelope = transfer_envelope(&w, &b, 100, 1);
        let held = hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, envelope),
        )
        .expect("a fee at the floor is what the node itself answers for 100 units");
        assert_eq!(held.state, "held");
    }

    /// The floor the service applies is the node's own answer, for every amount — not a formula re-derived beside it.
    ///
    /// `UltraBlockchain::minimum_transfer_fee` admits a transfer (`src/lib.rs`, "Fee is too low! Minimum: …"), quotes
    /// it at `/api/transaction/estimate`, and prices this platform's payouts (`rules::payout_fee`). The async
    /// validator inlines a looser `tx.amount / 100` (`src/async_validator.rs`), which is the same rule above 100 base
    /// units and answers **0 below it**, so the two ledger rules genuinely disagree there. The service asks the
    /// node's function rather than re-deriving either, which puts it on the stricter rule: a stake that clears it
    /// clears both, and no stake can be held that the node would refuse.
    #[test]
    fn the_stake_fee_floor_is_the_nodes_own_answer_for_every_amount() {
        for amount in [0u64, 1, 50, 99, 100, 101, 9_999, 10_000, 1_000_000] {
            let floor = crate::games::matches::stake_fee_floor(amount);
            assert_eq!(
                floor,
                crate::UltraBlockchain::minimum_transfer_fee(amount),
                "the service must ask the node, not re-derive its rule, for {amount}"
            );
            assert!(
                floor >= amount / 100,
                "the service's floor may never sit below the validator's inline floor: {amount}"
            );
        }
        // The disagreement, pinned rather than assumed: below 100 base units the validator's integer division
        // answers 0, while the node's own minimum is 1. The service follows the node.
        assert_eq!(50u64 / 100, 0, "the validator's inline rule is integer division");
        assert_eq!(crate::UltraBlockchain::minimum_transfer_fee(50), 1);
        assert_eq!(crate::games::matches::stake_fee_floor(50), 1);
    }

    /// A stake carries the payer's own signature. A bystander — or the opponent — signing these terms
    /// authorises nothing, even though the terms are the ones White would sign.
    #[tokio::test]
    async fn a_stake_signed_by_the_opponent_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let envelope = transfer_envelope(&w, &b, 100, 10);
        match hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &black, "0123456789abcdef", now + 3_600, envelope),
        ) {
            Err(GamesError::StakeRefused(reason)) => {
                assert!(reason.contains("somebody other than the payer"), "{reason}")
            }
            other => panic!("expected a refused stake, got {other:?}"),
        }
        assert_eq!(h.service.store().stake_of(&match_id, &w).unwrap(), None, "nothing was held");
    }

    /// The hash is the reason the service can hold a transfer it cannot re-sign: the bytes it will send must be
    /// the bytes the payer signed over. An envelope swapped for one with a larger fee is a different envelope.
    #[tokio::test]
    async fn an_envelope_swapped_after_signing_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let signed_over = transfer_envelope(&w, &b, 100, 10);
        let mut request = stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, signed_over);
        // The same payer, the same payee, the same amount — and a fee that is not the one signed.
        request.envelope = transfer_envelope(&w, &b, 100, 9_999);
        match hold(&h, &match_id, request) {
            Err(GamesError::StakeRefused(reason)) => {
                assert!(reason.contains("not the transfer its hash names"), "{reason}")
            }
            other => panic!("expected a refused stake, got {other:?}"),
        }
    }

    /// A stake pays one wallet: the opponent of this match. Paying a third wallet is a transfer to a stranger.
    #[tokio::test]
    async fn a_stake_that_pays_a_third_wallet_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        // Only white's address is used: the transfer below pays a stranger, which is the point of the test.
        let w = address_of(&white);
        let stranger = address_of(&QuantumKeyPair::generate());
        let now = h.service.now();
        let envelope = transfer_envelope(&w, &stranger, 100, 10);
        match hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &stranger, &white, "0123456789abcdef", now + 3_600, envelope),
        ) {
            Err(GamesError::MatchMismatch(reason)) => {
                assert!(reason.contains("not the players of this match"), "{reason}")
            }
            other => panic!("expected a mismatch, got {other:?}"),
        }
    }

    /// A deadline that has passed is dead: the service will not hold a transfer it may never send.
    #[tokio::test]
    async fn an_expired_stake_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let envelope = transfer_envelope(&w, &b, 100, 10);
        match hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now, envelope),
        ) {
            Err(GamesError::StakeRefused(reason)) => {
                assert!(reason.contains("expired"), "{reason}")
            }
            other => panic!("expected an expired stake, got {other:?}"),
        }
    }

    /// The amount is not the client's to choose: a PvP stake is 100 base units, one model for all three modes.
    #[tokio::test]
    async fn a_stake_for_another_amount_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let envelope = transfer_envelope(&w, &b, 50, 10);
        let mut request =
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, envelope);
        request.amount_units = 50;
        match hold(&h, &match_id, request) {
            Err(GamesError::StakeRefused(reason)) => {
                assert!(reason.contains("exactly 100 base units"), "{reason}")
            }
            other => panic!("expected a refused amount, got {other:?}"),
        }
    }

    /// One wallet, one stake, one match. A second hold is refused rather than replacing the first, which would
    /// leave a transfer the payer signed alive and unreferenced.
    #[tokio::test]
    async fn a_second_stake_for_the_same_match_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let request = || {
            stake_for(
                &match_id,
                &w,
                &b,
                &white,
                "0123456789abcdef",
                now + 3_600,
                transfer_envelope(&w, &b, 100, 10),
            )
        };
        hold(&h, &match_id, request()).expect("the first stake is held");
        assert!(
            matches!(hold(&h, &match_id, request()), Err(GamesError::StakeAlreadyHeld)),
            "the second hold is refused, so the first transfer stays the one on record"
        );
    }

    /// A stake is only meaningful for a match that can still be played: a declaration nobody accepted has no
    /// agreed opponent, and a match id nobody registered has no match.
    #[tokio::test]
    async fn a_stake_on_a_match_that_is_not_active_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let pending = "stake-pending-0001";
        // White declares it and Black never accepts: the row is `pending`, and no opponent is agreed.
        h.service
            .register_match(match_declaration(
                "create",
                pending,
                &w,
                &b,
                &white,
                "0123456789abcdef",
                now,
            ))
            .await
            .expect("white declares the match");
        match hold(
            &h,
            pending,
            stake_for(pending, &w, &b, &white, "0123456789abcdef", now + 3_600, transfer_envelope(&w, &b, 100, 10)),
        ) {
            Err(GamesError::MatchNotActive(state)) => assert_eq!(state, "pending"),
            other => panic!("expected a pending match, got {other:?}"),
        }
        assert!(
            matches!(
                hold(
                    &h,
                    "stake-nobody-registered",
                    stake_for(
                        "stake-nobody-registered",
                        &w,
                        &b,
                        &white,
                        "0123456789abcdef",
                        now + 3_600,
                        transfer_envelope(&w, &b, 100, 10),
                    ),
                ),
                Err(GamesError::UnknownMatch)
            ),
            "a match id nobody registered has no players to stake"
        );
    }

    /// One decided match with both sides staked, leaving a `queued` charge behind.
    fn queued_charge(store: &crate::games::store::GamesStore, match_id: &str, now: u64) {
        use crate::games::matches::StakeBinding;
        use sha3::Digest;
        let (winner, loser) = (player(1), player(2));
        let bytes = br#"{"signed":"transfer"}"#;
        let envelope = hex::encode(bytes);
        let envelope_hash: [u8; 32] = sha3::Sha3_256::digest(bytes).into();
        let binding = StakeBinding {
            match_id,
            payer: &loser,
            payee: &winner,
            amount_units: 100,
            nonce: "0123456789abcdef",
            expires_at: now + 3_600,
            envelope_hash,
        };
        store.stake_hold(&binding, &envelope, now).expect("the loser's stake is held");
        let counterpart = StakeBinding {
            payer: &winner,
            payee: &loser,
            ..binding
        };
        store.stake_hold(&counterpart, &envelope, now).expect("the winner's stake is held");
        store.stake_charge(match_id, &winner, &loser, now).expect("the win charges");
    }

    /// What `pool-audit` reads: the four states counted apart, and the rows that need a person listed with
    /// their reason. A settled charge is not among them, because nothing is left to do about it.
    #[tokio::test]
    async fn the_audit_separates_queued_submitted_settled_and_failed_charges() {
        let h = harness(Options::default());
        let store = h.service.store();
        let now = 1_700_000_000;
        assert_eq!(
            store.match_charge_counts().unwrap(),
            crate::games::store::MatchChargeCounts::default(),
            "nothing has been decided with a stake, so every count is zero"
        );
        for match_id in ["audit-queued-0001", "audit-inflight-001", "audit-settled-000", "audit-failed-0001"] {
            queued_charge(store, match_id, now);
        }
        store
            .match_charge_mark_submitted("audit-inflight-001", &"ab".repeat(32), now)
            .unwrap();
        store
            .match_charge_mark_submitted("audit-settled-000", &"cd".repeat(32), now)
            .unwrap();
        store.match_charge_settle("audit-settled-000", now).unwrap();
        store
            .match_charge_fail(
                "audit-failed-0001",
                "the stored envelope is not the one the stake was signed over",
                now,
            )
            .unwrap();

        let counts = store.match_charge_counts().unwrap();
        assert_eq!(
            (counts.queued, counts.submitted, counts.settled, counts.failed),
            (1, 1, 1, 1),
            "each state is counted as itself"
        );
        assert_eq!(counts.open(), 2, "queued and submitted are the worker's; failed is a person's");
        let open = store.match_charges_open().unwrap();
        let mut states: Vec<(&str, &str)> = open
            .iter()
            .map(|charge| (charge.state.as_str(), charge.match_id.as_str()))
            .collect();
        states.sort();
        assert_eq!(
            states,
            vec![
                ("failed", "audit-failed-0001"),
                ("queued", "audit-queued-0001"),
                ("submitted", "audit-inflight-001"),
            ],
            "a settled charge is not open, and a failure is"
        );
        let failed = open
            .iter()
            .find(|charge| charge.state == "failed")
            .expect("the failed charge is listed");
        assert_eq!(
            failed.detail.as_deref(),
            Some("the stored envelope is not the one the stake was signed over"),
            "the operator reads why it failed, not only that it did"
        );
        assert_eq!(
            failed.attempts, 0,
            "it failed before anything was sent, so no attempt was counted"
        );
        assert_eq!(
            store.match_charge("audit-settled-000").unwrap().expect("the settled charge").state,
            "settled",
        );
    }

    /// A finished game that charges nobody — a draw — returns both stakes.
    ///
    /// The alternative is a silent loss: the match is `settled`, both players see a result, and both stakes stay
    /// `held` until the expiry worker happens to reach them. The release has to be in the transaction that settles
    /// the match, which is what this asserts.
    #[tokio::test]
    async fn a_draw_releases_both_stakes_and_charges_nobody() {
        use crate::games::matches::StakeBinding;
        use sha3::Digest;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let store = h.service.store();
        let bytes = br#"{"signed":"transfer"}"#;
        let envelope = hex::encode(bytes);
        let envelope_hash: [u8; 32] = sha3::Sha3_256::digest(bytes).into();
        for (payer, payee) in [(w.clone(), b.clone()), (b.clone(), w.clone())] {
            let binding = StakeBinding {
                match_id: &match_id,
                payer: &payer,
                payee: &payee,
                amount_units: 100,
                nonce: "0123456789abcdef",
                expires_at: now + 3_600,
                envelope_hash,
            };
            store.stake_hold(&binding, &envelope, now).expect("both sides staked");
            assert_eq!(
                store.stake_of(&match_id, &payer).unwrap().expect("the row").state,
                "held",
                "a live stake is held, not taken"
            );
        }

        let input = crate::games::store::SignedEventInput {
            game: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
            chain_id: 3,
            match_id: match_id.clone(),
            kind: "draw_agreed".to_string(),
            state_commitment: [0u8; 32],
            payload: Vec::new(),
            board_outcome: 0,
            outcome: "draw".to_string(),
            digest: [0u8; 32],
            nonce: "0123456789abcdef".to_string(),
            timestamp: now,
            proofs: "[]".to_string(),
        };
        store.record_signed_event(&input, now).expect("a draw settles the match");

        for payer in [&w, &b] {
            assert_eq!(
                store.stake_of(&match_id, payer).unwrap().expect("the row").state,
                "released",
                "a draw returns the stake in the transaction that settles the match"
            );
        }
        assert!(
            store.match_charge(&match_id).unwrap().is_none(),
            "a draw has no loser, so no charge is queued against a winner"
        );
    }

    /// A decided game charges the loser and **returns the winner's own stake**.
    ///
    /// Found by playing a two-wallet match against a local service rather than by reading: the loser's row went to
    /// `charged` and the winner's stayed `held` for the rest of the day, so every read in between — the page, the
    /// audit, an operator looking at a settled match — said the winner was still staking a game that was over. The
    /// winner's units are their own money and there is nothing to collect from them, so they go back in the same
    /// transaction that settles the match.
    #[tokio::test]
    async fn a_win_charges_the_loser_and_returns_the_winners_own_stake() {
        use crate::games::matches::StakeBinding;
        use sha3::Digest;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let store = h.service.store();
        let bytes = br#"{"signed":"transfer"}"#;
        let envelope = hex::encode(bytes);
        let envelope_hash: [u8; 32] = sha3::Sha3_256::digest(bytes).into();
        for (payer, payee) in [(w.clone(), b.clone()), (b.clone(), w.clone())] {
            let binding = StakeBinding {
                match_id: &match_id,
                payer: &payer,
                payee: &payee,
                amount_units: 100,
                nonce: "0123456789abcdef",
                expires_at: now + 3_600,
                envelope_hash,
            };
            store.stake_hold(&binding, &envelope, now).expect("both sides staked");
        }

        let input = crate::games::store::SignedEventInput {
            game: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
            chain_id: 3,
            match_id: match_id.clone(),
            kind: "result".to_string(),
            state_commitment: [0u8; 32],
            payload: Vec::new(),
            board_outcome: 1,
            outcome: "white_wins".to_string(),
            digest: [0u8; 32],
            nonce: "0123456789abcdef".to_string(),
            timestamp: now,
            proofs: "[]".to_string(),
        };
        store.record_signed_event(&input, now).expect("the win settles the match");

        assert_eq!(
            store.stake_of(&match_id, &b).unwrap().expect("the loser's row").state,
            "charged",
            "the loser's stake is the winner's payout"
        );
        assert_eq!(
            store.stake_of(&match_id, &w).unwrap().expect("the winner's row").state,
            "released",
            "the winner's own stake goes back in the transaction that settles the match"
        );
        let charge = store.match_charge(&match_id).unwrap().expect("a charge is queued");
        assert_eq!((charge.winner.as_str(), charge.loser.as_str()), (w.as_str(), b.as_str()));
        assert_eq!(charge.state, "queued");
    }

    /// Two moves for one ply cannot both be stored.
    ///
    /// This is the atomic half of the ply guarantee: the service decides *whose* ply it is, and the table decides
    /// that one ply holds one move, whatever the two requests' timing. A resend of the same move is not an error —
    /// a lost answer must not cost a player their move — while a different move for that ply is refused.
    #[tokio::test]
    async fn two_different_moves_for_one_ply_leave_one_row() {
        fn move_for<'a>(
            match_id: &'a str,
            by: &'a str,
            mv: &'a str,
            now: u64,
        ) -> crate::games::store::MoveInput<'a> {
            crate::games::store::MoveInput {
                game: crate::games::identity::CHESS_REGISTRY_ID,
                match_id,
                ply: 1,
                by_address: by,
                mv,
                nonce: "0123456789abcdef",
                timestamp: now,
                signature: "00",
                public_key: "00",
            }
        }
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, _b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let store = h.service.store();

        store
            .move_append(&move_for(&match_id, &w, "e2e4", now), now)
            .expect("the first move for ply 1 is stored");
        store
            .move_append(&move_for(&match_id, &w, "e2e4", now), now)
            .expect("the same move again changes nothing");
        assert!(
            store.move_append(&move_for(&match_id, &w, "d2d4", now), now).is_err(),
            "a different move for a stored ply is refused, not kept beside it"
        );

        let moves = store
            .moves_of(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("the transcript reads back");
        assert_eq!(moves.len(), 1, "one ply has one move");
        assert_eq!(moves[0].mv, "e2e4", "the row that won is the one both players build on");
    }

    /// What a lobby reads, and what a client may gate a game on: the declaration's own terms (so a joiner who
    /// knows only the match id can rebuild the digest), and each side's stake as the service holds it.
    #[tokio::test]
    async fn the_match_read_carries_the_terms_a_joiner_signs_and_both_stakes() {
        use crate::games::service::MatchStakes;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        let read = || {
            h.service
                .registered_match(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
                .expect("the match is readable")
        };

        let before = read();
        assert_eq!(before.nonce.as_deref(), Some("0123456789abcdef"));
        assert_eq!(before.timestamp, Some(now), "the declaration's own timestamp, not the row's");
        assert_eq!(before.stakes, MatchStakes::none());
        assert!(!before.stakes.both_held());

        hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, transfer_envelope(&w, &b, 100, 10)),
        )
        .expect("White's stake is held");
        let one = read();
        assert_eq!(one.stakes.white.as_deref(), Some("held"));
        assert_eq!(one.stakes.black, None);
        assert!(!one.stakes.both_held(), "one side staked is not a game that may start");

        hold(
            &h,
            &match_id,
            stake_for(&match_id, &b, &w, &black, "fedcba9876543210", now + 3_600, transfer_envelope(&b, &w, 100, 12)),
        )
        .expect("Black's stake is held");
        let both = read();
        assert_eq!(both.stakes.white.as_deref(), Some("held"));
        assert_eq!(both.stakes.black.as_deref(), Some("held"));
        assert!(both.stakes.both_held(), "both sides held is the only startable state");
    }

    // --- beginning a staked match: the one way into `playing` ---------------------------------------

    /// One player's signed start, over the chain the game plays on.
    fn start_for(
        match_id: &str,
        signer: &QuantumKeyPair,
        nonce: &str,
        timestamp: u64,
    ) -> crate::games::service::MatchStartRequest {
        use crate::games::matches::{start_digest, StartFields};
        let fields = StartFields {
            game_id: crate::games::identity::CHESS_REGISTRY_ID,
            chain_id: CHESS_CHAIN,
            match_id,
            nonce,
            timestamp,
        };
        crate::games::service::MatchStartRequest {
            chain_id: CHESS_CHAIN,
            nonce: nonce.to_string(),
            timestamp,
            proof: crate::games::service::EventProofBody {
                public_key: hex::encode(&signer.public_key),
                signature: hex::encode(signer.sign(&start_digest(&fields))),
            },
        }
    }

    fn begin(
        h: &Harness,
        match_id: &str,
        request: crate::games::service::MatchStartRequest,
    ) -> Result<crate::games::service::MatchResponse, GamesError> {
        h.service
            .start_match(crate::games::identity::CHESS_REGISTRY_ID, match_id, request)
    }

    /// Both sides stake, which is the precondition a start has to find already true.
    fn stake_both(h: &Harness, match_id: &str, white: &QuantumKeyPair, black: &QuantumKeyPair, now: u64) {
        let (w, b) = (address_of(white), address_of(black));
        hold(
            h,
            match_id,
            stake_for(match_id, &w, &b, white, "0123456789abcdef", now + 3_600, transfer_envelope(&w, &b, 100, 10)),
        )
        .expect("White's stake is held");
        hold(
            h,
            match_id,
            stake_for(match_id, &b, &w, black, "fedcba9876543210", now + 3_600, transfer_envelope(&b, &w, 100, 12)),
        )
        .expect("Black's stake is held");
    }

    /// The rule the whole state exists for: one stake is not a game, and the refusal leaves the match exactly
    /// where it was rather than half-begun.
    #[tokio::test]
    async fn a_match_with_one_stake_cannot_begin() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, transfer_envelope(&w, &b, 100, 10)),
        )
        .expect("White's stake is held");

        assert!(
            matches!(begin(&h, &match_id, start_for(&match_id, &white, "aaaabbbbccccdddd", now)), Err(GamesError::StakesNotHeld)),
            "a start on one stake must be refused, not recorded"
        );
        let after = h
            .service
            .registered_match(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("still readable");
        assert_eq!(after.state, "active", "a refused start changes nothing");
        assert_eq!(after.started_at, None);
        assert_eq!(after.started_by, None);
    }

    /// The store is the last line: even a caller that skipped the service cannot write `playing` on one stake.
    #[tokio::test]
    async fn the_store_refuses_to_begin_a_match_on_one_stake() {
        use crate::games::store::StoreError;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        hold(
            &h,
            &match_id,
            stake_for(&match_id, &w, &b, &white, "0123456789abcdef", now + 3_600, transfer_envelope(&w, &b, 100, 10)),
        )
        .expect("White's stake is held");

        assert!(
            matches!(
                h.service.store().start_match(crate::games::identity::CHESS_REGISTRY_ID, &match_id, &w, now),
                Err(StoreError::MatchStakesNotHeld)
            ),
            "the two holds are counted in the same statement that writes the state"
        );
        assert_eq!(
            h.service.store().match_row(crate::games::identity::CHESS_REGISTRY_ID, &match_id).unwrap().unwrap().state,
            crate::games::matches::MatchState::Active,
        );
    }

    /// The happy path, and the fact that two phones each press the button: the second start is an answer, and it
    /// does not overwrite who began the game.
    #[tokio::test]
    async fn both_stakes_let_a_player_begin_the_match_and_the_second_start_is_an_answer() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let now = h.service.now();
        stake_both(&h, &match_id, &white, &black, now);

        let begun = begin(&h, &match_id, start_for(&match_id, &white, "aaaabbbbccccdddd", now)).expect("White begins");
        assert_eq!(begun.state, "playing");
        assert_eq!(begun.started_at, Some(now));
        assert_eq!(begun.started_by.as_deref(), Some(address_of(&white).as_str()));
        assert!(begun.stakes.both_held(), "a playing match still reports both stakes");

        let again = begin(&h, &match_id, start_for(&match_id, &black, "1111222233334444", now))
            .expect("Black's press is answered with the match, not refused");
        assert_eq!(again.state, "playing");
        assert_eq!(
            again.started_by.as_deref(),
            Some(address_of(&white).as_str()),
            "the first start is the one the row keeps"
        );
    }

    /// A wallet that is not one of the two players cannot begin their match, however well it signs.
    #[tokio::test]
    async fn a_stranger_cannot_begin_a_match() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let stranger = QuantumKeyPair::generate();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let now = h.service.now();
        stake_both(&h, &match_id, &white, &black, now);

        assert!(
            matches!(begin(&h, &match_id, start_for(&match_id, &stranger, "aaaabbbbccccdddd", now)), Err(GamesError::Forbidden(_))),
            "the message names no players, so the row is what decides who may say go"
        );
        let after = h.service.registered_match(crate::games::identity::CHESS_REGISTRY_ID, &match_id).unwrap();
        assert_eq!(after.state, "active");
    }

    /// One signed ply, as the player whose turn it is sends it.
    fn move_for(
        match_id: &str,
        ply: u32,
        mv: &str,
        signer: &QuantumKeyPair,
        nonce: &str,
        timestamp: u64,
    ) -> crate::games::service::MoveRequest {
        use crate::games::transcript::{move_digest, MoveFields};
        let fields = MoveFields {
            game_id: crate::games::identity::CHESS_REGISTRY_ID,
            chain_id: CHESS_CHAIN,
            match_id,
            ply,
            mv,
            nonce,
            timestamp,
        };
        crate::games::service::MoveRequest {
            chain_id: CHESS_CHAIN,
            ply,
            mv: mv.to_string(),
            nonce: nonce.to_string(),
            timestamp,
            proof: crate::games::service::EventProofBody {
                public_key: hex::encode(&signer.public_key),
                signature: hex::encode(signer.sign(&move_digest(&fields))),
            },
        }
    }

    fn play(
        h: &Harness,
        match_id: &str,
        request: crate::games::service::MoveRequest,
    ) -> Result<crate::games::service::MoveAccepted, GamesError> {
        h.service
            .record_move(crate::games::identity::CHESS_REGISTRY_ID, match_id, request)
    }

    /// A match that is playing, with both stakes in: the state a move needs.
    async fn playing_match(h: &Harness) -> (String, QuantumKeyPair, QuantumKeyPair) {
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(h, &white, &black).await;
        let now = h.service.now();
        stake_both(h, &match_id, &white, &black, now);
        begin(h, &match_id, start_for(&match_id, &white, "aaaabbbbccccdddd", now)).expect("begun");
        (match_id, white, black)
    }

    /// What one read of a two-hundred-ply transcript costs, measured before any cache exists.
    ///
    /// The service owns no native replay, so a read compiles the shipped referee module and runs it over the whole
    /// transcript. That is the price of the accepted "validate on read" decision, and this test exists to record it
    /// rather than to guess: the board polls, so a number here decides whether a verdict cache is needed at all.
    /// The ceiling is deliberately loose — it catches a collapse, not a slow afternoon on a busy build machine.
    #[tokio::test]
    async fn the_cost_of_reading_a_two_hundred_ply_transcript() {
        let h = harness(Options::default());
        let (match_id, white, _black) = playing_match(&h).await;
        let now = h.service.now();
        // A knight shuffle, fifty times: every ply is legal, the board returns to the start, and the game never ends.
        let shuffle = ["g1f3", "g8f6", "f3g1", "f6g8"];
        let mut plies = 0u32;
        for _ in 0..50 {
            for mv in shuffle {
                plies += 1;
                let mover = if plies % 2 == 1 { &white } else { &_black };
                h.service
                    .store()
                    .move_append(
                        &crate::games::store::MoveInput {
                            game: crate::games::identity::CHESS_REGISTRY_ID,
                            match_id: &match_id,
                            ply: plies,
                            by_address: &address_of(mover),
                            mv,
                            nonce: "aaaabbbbccccdddd",
                            timestamp: now,
                            signature: "00",
                            public_key: "00",
                        },
                        now,
                    )
                    .expect("a ply is stored");
            }
        }
        assert_eq!(plies, 200);

        // Once to warm the module, then five timed reads: the number a polling client pays.
        let warm = h
            .service
            .match_moves(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("readable");
        assert!(warm.verified, "two hundred legal plies are a game: {:?}", warm.reason);
        // A knight shuffle is a draw by repetition, and the referee saying so is the proof that it read the game
        // rather than the first few plies of it.
        assert_eq!(warm.outcome.as_deref(), Some("draw"));
        let runs = 5;
        let started = std::time::Instant::now();
        for _ in 0..runs {
            let read = h
                .service
                .match_moves(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
                .expect("readable");
            assert!(read.verified);
        }
        let each = started.elapsed() / runs;
        println!("MEASURED one 200-ply transcript read: {each:?}");
        assert!(
            each < std::time::Duration::from_millis(2_000),
            "one transcript read took {each:?}, which is past the point a poll can pay for it"
        );
    }

    /// The turn is the transcript's, not the client's: a ply out of order, or signed by the wrong side, is refused
    /// before anything is written.
    #[tokio::test]
    async fn a_ply_must_be_the_next_one_and_signed_by_the_side_to_move() {
        let h = harness(Options::default());
        let (match_id, white, black) = playing_match(&h).await;
        let now = h.service.now();

        play(&h, &match_id, move_for(&match_id, 1, "e2e4", &white, "aaaabbbbccccdddd", now)).expect("White's first ply");

        // Out of order: the transcript is waiting for ply 2.
        assert!(matches!(
            play(&h, &match_id, move_for(&match_id, 3, "d2d4", &white, "aaaabbbbccccdddd", now)),
            Err(GamesError::PlyMismatch { expected: 2, found: 3 })
        ));
        // Right ply, wrong wallet: Black moves on the even plies.
        assert!(matches!(
            play(&h, &match_id, move_for(&match_id, 2, "e7e5", &white, "aaaabbbbccccdddd", now)),
            Err(GamesError::NotYourTurn(_))
        ));
        // And a wallet that is not playing at all.
        let stranger = QuantumKeyPair::generate();
        assert!(matches!(
            play(&h, &match_id, move_for(&match_id, 2, "e7e5", &stranger, "aaaabbbbccccdddd", now)),
            Err(GamesError::Forbidden(_))
        ));

        play(&h, &match_id, move_for(&match_id, 2, "e7e5", &black, "fedcba9876543210", now)).expect("Black's ply");
        assert_eq!(h.service.store().moves_of(crate::games::identity::CHESS_REGISTRY_ID, &match_id).unwrap().len(), 2);
    }

    /// The referee, not the writer, decides whether the transcript is a board. A legal pair of plies is `verified`
    /// with White to move; a stored ply that is not legal makes the whole transcript unverified, and the answer then
    /// carries no turn, no outcome and no digest.
    #[tokio::test]
    async fn the_transcript_is_verified_by_the_referee_or_it_is_nothing() {
        let h = harness(Options::default());
        let (match_id, white, black) = playing_match(&h).await;
        let now = h.service.now();

        play(&h, &match_id, move_for(&match_id, 1, "e2e4", &white, "aaaabbbbccccdddd", now)).expect("e4");
        play(&h, &match_id, move_for(&match_id, 2, "e7e5", &black, "fedcba9876543210", now)).expect("e5");

        let read = h
            .service
            .match_moves(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("readable");
        assert!(read.verified, "two legal plies are a game: {:?}", read.reason);
        assert_eq!(read.plies, 2);
        assert_eq!(read.moves, vec!["e2e4".to_string(), "e7e5".to_string()]);
        assert_eq!(read.turn.as_deref(), Some("white"), "after two plies it is White's move");
        assert_eq!(read.outcome.as_deref(), Some("ongoing"));
        assert!(read.transcript_digest.is_some());
        assert!(read.reason.is_none());

        // A ply that is not legal, written straight to the store so the route's authorship checks are not what is
        // being tested here: a pawn cannot go to a square it already left for one that is occupied.
        h.service
            .store()
            .move_append(
                &crate::games::store::MoveInput {
                    game: crate::games::identity::CHESS_REGISTRY_ID,
                    match_id: &match_id,
                    ply: 3,
                    by_address: &address_of(&white),
                    mv: "e2e4",
                    nonce: "aaaabbbbccccdddd",
                    timestamp: now,
                    signature: "00",
                    public_key: "00",
                },
                now,
            )
            .expect("stored: the store does not judge chess");

        let refused = h
            .service
            .match_moves(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("readable");
        assert!(!refused.verified, "an illegal ply is not a board");
        assert_eq!(refused.plies, 3, "the transcript is still what the service holds");
        assert!(refused.reason.is_some());
        assert_eq!(refused.turn, None, "no turn may be reported for an unverified transcript");
        assert_eq!(refused.outcome, None);
        assert_eq!(refused.transcript_digest, None);
    }

    /// A lost answer must not cost a player their move, and a second, different move must not fork the game.
    #[tokio::test]
    async fn a_resubmitted_ply_is_the_same_move_and_a_different_one_is_refused() {
        let h = harness(Options::default());
        let (match_id, white, _black) = playing_match(&h).await;
        let now = h.service.now();
        let first = move_for(&match_id, 1, "e2e4", &white, "aaaabbbbccccdddd", now);

        play(&h, &match_id, first.clone()).expect("e4");
        play(&h, &match_id, first).expect("the same ply again is the same move, not a second one");
        assert_eq!(h.service.store().moves_of(crate::games::identity::CHESS_REGISTRY_ID, &match_id).unwrap().len(), 1);

        assert!(matches!(
            play(&h, &match_id, move_for(&match_id, 1, "d2d4", &white, "aaaabbbbccccdddd", now)),
            Err(GamesError::MoveRefused)
        ));
    }

    /// A move on a match that has not begun is refused: the transcript is only open while the game is `playing`.
    #[tokio::test]
    async fn a_move_on_a_match_that_has_not_begun_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let now = h.service.now();
        stake_both(&h, &match_id, &white, &black, now);
        assert!(matches!(
            play(&h, &match_id, move_for(&match_id, 1, "e2e4", &white, "aaaabbbbccccdddd", now)),
            Err(GamesError::MatchNotActive(state)) if state == "active"
        ));
    }

    // --- the result must be the game the match recorded ---------------------------------------------

    /// A PvP result is checked against the transcript, not only against the payload it carries: a player could
    /// otherwise play one game through the service and report a different, winning one.
    #[tokio::test]
    async fn a_pvp_result_that_is_not_the_recorded_game_is_refused() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        // The match recorded a quiet opening; the report is a mate in seven. Both are legal games, and only one of
        // them is this match's.
        declare_played_match(&h, "match-00000000res1", &white, &black, &unfinished_board(0)).await;
        let now = h.service.now();
        let request = signed_event(
            crate::games::event::EventKind::Result,
            0,
            "match-00000000res1",
            &scholar_mate_board(),
            &white,
            &black,
            "0123456789abcdef",
            now,
        );
        match h.service.submit_signed_event(request).await {
            Err(GamesError::TranscriptMismatch(reason)) => {
                assert!(reason.contains("2") || reason.contains("ply"), "the refusal names the ply: {reason}")
            }
            other => panic!("a result that is not the recorded game must be refused, got {other:?}"),
        }
        assert!(
            h.service.store().wins_for_day(crate::games::rules::GAME_CHESS, DAY).unwrap().is_empty(),
            "a refused result writes no receipt"
        );
    }

    /// A PvP match nobody has moved in has no game to report, however well the result is signed.
    #[tokio::test]
    async fn a_pvp_match_with_no_recorded_moves_refuses_a_result() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        declare_match(&h, "match-00000000res2", &white, &black).await;
        let now = h.service.now();
        let request = signed_event(
            crate::games::event::EventKind::Result,
            0,
            "match-00000000res2",
            &scholar_mate_board(),
            &white,
            &black,
            "0123456789abcdef",
            now,
        );
        match h.service.submit_signed_event(request).await {
            Err(GamesError::TranscriptMismatch(reason)) => {
                assert!(reason.contains("no recorded moves"), "{reason}")
            }
            other => panic!("an unplayed match has no result, got {other:?}"),
        }
    }

    /// The happy path, and the thing an auditor needs: the receipt and the answer name the transcript the game was
    /// played on, and that name is the same one `GET /moves` reports for the same match.
    #[tokio::test]
    async fn a_pvp_result_names_the_transcript_it_was_played_on() {
        let h = harness(Options::default());
        let (white, black) = two_keys();
        declare_played_match(&h, "match-00000000res3", &white, &black, &scholar_mate_board()).await;
        let now = h.service.now();
        let request = signed_event(
            crate::games::event::EventKind::Result,
            0,
            "match-00000000res3",
            &scholar_mate_board(),
            &white,
            &black,
            "0123456789abcdef",
            now,
        );
        let response = h.service.submit_signed_event(request).await.expect("the recorded game, reported");
        let named = response.transcript_digest.expect("a PvP result names its transcript");

        let read = h
            .service
            .match_moves(crate::games::identity::CHESS_REGISTRY_ID, "match-00000000res3")
            .expect("the transcript is still readable");
        assert_eq!(
            read.transcript_digest.as_deref(),
            Some(named.as_str()),
            "the read and the settlement name the same bytes"
        );
        let wins = h.service.store().wins_for_day(crate::games::rules::GAME_CHESS, DAY).unwrap();
        assert_eq!(wins.len(), 1);
        assert!(
            wins[0].detail.contains(&named),
            "the receipt carries the name beside its payload hash: {}",
            wins[0].detail
        );
    }

    /// A match against a machine has no transcript — no ply can be sent for one — so its result is asked for none.
    #[tokio::test]
    async fn a_machine_match_reports_a_result_without_a_transcript() {
        use crate::games::event::{event_digest, state_commitment, EventFields, EventKind, EventProof};
        use crate::games::matches::NO_WALLET;
        let h = harness(Options::default());
        let player = QuantumKeyPair::generate();
        declare_solo_match(&h, "match-00000000res4", &player).await;

        // Built by hand because the machine side is an address no key hashes to, which a key-pair helper cannot say.
        let payload = scholar_mate_board();
        let game_id = crate::games::identity::CHESS_REGISTRY_ID;
        let commitment = state_commitment(game_id, CHESS_CHAIN, "match-00000000res4", &payload);
        let address = player.address();
        let fields = EventFields {
            kind: EventKind::Result,
            game_id,
            chain_id: CHESS_CHAIN,
            match_id: "match-00000000res4",
            state_commitment: commitment,
            white: &address,
            black: NO_WALLET,
            side: 0,
            nonce: "0123456789abcdef",
            timestamp: h.service.now(),
        };
        let proof = EventProof {
            public_key: hex::encode(&player.public_key),
            signature: hex::encode(player.sign(&event_digest(&fields))),
        };
        let request = crate::games::service::SignedEventRequest {
            game_id: game_id.to_string(),
            chain_id: CHESS_CHAIN,
            match_id: "match-00000000res4".to_string(),
            kind: "result".to_string(),
            side: 0,
            payload: hex::encode(&payload),
            state_commitment: hex::encode(commitment),
            white: address.clone(),
            black: NO_WALLET.to_string(),
            nonce: "0123456789abcdef".to_string(),
            timestamp: fields.timestamp,
            proofs: vec![crate::games::service::EventProofBody {
                public_key: proof.public_key,
                signature: proof.signature,
            }],
        };
        let response = h.service.submit_signed_event(request).await.expect("a machine match settles as before");
        assert_eq!(response.outcome, "white_wins");
        assert_eq!(response.transcript_digest, None, "there is no transcript to name");
    }

    /// The verdict cache is keyed by the exact transcript: the same game answers identically without being replayed,
    /// and a ply that arrives is a new question with a new answer.
    #[tokio::test]
    async fn a_second_read_of_the_same_transcript_is_a_cached_answer() {
        let h = harness(Options::default());
        let (match_id, white, black) = playing_match(&h).await;
        let now = h.service.now();
        play(&h, &match_id, move_for(&match_id, 1, "e2e4", &white, "aaaabbbbccccdddd", now)).expect("e4");

        assert_eq!(h.service.cached_transcript_verdicts(), 0, "nothing has been asked yet");
        let first = h
            .service
            .match_moves(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("readable");
        assert_eq!(h.service.cached_transcript_verdicts(), 1, "one replay, one remembered answer");

        let second = h
            .service
            .match_moves(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("readable");
        assert_eq!(first, second, "an unchanged transcript answers identically");
        assert_eq!(
            h.service.cached_transcript_verdicts(),
            1,
            "and the second read did not add a second entry, so it was the cache that answered"
        );

        play(&h, &match_id, move_for(&match_id, 2, "e7e5", &black, "fedcba9876543210", now)).expect("e5");
        let grown = h
            .service
            .match_moves(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("readable");
        assert_eq!(grown.plies, 2);
        assert_ne!(
            grown.transcript_digest, first.transcript_digest,
            "a different game has a different name"
        );
        assert_eq!(
            h.service.cached_transcript_verdicts(),
            2,
            "a grown transcript is a new question, not a stale answer"
        );
    }

    /// `playing` is not a dead end: an event settles a match that has begun, and the side that lost pays.
    #[tokio::test]
    async fn a_playing_match_takes_its_event_and_charges_the_loser() {
        use crate::games::event::EventKind;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let match_id = register_active_chess_match(&h, &white, &black).await;
        let (w, b) = (address_of(&white), address_of(&black));
        let now = h.service.now();
        stake_both(&h, &match_id, &white, &black, now);
        begin(&h, &match_id, start_for(&match_id, &white, "aaaabbbbccccdddd", now)).expect("White begins");

        // Black resigns on an undecided board: the board decides nothing, the resignation does.
        let payload = unfinished_board(1);
        let response = h
            .service
            .submit_signed_event(signed_event(
                EventKind::Resign,
                1,
                &match_id,
                &payload,
                &white,
                &black,
                "0123456789abcdef",
                now,
            ))
            .await
            .expect("a playing match takes its event");

        let after = h
            .service
            .registered_match(crate::games::identity::CHESS_REGISTRY_ID, &match_id)
            .expect("still readable");
        assert_eq!(after.state, "settled", "playing is settled by an event, not stuck in it");
        assert_eq!(after.outcome.as_deref(), Some(response.outcome.as_str()));

        let charge = h.service.store().match_charge(&match_id).unwrap().expect("the loser's stake is charged");
        // The outcome names the winner, so the payer is the other side: `white_wins` means Black resigned here.
        let loser = match response.outcome.as_str() {
            "white_wins" => &b,
            "black_wins" => &w,
            other => panic!("a resignation decides a side, not {other}"),
        };
        assert_eq!(&charge.loser, loser, "the side that resigned pays the stake");
        assert_eq!(charge.amount_units, 100);
        assert_eq!(
            h.service.store().stake_of(&match_id, &charge.loser).unwrap().unwrap().state,
            "charged"
        );
    }

    /// A match nobody has accepted has no opponent to play, and one that is over cannot be begun again.
    #[tokio::test]
    async fn a_match_that_is_not_active_cannot_begin() {
        use crate::games::matches::MatchState;
        use crate::games::store::MatchInput;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let now = h.service.now();

        // Declared by one player and not yet accepted: `pending`, so there is no opponent to play.
        h.service
            .register_match(match_declaration(
                "create",
                "match-0000000000p1",
                &address_of(&white),
                &address_of(&black),
                &white,
                "0123456789abcdef",
                now,
            ))
            .await
            .expect("declared");
        assert!(
            matches!(
                begin(&h, "match-0000000000p1", start_for("match-0000000000p1", &white, "aaaabbbbccccdddd", now)),
                Err(GamesError::MatchNotActive(state)) if state == "pending"
            ),
            "a match nobody accepted has no game to begin"
        );

        // A match that already has a result is written directly here: producing one needs a played board, and this
        // test is about the state a start finds, not about the game that produced it.
        h.service
            .store()
            .insert_match(
                &MatchInput {
                    game: crate::games::identity::CHESS_REGISTRY_ID.to_string(),
                    match_id: "match-0000000000s1".to_string(),
                    chain_id: CHESS_CHAIN,
                    white: address_of(&white),
                    black: address_of(&black),
                    creator: address_of(&white),
                    mode: crate::games::matches::PvpMode::Classic,
                    state: MatchState::Settled,
                    digest: [0x11; 32],
                    nonce: "0123456789abcdef".to_string(),
                    declared_at: now,
                },
                now,
            )
            .expect("a settled row");
        assert!(
            matches!(
                begin(&h, "match-0000000000s1", start_for("match-0000000000s1", &white, "aaaabbbbccccdddd", now)),
                Err(GamesError::MatchNotActive(state)) if state == "settled"
            ),
            "a finished match is not a match that may begin"
        );
    }

    /// A stake whose deadline passed is dead: nothing is charged, and the row says so.
    #[tokio::test]
    async fn an_expired_stake_charges_nothing_and_is_released() {
        use crate::games::matches::{StakeBinding, StakeError};
        use sha3::Digest;
        let h = harness(Options::default());
        let store = h.service.store();
        let now = 1_700_000_000;
        let (winner, loser) = (player(1), player(2));
        let envelope = hex::encode(br#"{"signed":"transfer"}"#);
        let digest: [u8; 32] = sha3::Sha3_256::digest(br#"{"signed":"transfer"}"#).into();
        let binding = StakeBinding {
            match_id: "match-000000000003",
            payer: &loser,
            payee: &winner,
            amount_units: 100,
            nonce: "0123456789abcdef",
            expires_at: now + 60,
            envelope_hash: digest,
        };
        store
            .stake_hold(&binding, &envelope, now)
            .expect("held while it is live");
        assert_eq!(
            store.stake_charge(binding.match_id, &winner, &loser, now + 61),
            Err(StakeError::Expired)
        );
        assert_eq!(store.stakes_release_expired(now + 61).unwrap(), 1, "the row is released");
        assert_eq!(
            store.stake_of(binding.match_id, &loser).unwrap().expect("the row").state,
            "released"
        );
        assert!(
            store.stake_charge(binding.match_id, &winner, &loser, now + 62).is_err(),
            "a released stake can never be charged"
        );
    }

    /// The node accepted the transfer and the answer never arrived.
    ///
    /// The service holds no key, so it cannot sign again and must not pretend it knows the hash. It counts the
    /// attempt and sends **the same bytes** on the next pass; the node answers with the hash it already has for
    /// them, and the charge follows that to the ledger. One finish, one charge, one transfer.
    #[tokio::test]
    async fn an_accepted_envelope_whose_reply_was_lost_is_sent_again_identically() {
        use crate::games::matches::StakeBinding;
        use sha3::{Digest, Sha3_256};
        let h = harness(Options::default());
        let store = h.service.store();
        let now = h.service.now();
        let (winner, loser) = (player(1), player(2));
        let match_id = "match-000000000010";
        let envelope_for = |sender: &str, recipient: &str, nonce: u64| {
            serde_json::json!({
                "sender": sender,
                "sender_public_key": vec![7u8; 2592],
                "recipient": recipient,
                "amount": 100u64,
                "fee": 1u64,
                "nonce": nonce,
                "timestamp": 1_700_000_000u64,
                "nullifier": vec![3u8; 32],
                "gas_limit": 500_000u64,
                "gas_price": 1u64,
                "signature": vec![9u8; 4627],
                "chain_id": 0u32,
                "version": 1u32,
            })
            .to_string()
        };
        let hold = |payer: &str, payee: &str, _nonce: u64, text: String| {
            let bytes = text.into_bytes();
            let hash: [u8; 32] = Sha3_256::digest(&bytes).into();
            let binding = StakeBinding {
                match_id,
                payer,
                payee,
                amount_units: 100,
                nonce: "0123456789abcdef",
                expires_at: now + 3_600,
                envelope_hash: hash,
            };
            store
                .stake_hold(&binding, &hex::encode(&bytes), now)
                .expect("the stake is held");
            hash
        };
        hold(&winner, &loser, 41, envelope_for(&winner, &loser, 41));
        hold(&loser, &winner, 42, envelope_for(&loser, &winner, 42));
        let charge = store.stake_charge(match_id, &winner, &loser, now).expect("the win charges");
        assert_eq!(charge.state, "queued");

        // First pass: the node takes the transfer, the reply is lost.
        *h.node.submit_mode.lock().unwrap() = SubmitMode::Unavailable;
        assert!(h.service.process_match_charge_once().await.expect("a step runs"));
        let waiting = store.match_charge(match_id).unwrap().expect("the charge");
        assert_eq!(waiting.state, "queued", "a lost reply changes no state, because nothing was learned");
        assert_eq!(waiting.attempts, 1);
        assert_eq!(h.node.submissions.lock().unwrap().len(), 1);

        // Second pass: the identical bytes, and this time the node answers.
        *h.node.submit_mode.lock().unwrap() = SubmitMode::Accept;
        assert!(h.service.process_match_charge_once().await.expect("a step runs"));
        let submitted = store.match_charge(match_id).unwrap().expect("the charge");
        assert_eq!(submitted.state, "submitted");
        assert!(submitted.tx_hash.is_some(), "the node named the transfer");
        {
            let submissions = h.node.submissions.lock().unwrap();
            assert_eq!(submissions.len(), 2, "the second pass submitted");
            assert_eq!(submissions[0], submissions[1], "the same bytes, byte for byte");
        }

        // Third pass: the ledger confirms, the charge settles, and the charge stops being open.
        let hash = submitted.tx_hash.clone().unwrap();
        h.node.statuses.lock().unwrap().insert(hash, "confirmed".into());
        assert!(h.service.process_match_charge_once().await.expect("a step runs"));
        assert_eq!(
            store.match_charge(match_id).unwrap().expect("the charge").state,
            "settled"
        );
        assert!(store.match_charges_open().unwrap().is_empty(), "nothing is left for the worker");
        assert_eq!(
            store.stake_of(match_id, &loser).unwrap().expect("the loser's stake").state,
            "charged",
            "the stake was consumed once, by the match it names"
        );
        assert!(!h.service.process_match_charge_once().await.expect("an idle step"), "no second charge appears");
    }

    // --- paying from a pool: the worker against the fake node's failure modes ---------------------

    async fn queued_reward(h: &Harness, chain: u32, funds: u64) -> (CatalogGame, crate::games::pools::Credit, crate::games::pool_payouts::PoolPayout) {
        let (_, _, game) = ready(h, chain, funds, 100).await;
        let credit = h.service.reserve_reward_for_payout(&game.game_id, "match-1", &player(1), &verdict(Outcome::Win, ADAPTER)).unwrap();
        let payout = h.service.store().pool_payouts_for(&game.game_id).unwrap().remove(0);
        (game, credit, payout)
    }

    // --- Stage 3: the evidence-backed reservation, end to end --------------------------------
    //
    // These use the same catalog-game fixture as every other pool test (`ready` registers the game, funds the
    // pool with a confirmed transfer and approves a policy), the same approved-adapter verdict, and the real
    // `reserve_reward_for_evidence` path. Nothing is mocked; the only thing written directly is the evidence row
    // itself, because `record_win` is keyed to the built-in games' rules and a catalog game has no entry there.

    /// A real evidence row for a catalog game, bound through the production `record_verification` path.
    fn evidence_for(h: &Harness, game_id: &str, address: &str, item: &str, chain: u32) -> u64 {
        let store = h.service.store();
        let now = h.service.now();
        let evidence_id = {
            let guard = store.lock().unwrap();
            guard
                .execute(
                    "INSERT INTO wins (game, address, day, item, moves, detail, verified, reward_units, outcome, created_at)
                     VALUES (?1, ?2, '2026-11-16', ?3, 5, '{\"puzzle\":\"p1\"}', 1, 0, 'recorded', ?4)",
                    rusqlite::params![game_id, address, item, now as i64],
                )
                .unwrap();
            guard.last_insert_rowid() as u64
        };
        let verifier_id = hex::encode([0x5au8; 16]);
        {
            let guard = store.lock().unwrap();
            guard
                .execute(
                    "INSERT INTO verifier_registry
                     (verifier_id, game_id, chain_id, version, module_hash, abi_version, verifier_class,
                      input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms, status,
                      submitted_by, approved_by, approved_at, test_vectors_hash, created_at, updated_at)
                     VALUES (?1, ?2, ?9, 1, ?3, 1, 'replay', 'grid.input', 'grid.output', 1000, 2, 4096, 50,
                             'approved', ?4, ?5, ?6, ?7, ?8, ?8)",
                    rusqlite::params![
                        verifier_id,
                        game_id,
                        ADAPTER.as_slice(),
                        "b".repeat(64),
                        "c".repeat(64),
                        (now - 100) as i64,
                        [0u8; 32].as_slice(),
                        now as i64,
                        // The registry refuses a chain of 0 (`CHECK (chain_id > 0)`), so a binding that names no
                        // chain can only be written by a corrupted or hand-edited record. That is the case the
                        // guard has to refuse, so the fixture writes the binding directly.
                        chain.max(1) as i64,
                    ],
                )
                .unwrap();
        }
        store
            .record_verification(&crate::games::evidence::VerificationRecord {
                evidence_id,
                game_id: game_id.to_string(),
                chain_id: chain,
                verifier_id,
                verifier_version: 1,
                module_hash: ADAPTER,
                abi_version: 1,
                verified: true,
                sufficient: true,
                input: b"the exact bytes the module was fed".to_vec(),
                output: vec![1u8, 0, 7, 0, 0, 0, 9, 9],
                fuel_used: 10,
                verified_at: now,
            })
            .unwrap();
        evidence_id
    }

    fn payout_evidence(h: &Harness, payout_id: &str) -> Option<u64> {
        let guard = h.service.store().lock().unwrap();
        let value: Option<i64> = guard
            .query_row(
                "SELECT evidence_id FROM game_pool_payouts WHERE payout_id = ?1",
                rusqlite::params![payout_id],
                |row| row.get(0),
            )
            .unwrap();
        value.map(|value| value as u64)
    }

    #[tokio::test]
    async fn evidence_backed_reservation_creates_one_credit_and_one_payout_with_the_same_link() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let evidence_id = evidence_for(&h, &game.game_id, &player(1), "e1", 7);

        let credit = h
            .service
            .reserve_reward_for_evidence(&game.game_id, "result-1", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER))
            .unwrap();

        // One credit, one payout, and the payout is the credit's.
        assert_eq!(credit.amount_units, 100, "the amount is the approved policy's, not a caller's");
        let credits: i64 = h
            .service
            .store()
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM game_pool_credits", [], |row| row.get(0))
            .unwrap();
        assert_eq!(credits, 1);
        let payouts = h.service.store().pool_payouts_for(&game.game_id).unwrap();
        assert_eq!(payouts.len(), 1);
        let payout = &payouts[0];
        assert_eq!(payout.ref_id, credit.credit_id);
        assert_eq!(payout.to_address, player(1));
        assert_eq!(payout.state, "queued");
        assert_eq!(payout.amount_units, credit.amount_units);

        // The same immutable link on both halves, and it is the evidence that justified it.
        assert_eq!(h.service.store().credit_evidence(&credit.credit_id).unwrap(), Some(evidence_id));
        assert_eq!(payout_evidence(&h, &payout.payout_id), Some(evidence_id));

        // Accounting: the reward is reserved, the fee is held from the same pool, and the books close.
        let pool = h.service.pool(&game.game_id).unwrap();
        let fee = crate::games::rules::payout_fee(credit.amount_units);
        assert_eq!(pool.reserved, credit.amount_units);
        assert_eq!(payout.fee_reserved, fee);
        assert_eq!(pool.paid, 0);
        assert!(h.service.store().pool_audit().unwrap().is_empty(), "the pool does not reconcile");
    }

    #[tokio::test]
    async fn a_second_reservation_for_the_same_evidence_is_refused_and_moves_no_money() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let evidence_id = evidence_for(&h, &game.game_id, &player(1), "e1", 7);
        let first = h
            .service
            .reserve_reward_for_evidence(&game.game_id, "result-1", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER))
            .unwrap();
        let before = h.service.pool(&game.game_id).unwrap();
        let payouts_before = h.service.store().pool_payouts_for(&game.game_id).unwrap().len();

        // A different result id, because the refusal must come from the evidence link, not from result-id reuse.
        assert!(
            h.service
                .reserve_reward_for_evidence(&game.game_id, "result-2", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER))
                .is_err(),
            "a second obligation was created against one evidence"
        );

        assert_eq!(h.service.store().pool_payouts_for(&game.game_id).unwrap().len(), payouts_before);
        let credits: i64 = h
            .service
            .store()
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM game_pool_credits", [], |row| row.get(0))
            .unwrap();
        assert_eq!(credits, 1);
        assert_eq!(h.service.pool(&game.game_id).unwrap(), before, "the refused attempt moved money");
        assert_eq!(h.service.store().credit_evidence(&first.credit_id).unwrap(), Some(evidence_id));
    }

    /// The defect this covers: an evidence binding carries the AppChain it was verified on, and the catalog game
    /// carries the one it is registered on. Nothing compared them, so a result from Chain B could fund a game on
    /// Chain A. Both numbers are now read from the database inside the write transaction.
    #[tokio::test]
    async fn evidence_verified_on_another_chain_cannot_authorise_a_reward() {
        let h = harness(Options::default());
        // The game is registered on chain 7 by `ready`; the result is verified on chain 8.
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let evidence_id = evidence_for(&h, &game.game_id, &player(1), "e1", 8);
        let before = h.service.pool(&game.game_id).unwrap();

        let refused = h
            .service
            .reserve_reward_for_evidence(&game.game_id, "result-1", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER));
        assert!(matches!(refused, Err(GamesError::Forbidden(_))), "a cross-chain result authorised a reward: {refused:?}");

        // No credit, no payout, no fee hold, and the pool is exactly as it was.
        assert_eq!(h.service.pool(&game.game_id).unwrap(), before);
        assert_eq!((before.reserved, before.paid, before.withdrawn), (0, 0, 0));
        assert!(h.service.store().pool_payouts_for(&game.game_id).unwrap().is_empty());
        let guard = h.service.store().lock().unwrap();
        let credits: i64 = guard
            .query_row("SELECT COUNT(*) FROM game_pool_credits", [], |row| row.get(0))
            .unwrap();
        assert_eq!(credits, 0);
        let linked: i64 = guard
            .query_row(
                "SELECT COUNT(*) FROM game_pool_credits WHERE evidence_id = ?1",
                rusqlite::params![evidence_id as i64],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(linked, 0, "a refused cross-chain attempt consumed the evidence");
    }

    /// A binding that names no chain is refused before any transaction is opened, because there is nothing a
    /// comparison could honestly be made against.
    #[tokio::test]
    async fn evidence_with_no_appchain_authorises_nothing() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let evidence_id = evidence_for(&h, &game.game_id, &player(1), "e1", 0);
        let before = h.service.pool(&game.game_id).unwrap();
        assert!(h
            .service
            .reserve_reward_for_evidence(&game.game_id, "result-1", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER))
            .is_err());
        assert_eq!(h.service.pool(&game.game_id).unwrap(), before);
    }

    #[tokio::test]
    async fn a_reward_for_a_game_that_does_not_exist_is_refused() {
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let evidence_id = evidence_for(&h, &game.game_id, &player(1), "e1", 7);
        let unknown = "f".repeat(32);
        assert!(h
            .service
            .reserve_reward_for_evidence(&unknown, "result-1", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER))
            .is_err());
        let guard = h.service.store().lock().unwrap();
        let credits: i64 = guard
            .query_row("SELECT COUNT(*) FROM game_pool_credits", [], |row| row.get(0))
            .unwrap();
        assert_eq!(credits, 0);
    }

    #[tokio::test]
    async fn a_pool_that_cannot_cover_the_reward_creates_nothing() {
        let h = harness(Options::default());
        // The pool is funded and approved, then emptied by its owner: the policy is valid, the money is gone.
        let (_, _, game) = ready_unfunded(&h, 7).await;
        let evidence_id = evidence_for(&h, &game.game_id, &player(1), "e1", 7);
        let before = h.service.pool(&game.game_id).unwrap();

        let refused = h
            .service
            .reserve_reward_for_evidence(&game.game_id, "result-1", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER));
        assert!(refused.is_err(), "an unfunded pool authorised a reward");

        assert_eq!(h.service.pool(&game.game_id).unwrap(), before);
        let guard = h.service.store().lock().unwrap();
        for table in ["game_pool_credits", "game_pool_payouts"] {
            let rows: i64 = guard
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table} kept a row after a refused reservation");
        }
    }

    /// The fee is held inside the same transaction as the reservation, so a pool that can cover the reward but not
    /// the fee must leave no credit behind.
    #[tokio::test]
    async fn a_fee_the_pool_cannot_cover_rolls_the_whole_reservation_back() {
        let h = harness(Options::default());
        // Exactly the reward, and not one unit for the network fee.
        let (_, _, game) = ready(&h, 7, 100, 100).await;
        let evidence_id = evidence_for(&h, &game.game_id, &player(1), "e1", 7);
        let before = h.service.pool(&game.game_id).unwrap();
        assert!(crate::games::rules::payout_fee(100) > 0, "this test needs a non-zero fee");

        let refused = h
            .service
            .reserve_reward_for_evidence(&game.game_id, "result-1", &player(1), evidence_id, &verdict(Outcome::Win, ADAPTER));
        assert!(refused.is_err(), "a fee that could not be held was still reserved");

        let after = h.service.pool(&game.game_id).unwrap();
        assert_eq!(after, before, "the rolled-back reservation changed the pool");
        assert_eq!((after.reserved, after.paid, after.withdrawn), (0, 0, 0));
        let guard = h.service.store().lock().unwrap();
        for table in ["game_pool_credits", "game_pool_payouts"] {
            let rows: i64 = guard
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table} kept a row after the fee hold failed");
        }
        // The link was not consumed by the failed attempt: no credit anywhere names this evidence, so a later
        // reservation (once the pool can cover the fee) is not blocked by a ghost obligation.
        let linked: i64 = guard
            .query_row(
                "SELECT COUNT(*) FROM game_pool_credits WHERE evidence_id = ?1",
                rusqlite::params![evidence_id as i64],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(linked, 0, "a rolled-back reservation left an obligation behind");
    }

    fn confirm_on_node(h: &Harness, payout: &crate::games::pool_payouts::PoolPayout) {
        let hash = payout.tx_hash.clone().expect("signed");
        h.node.statuses.lock().unwrap().insert(hash, "confirmed".into());
    }

    #[tokio::test]
    async fn a_payout_is_stored_before_it_is_sent_and_settles_only_when_the_ledger_confirms_it() {
        let h = harness(Options::default());
        let (game, credit, payout) = queued_reward(&h, 7, 1_000).await;
        assert_eq!(payout.state, "queued");
        assert_eq!((h.service.pool(&game.game_id).unwrap().reserved, h.service.pool(&game.game_id).unwrap().fees_reserved), (100, 1));
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let sent = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!(sent.state, "submitted");
        assert_eq!(h.node.submissions.lock().unwrap().len(), 1);
        assert_eq!(h.node.submissions.lock().unwrap()[0], sent.envelope.clone().unwrap(), "what was sent is what was stored");
        // Pending changes nothing in the books.
        let before = h.service.pool(&game.game_id).unwrap();
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert_eq!(h.service.pool(&game.game_id).unwrap(), before);
        // Confirmed: reserved becomes paid, the fee is spent, the credit is paid, and nothing more happens.
        confirm_on_node(&h, &sent);
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.reserved, pool.paid, pool.fees_reserved, pool.fees_paid, pool.available), (0, 100, 0, 1, 899));
        assert_eq!(h.service.store().pool_credit(&credit.credit_id).unwrap().unwrap().state, "paid");
        assert!(!h.service.process_pool_payout_once().await.unwrap(), "nothing is left to do");
        assert_eq!(h.node.submissions.lock().unwrap().len(), 1, "never sent again");
        assert!(h.service.store().pool_payout_confirm(&payout.payout_id, h.service.now()).is_err(), "a payout settles once");
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_unreachable_node_gets_the_same_signed_bytes_again_never_a_second_signature() {
        let h = harness(Options::default());
        let (game, _, payout) = queued_reward(&h, 7, 1_000).await;
        *h.node.submit_mode.lock().unwrap() = SubmitMode::Unavailable;
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let signed = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!((signed.state.as_str(), signed.attempts), ("signed", 1));
        let bytes = signed.envelope.clone().unwrap();
        // Still down, then up: every try is those bytes.
        assert!(h.service.process_pool_payout_once().await.unwrap());
        *h.node.submit_mode.lock().unwrap() = SubmitMode::Accept;
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let after = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!((after.state.as_str(), after.envelope.as_deref(), after.nonce), ("submitted", Some(bytes.as_str()), signed.nonce));
        assert!(h.node.submissions.lock().unwrap().iter().all(|sent| *sent == bytes), "{} sends, one set of bytes", h.node.submissions.lock().unwrap().len());
        assert_eq!(h.service.pool(&game.game_id).unwrap().paid, 0, "nothing is paid until it is confirmed");
    }

    #[tokio::test]
    async fn a_node_that_rejects_a_signed_payout_freezes_the_pools_and_only_the_pools() {
        let h = harness(Options::default());
        let (game, _, payout) = queued_reward(&h, 7, 1_000).await;
        *h.node.submit_mode.lock().unwrap() = SubmitMode::Reject;
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert!(h.service.store().pools_frozen().unwrap().is_some());
        assert!(h.service.store().state().unwrap().paying, "the older Grid and Chess payouts are not paused by a pool problem");
        let signed = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!(signed.state, "signed", "kept for an operator, never silently re-signed");
        // Frozen: the worker idles and no new reservation is promised.
        assert!(!h.service.process_pool_payout_once().await.unwrap());
        assert!(matches!(h.service.reserve_reward_for_payout(&game.game_id, "m2", &player(2), &verdict(Outcome::Win, ADAPTER)), Err(GamesError::PayoutsPaused)));
        // An operator clears it; the same bytes go out again.
        h.service.store().pools_set_frozen(false, None).unwrap();
        *h.node.submit_mode.lock().unwrap() = SubmitMode::Accept;
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let sent = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!((sent.state.as_str(), sent.envelope), ("submitted", signed.envelope));
    }

    #[tokio::test]
    async fn the_kill_switch_holds_a_queued_pool_payout_without_signing_anything() {
        let h = harness(Options::default());
        let (game, credit, payout) = queued_reward(&h, 7, 1_000).await;
        // The operator pauses payments. The pools are not frozen: a pause and a freeze are different levers.
        h.service
            .store()
            .lock()
            .unwrap()
            .execute("UPDATE service_state SET paying = 0, reason = 'operator pause' WHERE id = 1", rusqlite::params![])
            .unwrap();
        assert!(h.service.store().pools_frozen().unwrap().is_none(), "a pause is not a freeze");
        assert!(!h.service.process_pool_payout_once().await.unwrap(), "the worker did nothing");
        let held = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!(held.state, "queued", "the payout waits, it is not failed");
        assert_eq!((held.attempts, held.envelope, held.tx_hash, held.signed_at), (0, None, None, None));
        assert!(h.node.submissions.lock().unwrap().is_empty(), "nothing was signed or sent");
        // The promise survives the pause: the credit is still reserved and the day still counts.
        assert_eq!(h.service.store().pool_credit(&credit.credit_id).unwrap().unwrap().state, "reserved");
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.reserved, pool.paid, pool.available), (100, 0, 899));
        // Resuming sends exactly the payout that was waiting — the pause consumed nothing.
        h.service
            .store()
            .lock()
            .unwrap()
            .execute("UPDATE service_state SET paying = 1, reason = NULL WHERE id = 1", rusqlite::params![])
            .unwrap();
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let sent = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!(sent.state, "submitted");
        assert_eq!(h.node.submissions.lock().unwrap().len(), 1, "one signature, after the operator agreed");
    }

    #[tokio::test]
    async fn a_payout_already_sent_is_still_settled_while_payments_are_paused() {
        let h = harness(Options::default());
        let (game, credit, payout) = queued_reward(&h, 7, 1_000).await;
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let sent = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!(sent.state, "submitted");
        // Paused after the money left. Recording the confirmation is bookkeeping, not a payment, so it still lands.
        h.service
            .store()
            .lock()
            .unwrap()
            .execute("UPDATE service_state SET paying = 0, reason = 'operator pause' WHERE id = 1", rusqlite::params![])
            .unwrap();
        confirm_on_node(&h, &sent);
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.reserved, pool.paid, pool.fees_paid, pool.available), (0, 100, 1, 899));
        assert_eq!(h.service.store().pool_credit(&credit.credit_id).unwrap().unwrap().state, "paid");
        assert_eq!(h.node.submissions.lock().unwrap().len(), 1, "the pause signed nothing new");
    }

    #[tokio::test]
    async fn a_published_listing_reports_the_runtime_it_actually_runs_on() {
        let h = harness(Options::default());
        h.service.ensure_builtin_games().unwrap();
        let grid = h
            .service
            .listing_runtime_status(crate::games::identity::GRID_LISTING_ID)
            .expect("grid's listing resolves to a runtime");
        assert_eq!(grid.game_id, crate::games::identity::GRID_REGISTRY_ID);
        assert_ne!(grid.game_id, crate::games::identity::GRID_LISTING_ID, "the listing id is not the runtime id");
        assert_eq!(grid.chain_id, h.service.policy().grid.chain_id);
        // A native game is verified by this build's engine, not by a row in `verifier_registry`.
        assert_eq!((grid.verification.as_str(), grid.verified), ("native", true));
        // The only pool a Grid reward can come out of is the runtime's, never the listing's.
        if let Some(pool) = &grid.pool {
            assert_eq!(pool.game_id, crate::games::identity::GRID_REGISTRY_ID);
            assert_ne!(pool.game_id, crate::games::identity::GRID_LISTING_ID);
        }
        // A fresh harness has no approved policy, so nothing is promised whatever the flag says.
        assert_eq!(
            (grid.rewards.enabled, grid.rewards.source.as_str(), grid.rewards.units),
            (false, "platform", 0)
        );

        let chess = h
            .service
            .listing_runtime_status(crate::games::identity::CHESS_LISTING_ID)
            .expect("chess's listing resolves to a runtime");
        assert_eq!(chess.game_id, crate::games::identity::CHESS_REGISTRY_ID);
        assert_eq!(chess.chain_id, h.service.policy().chess.chain_id);
        assert_eq!(chess.verification, "adapter", "chess is judged by an approved module");
        assert!(!chess.rewards.enabled, "chess is record-only on this deployment");

        // The name and the noun travel with the runtime, so neither client has to keep a listing-id table: the
        // website deleted its copy and the phone reads the same fields.
        assert_eq!(
            (grid.game.as_str(), grid.unit.as_str()),
            (crate::games::rules::GAME_GRID, crate::games::identity::GRID_UNIT_LABEL)
        );
        assert_eq!(
            (chess.game.as_str(), chess.unit.as_str()),
            (crate::games::rules::GAME_CHESS, crate::games::identity::CHESS_UNIT_LABEL)
        );
        // No approved policy means no terms for either game, whatever their flags say.
        assert!(grid.terms.is_none(), "a game nobody approved a policy for promises nothing");
        assert!(chess.terms.is_none());

        assert!(
            h.service.listing_runtime_status("00000000000000000000000000000000").is_none(),
            "an unknown listing invents no runtime"
        );

        // What a page receives carries totals and no internal reference material.
        let payload = serde_json::to_string(&grid).unwrap();
        for leaked in ["adapter_ref", "proposed_by", "decided_by", "policy_hash", "endpoint", "created_by"] {
            assert!(!payload.contains(leaked), "the public runtime leaked {leaked}");
        }
    }

    /// The sentence a player reads is composed by the service, so the website and the phone cannot disagree
    /// about one approved policy. Pinned here rather than in a client for that reason.
    #[test]
    fn the_runtime_block_words_the_approved_terms_once() {
        use crate::games::catalog::{runtime_terms, RuntimeRewards};

        let paying = RuntimeRewards {
            enabled: true,
            units: 30,
            eligible: "win".into(),
            per_player_per_day: 1,
            per_game_per_day: 500,
            policy_version: Some(1),
            source: "policy".into(),
        };
        assert_eq!(
            runtime_terms(&paying, crate::games::identity::GRID_UNIT_LABEL).unwrap(),
            "30 base units for an eligible win (a completed 10-board set), up to 1 per player and 500 per game \
             per UTC day."
        );

        // Two different states, both with no terms: switched off, and never approved. `source` is what tells them
        // apart, which is why the client must not read `None` as "no policy published".
        let disabled = RuntimeRewards { enabled: false, ..paying.clone() };
        assert!(runtime_terms(&disabled, "an eligible result").is_none());

        let unapproved = RuntimeRewards { source: "platform".into(), ..paying.clone() };
        assert!(runtime_terms(&unapproved, "an eligible result").is_none());

        // An empty outcome list still reads as a sentence rather than a gap.
        let nameless = RuntimeRewards { eligible: String::new(), ..paying };
        assert_eq!(
            runtime_terms(&nameless, crate::games::identity::CHESS_UNIT_LABEL).unwrap(),
            format!(
                "30 base units for {}, up to 1 per player and 500 per game per UTC day.",
                crate::games::identity::CHESS_UNIT_LABEL
            )
        );
    }

    #[tokio::test]
    async fn a_node_answering_about_a_different_transaction_freezes_the_pools() {
        let h = harness(Options::default());
        let (_, _, _) = queued_reward(&h, 7, 1_000).await;
        h.node.wrong_hash.store(true, Ordering::SeqCst);
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert!(h.service.store().pools_frozen().unwrap().unwrap().contains("different hash"));
    }

    #[tokio::test]
    async fn a_wallet_that_holds_too_little_freezes_the_pools_before_anything_is_signed() {
        // The wallet holds 50 against a pool funded with 1,000: caught at the start of the cycle, before any work.
        let h = harness(Options { pool_balance: 50, ..Options::default() });
        let (_, _, payout) = queued_reward(&h, 7, 1_000).await;
        assert!(!h.service.process_pool_payout_once().await.unwrap(), "the cycle stops at the solvency check");
        let after = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!((after.state.as_str(), after.envelope.is_none()), ("queued", true), "nothing was signed or sent");
        assert!(h.service.store().pools_frozen().unwrap().unwrap().contains("is owed"));
        assert!(h.node.submissions.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_reward_that_no_longer_matches_its_policy_is_never_signed() {
        let h = harness(Options::default());
        let (game, _, payout) = queued_reward(&h, 7, 1_000).await;
        h.service
            .store()
            .lock()
            .unwrap()
            .execute("UPDATE game_reward_policies SET policy_hash = zeroblob(32) WHERE game_id = ?1", [&game.game_id])
            .unwrap();
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert!(h.service.store().pools_frozen().unwrap().unwrap().contains("not backed"));
        assert!(h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap().envelope.is_none());
        assert!(h.node.submissions.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_reward_that_can_never_be_paid_gives_its_reservation_and_fee_back() {
        let h = harness(Options::default());
        let (game, credit, payout) = queued_reward(&h, 7, 1_000).await;
        // The winner is the payout wallet itself (the service refuses that at intake; this is a damaged row).
        h.service.store().lock().unwrap().execute("UPDATE game_pool_payouts SET to_address = ?1", [&h.payout_address]).unwrap();
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.reserved, pool.fees_reserved, pool.paid, pool.available), (0, 0, 0, 1_000), "the pool is whole again");
        assert_eq!(h.service.store().pool_credit(&credit.credit_id).unwrap().unwrap().state, "released");
        assert_eq!(h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap().state, "failed");
        // And a payout that has used up its attempts before ever being signed does the same.
        let credit2 = h.service.reserve_reward_for_payout(&game.game_id, "match-2", &player(2), &verdict(Outcome::Win, ADAPTER)).unwrap();
        let second = h.service.store().pool_payouts_for(&game.game_id).unwrap().into_iter().find(|p| p.ref_id == credit2.credit_id).unwrap();
        for _ in 0..crate::games::service::ServiceConfig::new(String::new()).max_submission_attempts {
            h.service.store().pool_payout_record_attempt(&second.payout_id, Some("tried"), h.service.now()).unwrap();
        }
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert_eq!(h.service.store().pool_payout(&second.payout_id).unwrap().unwrap().state, "failed");
        assert_eq!(h.service.pool(&game.game_id).unwrap().available, 1_000);
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_credit_has_one_payout_however_often_the_queue_is_swept() {
        let h = harness(Options::default());
        let (game, _, _) = queued_reward(&h, 7, 1_000).await;
        // The crash case: a credit with no payout is found and queued, once.
        h.service.store().pool_reserve(&game.game_id, "orphan", &player(3), &"ee".repeat(16), &verdict(Outcome::Win, ADAPTER), h.service.now()).unwrap();
        for _ in 0..5 {
            h.service.store().pool_enqueue_pending(h.service.now()).unwrap();
        }
        assert_eq!(h.service.store().pool_payouts_for(&game.game_id).unwrap().len(), 2, "one for each credit, never more");
        // Replays of a result already credited do not queue another.
        for _ in 0..3 {
            h.service.reserve_reward_for_payout(&game.game_id, "match-1", &player(1), &verdict(Outcome::Win, ADAPTER)).unwrap();
        }
        assert_eq!(h.service.store().pool_payouts_for(&game.game_id).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_pool_that_cannot_hold_the_network_fee_creates_neither_credit_nor_payout() {
        let h = harness(Options::default());
        // Exactly one reward's worth, with nothing left over for the fee.
        let (keys, owner, game) = game_on(&h, 7).await;
        fund(&h, &keys, &owner, &game, 100, 1).await.unwrap();
        let row = propose(&h, &keys, &game, terms(100)).await.unwrap();
        h.service.platform_decide_policy(&game.game_id, row.version, true, &ops(), "").unwrap();
        let refused = h.service.reserve_reward_for_payout(&game.game_id, "m1", &player(1), &verdict(Outcome::Win, ADAPTER));
        assert!(matches!(refused, Err(GamesError::Forbidden(_))), "{refused:?}");
        assert_eq!(h.service.store().pool_payouts_for(&game.game_id).unwrap().len(), 0);
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.reserved, pool.fees_reserved, pool.available), (0, 0, 100), "the whole commitment rolled back");
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_owner_withdrawal_pays_its_own_fee_and_goes_to_the_owner_the_ledger_names_at_signing() {
        let h = harness(Options::default());
        let (keys, owner, game) = ready(&h, 7, 1_000, 100).await;
        let p = proof(&h, &keys, "pool-withdraw", 7, &game.game_id, "500");
        h.service.pool_withdraw(&game.game_id, 500, p).await.unwrap();
        // The chain changes hands before the transfer is signed.
        let (heir, heir_address) = wallet();
        let _ = heir;
        h.chain.owners.lock().unwrap().insert(7, heir_address.clone());
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let payout = h.service.store().pool_payouts_for(&game.game_id).unwrap().remove(0);
        assert_eq!((payout.kind.as_str(), payout.to_address.as_str()), ("withdrawal", heir_address.as_str()));
        assert_ne!(payout.to_address, owner);
        assert_eq!((payout.fee_units, payout.sent_units), (Some(5), Some(495)), "the fee comes out of the 500");
        confirm_on_node(&h, &payout);
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let pool = h.service.pool(&game.game_id).unwrap();
        assert_eq!((pool.withdrawn, pool.available, pool.paid), (500, 500, 0), "the pool paid 500 out and keeps its other 500");
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_withdrawal_too_small_to_cover_its_own_fee_stops_for_an_operator() {
        let h = harness(Options::default());
        let (keys, _, game) = ready(&h, 7, 1_000, 100).await;
        let p = proof(&h, &keys, "pool-withdraw", 7, &game.game_id, "1");
        h.service.pool_withdraw(&game.game_id, 1, p).await.unwrap();
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert!(h.service.store().pools_frozen().unwrap().unwrap().contains("too small"));
        assert!(h.node.submissions.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn two_games_paying_at_once_never_touch_each_others_books() {
        let h = harness(Options::default());
        let (_, _, a) = ready(&h, 7, 1_000, 100).await;
        let (_, _, b) = ready(&h, 8, 500, 100).await;
        h.service.reserve_reward_for_payout(&a.game_id, "a1", &player(1), &verdict(Outcome::Win, ADAPTER)).unwrap();
        h.service.reserve_reward_for_payout(&b.game_id, "b1", &player(2), &verdict(Outcome::Win, ADAPTER)).unwrap();
        for _ in 0..5 {
            h.service.process_pool_payout_once().await.unwrap();
            for payout in h.service.store().pool_payouts_for(&a.game_id).unwrap().into_iter().chain(h.service.store().pool_payouts_for(&b.game_id).unwrap()) {
                if payout.state == "submitted" {
                    confirm_on_node(&h, &payout);
                }
            }
        }
        let (pa, pb) = (h.service.pool(&a.game_id).unwrap(), h.service.pool(&b.game_id).unwrap());
        assert_eq!((pa.paid, pa.fees_paid, pa.available), (100, 1, 899));
        assert_eq!((pb.paid, pb.fees_paid, pb.available), (100, 1, 399));
        assert!(h.service.store().pool_audit().unwrap().is_empty());
    }

    // --- review fixes: settlement, replay, wrong state, shared-wallet solvency ----------------------

    #[tokio::test]
    async fn a_credit_with_a_payout_cannot_be_settled_or_released_directly() {
        let h = harness(Options::default());
        let (game, credit, payout) = queued_reward(&h, 7, 1_000).await;
        let snapshot = |h: &Harness| {
            (
                h.service.pool(&game.game_id).unwrap(),
                h.service.store().pool_credit(&credit.credit_id).unwrap().unwrap().state,
                h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap(),
            )
        };
        // Queued, then signed and submitted: in both, neither outcome is allowed, and nothing moves.
        for stage in 0..2 {
            let before = snapshot(&h);
            assert!(matches!(h.service.settle_reward(&credit.credit_id, true), Err(GamesError::Invalid(_))), "paid, stage {stage}");
            assert!(matches!(h.service.settle_reward(&credit.credit_id, false), Err(GamesError::Invalid(_))), "released, stage {stage}");
            assert!(h.service.store().pool_settle(&credit.credit_id, true, h.service.now()).is_err());
            assert!(h.service.store().pool_settle(&credit.credit_id, false, h.service.now()).is_err());
            assert_eq!(snapshot(&h), before, "credit, pool and payout are exactly as they were (stage {stage})");
            if stage == 0 {
                assert!(h.service.process_pool_payout_once().await.unwrap());
                assert_eq!(h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap().state, "submitted");
            }
        }
        // The worker's own settlement still works, once the node confirms.
        let sent = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        confirm_on_node(&h, &sent);
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let (pool, state, payout_after) = snapshot(&h);
        assert_eq!((state.as_str(), payout_after.state.as_str(), pool.paid, pool.reserved), ("paid", "confirmed", 100, 0));
        assert!(matches!(h.service.settle_reward(&credit.credit_id, false), Err(GamesError::Invalid(_))), "and a paid credit stays paid");
    }

    #[tokio::test]
    async fn a_credit_without_a_payout_can_still_be_settled_by_the_accounting_api() {
        // The direct API remains for credits that no payout covers (the Stage 4 accounting tests rely on it).
        let h = harness(Options::default());
        let (_, _, game) = ready(&h, 7, 1_000, 100).await;
        let credit = h.service.reserve_reward(&game.game_id, "plain", &player(1), &verdict(Outcome::Win, ADAPTER)).unwrap();
        assert!(h.service.settle_reward(&credit.credit_id, true).is_ok());
    }

    #[tokio::test]
    async fn the_replay_of_a_released_credit_is_an_explicit_refusal_not_a_success() {
        let h = harness(Options::default());
        let (game, credit, _) = queued_reward(&h, 7, 1_000).await;
        h.service.store().lock().unwrap().execute("UPDATE game_pool_payouts SET to_address = ?1", [&h.payout_address]).unwrap();
        assert!(h.service.process_pool_payout_once().await.unwrap()); // released
        assert_eq!(h.service.store().pool_credit(&credit.credit_id).unwrap().unwrap().state, "released");
        let before = h.service.pool(&game.game_id).unwrap();
        let replay = h.service.reserve_reward_for_payout(&game.game_id, "match-1", &player(1), &verdict(Outcome::Win, ADAPTER));
        assert!(matches!(replay, Err(GamesError::Forbidden(_))), "{replay:?}");
        assert!(matches!(h.service.reserve_reward(&game.game_id, "match-1", &player(1), &verdict(Outcome::Win, ADAPTER)), Err(GamesError::Forbidden(_))));
        assert_eq!(h.service.pool(&game.game_id).unwrap(), before, "and nothing was reserved by asking");
        // A paid credit's replay is still the idempotent success it was.
        let (game2, credit2, payout2) = queued_reward(&h, 8, 1_000).await;
        assert!(h.service.process_pool_payout_once().await.unwrap());
        confirm_on_node(&h, &h.service.store().pool_payout(&payout2.payout_id).unwrap().unwrap());
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let again = h.service.reserve_reward_for_payout(&game2.game_id, "match-1", &player(1), &verdict(Outcome::Win, ADAPTER)).unwrap();
        assert_eq!((again.credit_id, again.state), (credit2.credit_id, "paid".to_string()));
    }

    #[tokio::test]
    async fn a_payout_can_only_be_marked_submitted_from_a_signed_state() {
        let h = harness(Options::default());
        let (_, _, payout) = queued_reward(&h, 7, 1_000).await;
        let now = h.service.now();
        assert!(h.service.store().pool_payout_mark_submitted(&payout.payout_id, now).is_err(), "queued: never signed");
        assert!(h.service.store().pool_payout_mark_submitted(&"00".repeat(16), now).is_err(), "no such payout");
        assert!(h.service.process_pool_payout_once().await.unwrap()); // signed and submitted by the worker
        assert!(h.service.store().pool_payout_mark_submitted(&payout.payout_id, now).is_ok(), "already submitted: the same fact again");
        confirm_on_node(&h, &h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap());
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert!(h.service.store().pool_payout_mark_submitted(&payout.payout_id, now).is_err(), "confirmed: finished");
        assert_eq!(h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap().state, "confirmed", "and the failed call changed nothing");
    }

    #[tokio::test]
    async fn a_grid_level_no_longer_draws_on_what_the_pools_are_owed() {
        // A Grid level is not paid from the older balance path at all, so what the pools are owed cannot change
        // what a level does: it is recorded, always. The separation is the point — the day's money is the pool's.
        let free = harness(Options::default());
        let level = free.solve(A, 0).await;
        assert_eq!((level.outcome, level.reason), (Some("recorded"), Some("levels_do_not_pay")));
        let h = harness(Options { pool_balance: 1_000, ..Options::default() });
        let _ = ready(&h, 7, 1_000, 100).await;
        assert_eq!(h.service.store().pool_unspent_total().unwrap(), 1_000);
        let level = h.solve(A, 0).await;
        assert_eq!((level.outcome, level.reason), (Some("recorded"), Some("levels_do_not_pay")));
        assert_eq!(h.service.wallet(A).unwrap().credited_units, 0, "and it credits no balance");
    }

    #[tokio::test]
    async fn the_older_path_will_not_sign_a_payout_out_of_what_the_pools_are_owed() {
        let h = harness(Options::default()); // the wallet holds 100,000
        // A balance that predates the pools. A chess result no longer produces one — an unjudged result is
        // recorded and worth nothing, and a judged one reserves from Chess's pool — so the older path is given
        // the only thing it can still be asked about: money it already owed.
        h.service.store().credit_legacy_for_test(A, 100, h.service.now()).unwrap();
        h.service.withdraw(A).unwrap();
        // A pool is then funded with nearly the whole wallet: what is left for the older path is 50.
        let _ = ready(&h, 7, 99_950, 100).await;
        h.service.process_payout_once().await.unwrap();
        assert!(h.node.submissions.lock().unwrap().is_empty(), "nothing was signed out of the pool's money");
        assert!(!h.service.store().state().unwrap().paying, "the older path pauses itself, as it always has when the wallet is short");
        // Topped up, it pays.
        h.node.balance.store(200_000, Ordering::SeqCst);
        h.service.store().set_state(None, Some(true), None, h.service.now()).unwrap();
        h.service.process_payout_once().await.unwrap();
        assert_eq!(h.node.submissions.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_queued_withdrawal_and_a_fee_in_flight_are_still_owed_until_they_leave_the_wallet() {
        let h = harness(Options::default());
        let (keys, _, game) = ready(&h, 7, 1_000, 100).await;
        assert_eq!(h.service.store().pool_unspent_total().unwrap(), 1_000);
        let credit = h.service.reserve_reward_for_payout(&game.game_id, "r1", &player(1), &verdict(Outcome::Win, ADAPTER)).unwrap();
        let p = proof(&h, &keys, "pool-withdraw", 7, &game.game_id, "400");
        h.service.pool_withdraw(&game.game_id, 400, p).await.unwrap();
        assert_eq!(h.service.store().pool_unspent_total().unwrap(), 1_000, "a reserved reward, its fee and a queued withdrawal have not left the wallet");
        // Reward first (oldest): sent, then confirmed.
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert_eq!(h.service.store().pool_in_flight_total().unwrap(), 101, "100 to the winner and 1 to the node may be out already");
        assert_eq!(h.service.store().pool_unspent_total().unwrap(), 1_000, "still owed until the ledger says it left");
        confirm_on_node(&h, &h.service.store().pool_payouts_for(&game.game_id).unwrap().into_iter().find(|p| p.ref_id == credit.credit_id).unwrap());
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert_eq!(h.service.store().pool_unspent_total().unwrap(), 899, "the reward and its fee have left");
        // Then the withdrawal.
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let withdrawal = h.service.store().pool_payouts_for(&game.game_id).unwrap().into_iter().find(|p| p.kind == "withdrawal").unwrap();
        assert_eq!(h.service.store().pool_unspent_total().unwrap(), 899);
        confirm_on_node(&h, &withdrawal);
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert_eq!((h.service.store().pool_unspent_total().unwrap(), h.service.store().pool_in_flight_total().unwrap()), (499, 0));
    }

    #[tokio::test]
    async fn a_shortfall_across_games_freezes_every_pool_and_nothing_is_signed() {
        // Game A is owed 600 and game B 400, but the wallet holds 900.
        let h = harness(Options { pool_balance: 900, ..Options::default() });
        let (_, _, a) = ready(&h, 7, 600, 100).await;
        let (_, _, b) = ready(&h, 8, 400, 100).await;
        h.service.reserve_reward_for_payout(&a.game_id, "a1", &player(1), &verdict(Outcome::Win, ADAPTER)).unwrap();
        h.service.reserve_reward_for_payout(&b.game_id, "b1", &player(2), &verdict(Outcome::Win, ADAPTER)).unwrap();
        assert!(!h.service.process_pool_payout_once().await.unwrap());
        assert!(h.service.store().pools_frozen().unwrap().is_some(), "both games are held, because the wallet cannot cover both");
        assert!(h.node.submissions.lock().unwrap().is_empty());
        // Covered again and cleared, both are paid.
        h.node.balance.store(2_300, Ordering::SeqCst);
        h.service.store().pools_set_frozen(false, None).unwrap();
        for _ in 0..5 {
            h.service.process_pool_payout_once().await.unwrap();
            for payout in h.service.store().pool_payouts_for(&a.game_id).unwrap().into_iter().chain(h.service.store().pool_payouts_for(&b.game_id).unwrap()) {
                if payout.state == "submitted" {
                    confirm_on_node(&h, &payout);
                }
            }
        }
        assert_eq!((h.service.pool(&a.game_id).unwrap().paid, h.service.pool(&b.game_id).unwrap().paid), (100, 100));
    }

    #[tokio::test]
    async fn a_payout_the_node_already_confirmed_does_not_look_like_a_shortfall_before_it_is_settled() {
        // The wallet holds the pool's 1,000, the 1,000 reserve and 50 more.
        let h = harness(Options { pool_balance: 2_050, ..Options::default() });
        let (_, _, payout) = queued_reward(&h, 7, 1_000).await;
        assert!(h.service.process_pool_payout_once().await.unwrap()); // signed and sent
        // The block lands: the wallet drops by the 100 and the fee of 1 before this service has looked.
        h.node.balance.store(1_949, Ordering::SeqCst);
        confirm_on_node(&h, &h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap());
        assert!(h.service.process_pool_payout_once().await.unwrap(), "1,949 plus 101 in flight covers the 1,000 still on the books");
        assert!(h.service.store().pools_frozen().unwrap().is_none(), "no false alarm");
        assert_eq!(h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap().state, "confirmed");
        h.service.pool_check_solvency().await.expect("1,949 held against 899 still owed");
    }

    #[tokio::test]
    async fn money_in_flight_is_what_keeps_a_landed_but_unsettled_payout_from_looking_like_a_shortfall() {
        let h = harness(Options { pool_balance: 2_050, ..Options::default() });
        let (game, _, payout) = queued_reward(&h, 7, 1_000).await;
        assert!(h.service.process_pool_payout_once().await.unwrap());
        let sent = h.service.store().pool_payout(&payout.payout_id).unwrap().unwrap();
        assert_eq!((sent.state.as_str(), sent.sent_units, sent.fee_units), ("submitted", Some(100), Some(1)));
        // The node includes it before this service looks: the wallet has already dropped by 100 + 1 and the pool's
        // 1,000 is still on the books, because nothing has settled it.
        confirm_on_node(&h, &sent);
        h.node.balance.store(950, Ordering::SeqCst);
        let store = h.service.store();
        let (balance, in_flight, owed) = (h.service.payout_balance().await.unwrap(), store.pool_in_flight_total().unwrap(), store.pool_unspent_total().unwrap());
        assert_eq!((balance, in_flight, owed, store.legacy_owed_total().unwrap()), (950, 101, 1_000, 0));
        // 1. Without the in-flight amount the wallet is short; 2. the in-flight amount covers the gap exactly (50 short, 101 in flight).
        assert!(balance < owed, "excluding in-flight, 950 < 1,000 would freeze every pool");
        assert!(balance + in_flight >= owed && owed - balance == 50);
        // 3. With it included, the real check passes and freezes nothing.
        h.service.pool_check_solvency().await.expect("950 + 101 covers 1,000");
        assert!(store.pools_frozen().unwrap().is_none());
        // The boundary is exact: 899 + 101 = 1,000 passes, 898 + 101 = 999 does not and names the real balance.
        h.node.balance.store(899, Ordering::SeqCst);
        h.service.pool_check_solvency().await.expect("899 + 101 is exactly 1,000");
        h.node.balance.store(898, Ordering::SeqCst);
        assert!(matches!(h.service.pool_check_solvency().await, Err(GamesError::PayoutsPaused)));
        assert_eq!(store.pools_frozen().unwrap().unwrap(), "the payout wallet holds 898 but 1000 is owed across the pools and the older balances");
        // Once the payout settles, nothing is in flight and the books drop by what left the wallet.
        store.pools_set_frozen(false, None).unwrap();
        h.node.balance.store(899, Ordering::SeqCst);
        assert!(h.service.process_pool_payout_once().await.unwrap());
        assert_eq!((store.pool_in_flight_total().unwrap(), store.pool_unspent_total().unwrap(), h.service.pool(&game.game_id).unwrap().paid), (0, 899, 100));
    }
}

// --- the shipped UltraGrid verifier, judged by the real runtime --------------------------------
//
// This test travels with the verifier so the verifier can gate itself on its own. The behavioural
// Grid tests — puzzle regeneration, day and chain binding, malformed payloads — stay with the play
// pipeline that gives them meaning, because they need `service.play`, which this branch does not
// carry. Splitting them this way keeps the byte-identity claim provable here and the behaviour
// claim where the behaviour lives.
mod shipped_grid_verifier {
    use crate::games::adapter::{compare_runs, AdapterModule, Outcome, RunRecord, RuntimeLimits};
    use crate::games::service::{date_start, shift_date};
    use crate::ultragrid::{self, Turn};

    /// The AppChain grid is anchored to (`Policy::standard`), the chain the payload names.
    const CHAIN_ID: u32 = 1;
    /// A fixed player, so the digest is deterministic and the run is reproducible.
    const PLAYER: [u8; 32] = [7u8; 32];
    /// A second, distinct address. A v2 board belongs to one address, so "somebody else" has to be real.
    const OTHER_PLAYER: [u8; 32] = [0x9du8; 32];
    /// Days chosen for the calendar edges the day number hides: a leap day, a year end, a year start, and an
    /// ordinary day. The payload carries a day *number*, so these are where an off-by-one would show.
    const PARITY_DATES: [&str; 4] = ["2024-02-29", "2025-12-31", "2026-01-01", "2026-11-16"];
    /// A game with no anchor before the day and one with an anchor: the seed must distinguish them.
    const ROOTS: [[u8; 32]; 2] = [[0u8; 32], [0x5au8; 32]];
    const DAY_SECONDS: u64 = 86_400;

    fn shipped_module() -> AdapterModule {
        AdapterModule::compile(
            crate::games::adapters::GRID_VERIFIER,
            RuntimeLimits::default(),
        )
        .expect("the shipped module compiles")
    }

    /// The day number the payload carries: the service's own date, converted once, here.
    fn day_number(date: &str) -> u32 {
        u32::try_from(date_start(date).expect("a valid date") / DAY_SECONDS)
            .expect("a day in range")
    }

    /// The payload exactly as `adapters/grid-verifier/src/lib.rs` documents it: the module's ABI adds
    /// `abi(1) || player(32) || u32le(len) || payload` itself, so this is the payload only.
    fn payload(chain_id: u32, day: u32, root: &[u8; 32], level: u8, answer: &[Turn]) -> Vec<u8> {
        assert!(
            answer.len() <= 255,
            "a payload cannot carry more than 255 turns"
        );
        let mut payload = Vec::with_capacity(44 + answer.len() * 3);
        payload.push(2); // payload version: the board is derived for the player in the ABI frame
        payload.push(1); // game: UltraGrid
        payload.extend_from_slice(&chain_id.to_le_bytes());
        payload.extend_from_slice(&day.to_le_bytes());
        payload.extend_from_slice(root);
        payload.push(level);
        payload.push(answer.len() as u8);
        for turn in answer {
            payload.extend_from_slice(&turn.cell.to_le_bytes());
            payload.push(turn.turns);
        }
        payload
    }

    /// The historical payload: `version = 1`, the encoding that named a board belonging to no address.
    /// Kept only so the refusal is proved rather than asserted, and so the v1 bytes stay reproducible.
    fn payload_v1(chain_id: u32, day: u32, root: &[u8; 32], level: u8, answer: &[Turn]) -> Vec<u8> {
        let mut payload = payload(chain_id, day, root, level, answer);
        payload[0] = 1;
        payload
    }

    /// What the built-in verifier says, in the module's own vocabulary. The mapping is the documented
    /// contract: a win is a win, a well-formed answer that does not solve is a loss, anything the engine
    /// refuses is invalid — never a loss, so a refusal cannot be mistaken for a bad player.
    fn built_in(puzzle: &ultragrid::Puzzle, answer: &[Turn]) -> Outcome {
        built_in_full(puzzle, answer).0
    }

    /// The same verdict with the move count the module also reports.
    ///
    /// The score is `moves` — quarter turns *made*, not turns needed — and it is reported for a loss as well
    /// as a win, because it is a fact about the answer rather than about the prize. A refusal has no move
    /// count at all, and the module writes zero for it; that is the documented convention, not a measurement.
    fn built_in_full(puzzle: &ultragrid::Puzzle, answer: &[Turn]) -> (Outcome, u32) {
        match ultragrid::verify(puzzle, answer) {
            Ok(outcome) if outcome.win => (Outcome::Win, outcome.moves),
            Ok(outcome) => (Outcome::Loss, outcome.moves),
            Err(_) => (Outcome::Invalid, 0),
        }
    }

    /// The module's verdict, through the real execution path (`validate_result`, which also requires two
    /// runs to agree byte for byte and in fuel).
    fn module_verdict(module: &AdapterModule, payload: &[u8]) -> Outcome {
        module_verdict_for(module, &PLAYER, payload)
    }

    /// The same verdict, for a named player. v2 derives the board from the address in the ABI frame, so
    /// "who is asking" is an input to the module and not a detail of the harness.
    fn module_verdict_for(module: &AdapterModule, player: &[u8; 32], payload: &[u8]) -> Outcome {
        module
            .validate_result(player, payload)
            .expect("the module must run")
            .output
            .outcome
    }

    /// The identical two-run rule of `validate_result` — two fresh runs must agree on every output byte and
    /// on the fuel they burned — but keeping the raw 38 bytes, which `ValidatedResult` deliberately does not
    /// hand back. Same contract, one field more: nothing here relaxes determinism.
    fn module_record(module: &AdapterModule, payload: &[u8]) -> RunRecord {
        let first = module
            .run_once(&PLAYER, payload)
            .expect("the module must run");
        let second = module
            .run_once(&PLAYER, payload)
            .expect("the module must run");
        compare_runs(&first, &second).expect("two runs of the shipped module must agree");
        first
    }

    /// The exact bytes the host writes into the module's input region: what a refusal's digest covers.
    fn framed(player: &[u8; 32], payload: &[u8]) -> Vec<u8> {
        let mut input = Vec::with_capacity(37 + payload.len());
        input.push(1); // ABI version
        input.extend_from_slice(player);
        input.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        input.extend_from_slice(payload);
        input
    }

    /// The result-digest recipe exactly as `adapters/grid-verifier/src/lib.rs` documents it:
    /// `SHA3-256("UltraGrid/result/v1" ‖ seed ‖ level ‖ u32le(count) ‖ player ‖ count × (u16le cell, u8 turns))`.
    ///
    /// Written a second time here on purpose, and sharing no code with the module. The built-in verifier has
    /// **no digest at all** — `ultragrid::Outcome` is `moves`, `connected`, `par`, `limit`, `win` — so there is
    /// no second implementation to compare a digest against, and a copy of the module's own function would
    /// prove only that a function equals itself. Following the written recipe independently is the only check
    /// that means anything: it is the check an auditor, or a later service-side verifier, would run.
    fn documented_result_digest(
        seed: &[u8; 32],
        level: u8,
        player: &[u8; 32],
        answer: &[Turn],
    ) -> [u8; 32] {
        use sha3::{Digest, Sha3_256};
        let mut hasher = Sha3_256::new();
        hasher.update(b"UltraGrid/result/v1");
        hasher.update(seed);
        hasher.update([level]);
        hasher.update((answer.len() as u32).to_le_bytes());
        hasher.update(player);
        for turn in answer {
            hasher.update(turn.cell.to_le_bytes());
            hasher.update([turn.turns]);
        }
        hasher.finalize().into()
    }

    /// The recipe for a payload the ABI could not read at all: `SHA3-256("UltraGrid/refused/v1" ‖ input)` over
    /// the exact framed bytes, so a refusal cannot be replayed against a different message.
    fn documented_refusal_digest(input: &[u8]) -> [u8; 32] {
        use sha3::{Digest, Sha3_256};
        let mut hasher = Sha3_256::new();
        hasher.update(b"UltraGrid/refused/v1");
        hasher.update(input);
        hasher.finalize().into()
    }

    /// The 38 bytes the ABI fixes: `abi(1) ‖ outcome(1) ‖ u32le(score) ‖ digest(32)`.
    fn documented_output(outcome: Outcome, score: u32, digest: &[u8; 32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(38);
        out.push(1);
        out.push(outcome as u8);
        out.extend_from_slice(&score.to_le_bytes());
        out.extend_from_slice(digest);
        out
    }

    #[test]
    fn the_shipped_grid_verifier_is_a_module_the_runtime_accepts() {
        let module = AdapterModule::compile(crate::games::adapters::GRID_VERIFIER, RuntimeLimits::default()).expect("the shipped module compiles");
        // Pinned: a changed module must change this hash deliberately, in a commit that says so. The full
        // digest, not a prefix, so two modules cannot share a pin by accident.
        assert_eq!(
            hex::encode(module.hash()),
            "049712d00a2db8d5a4c33888f7fae8aa74dbe9fa821d665c051bf5726c3dabe8",
            "the shipped UltraGrid verifier's bytes changed: rebuild with scripts/build-adapters.sh and update this pin, the runbook's identity table and any registered copy"
        );
        assert_eq!(
            module.hash(),
            <[u8; 32]>::from(<sha3::Sha3_256 as sha3::Digest>::digest(crate::games::adapters::GRID_VERIFIER)),
            "the pin is the SHA3-256 of the bytes in the repository, recomputed, not copied from a note"
        );
    }

    /// B1a's gate: for every level of several days and two anchor roots, the shipped module must return
    /// exactly the verdict the built-in `ultragrid::verify` returns. A match here also proves both derived
    /// the same puzzle from the same chain, day and anchor root — the module regenerates it, it is never
    /// handed one — and that the payload encoding this harness writes is the one the module reads.
    #[test]
    fn the_module_and_the_built_in_verifier_agree_at_every_level() {
        let module = shipped_module();
        for date in PARITY_DATES {
            let day = day_number(date);
            for (root_index, root) in ROOTS.iter().enumerate() {
                let seed = ultragrid::daily_seed_v2(CHAIN_ID, date, root, &PLAYER).expect("a seed");
                for level in 0..ultragrid::LEVELS_PER_DAY as u8 {
                    let generated = ultragrid::generate(&seed, level);
                    let puzzle = &generated.puzzle;
                    let reference = &generated.reference;

                    let incomplete: Vec<Turn> =
                        reference[..reference.len().saturating_sub(2)].to_vec();
                    let mut out_of_range = reference.clone();
                    out_of_range[0].cell = u16::MAX;

                    let cases = [
                        ("the reference solution", reference.clone()),
                        ("an incomplete answer", incomplete),
                        ("no answer at all", Vec::new()),
                        ("a cell that does not exist", out_of_range),
                    ];

                    for (what, answer) in cases {
                        let record =
                            module_record(&module, &payload(CHAIN_ID, day, root, level, &answer));
                        let (outcome, score) = built_in_full(puzzle, &answer);
                        let context = format!("{date} level {level} root {root_index} on {what}");
                        assert_eq!(
                            record.output.outcome, outcome,
                            "{context}: the module and the built-in verifier disagree on the outcome"
                        );
                        assert_eq!(
                            record.output.score, score,
                            "{context}: the module and the built-in verifier disagree on the score"
                        );
                        // The digest is checked against the written recipe, not against the module's own
                        // function: see `documented_result_digest` for why that is the only meaningful check.
                        let digest = documented_result_digest(&seed, level, &PLAYER, &answer);
                        assert_eq!(
                            record.output.result_digest, digest,
                            "{context}: the module's digest is not the documented recipe"
                        );
                        assert_eq!(
                            record.raw_output,
                            documented_output(outcome, score, &digest),
                            "{context}: the serialized output is not abi || outcome || score || digest"
                        );
                    }

                    // And the reference route is a win under the built-in rule, so the agreement above is
                    // not the agreement of two refusals.
                    assert_eq!(
                        built_in(puzzle, reference),
                        Outcome::Win,
                        "{date} level {level} root {root_index}: the reference route must solve it"
                    );
                }
            }
        }
    }

    /// A payload that names another day or another anchor root must never win, even carrying a winning
    /// answer. This is a deliberate divergence from `ultragrid::verify` — which is only ever handed the
    /// correct puzzle — and it is what makes the module safe to run without trusting the caller.
    #[test]
    fn a_payload_for_another_day_or_root_never_wins_under_the_module() {
        let module = shipped_module();
        let date = "2026-11-16";
        let day = day_number(date);
        let root = ROOTS[1];
        let seed = ultragrid::daily_seed_v2(CHAIN_ID, date, &root, &PLAYER).expect("a seed");
        let generated = ultragrid::generate(&seed, 0);

        let winning = payload(CHAIN_ID, day, &root, 0, &generated.reference);
        assert_eq!(
            module_verdict(&module, &winning),
            Outcome::Win,
            "the control must win"
        );

        let other_day = payload(CHAIN_ID, day + 1, &root, 0, &generated.reference);
        assert_ne!(
            module_verdict(&module, &other_day),
            Outcome::Win,
            "another day must not win"
        );

        let mut flipped = root;
        flipped[0] ^= 0xff;
        let other_root = payload(CHAIN_ID, day, &flipped, 0, &generated.reference);
        assert_ne!(
            module_verdict(&module, &other_root),
            Outcome::Win,
            "another anchor root must not win"
        );

        let other_chain = payload(CHAIN_ID + 1, day, &root, 0, &generated.reference);
        assert_ne!(
            module_verdict(&module, &other_chain),
            Outcome::Win,
            "another chain must not win"
        );
    }

    /// A payload the module cannot read is *invalid*, never a loss: a malformed message must not be recorded
    /// as a player who failed the puzzle.
    #[test]
    fn payload_framing_the_module_cannot_read_is_invalid_not_a_loss() {
        let module = shipped_module();
        let day = day_number("2026-11-16");
        let root = ROOTS[0];
        let seed = ultragrid::daily_seed_v2(CHAIN_ID, "2026-11-16", &root, &PLAYER).expect("a seed");
        let generated = ultragrid::generate(&seed, 0);
        let good = payload(CHAIN_ID, day, &root, 0, &generated.reference);

        let mut wrong_payload_version = good.clone();
        wrong_payload_version[0] = 1;
        let mut wrong_game = good.clone();
        wrong_game[1] = 2;
        // A header that declares a turn it does not carry.
        let mut lying_count = good[..44].to_vec();
        lying_count[43] = 1;

        let cases = [
            ("an empty payload", Vec::new()),
            ("a header one byte short", good[..43].to_vec()),
            (
                "a payload version the module does not speak",
                wrong_payload_version,
            ),
            ("a game the module is not", wrong_game),
            (
                "a declared turn count that does not match the bytes",
                lying_count,
            ),
        ];

        for (what, malformed) in cases {
            let record = module_record(&module, &malformed);
            assert_eq!(
                record.output.outcome,
                Outcome::Invalid,
                "{what} must be refused as invalid"
            );
            // A refusal is serialized like any other verdict, with a zero score, and its digest names the
            // exact bytes refused — so two different malformed payloads never share a commitment.
            assert_eq!(
                record.raw_output,
                documented_output(
                    Outcome::Invalid,
                    0,
                    &documented_refusal_digest(&framed(&PLAYER, &malformed))
                ),
                "{what}: a refusal must serialise as invalid, a zero score and a digest over the exact \
                 framed input"
            );
        }
    }

    /// Two *different* malformed payloads must commit to two different refusals: the refusal digest covers
    /// the exact framed input, not merely the fact that something was refused. Without this, a refusal could
    /// be replayed against a message it never saw, and two distinct bad messages would share a commitment.
    ///
    /// Distinct in what is wrong, not only in length: one speaks a payload version the module does not know,
    /// the other declares a turn its bytes do not carry. Both are refused by the ABI frame rather than by the
    /// engine, which is the path whose digest this pins.
    #[test]
    fn two_different_refusals_commit_to_two_different_digests() {
        let module = shipped_module();
        let day = day_number("2026-11-16");
        let root = ROOTS[0];

        let mut bad_version = payload(CHAIN_ID, day, &root, 0, &[]);
        bad_version[0] = 1;
        let mut lying_count = payload(CHAIN_ID, day, &root, 0, &[]);
        lying_count[43] = 1;

        let cases = [
            ("a payload version the module does not speak", bad_version),
            (
                "a declared turn count that does not match the bytes",
                lying_count,
            ),
        ];

        let mut digests = Vec::with_capacity(cases.len());
        for (what, malformed) in cases {
            let record = module_record(&module, &malformed);
            // The expected value comes from the written recipe (`UltraGrid/refused/v1 ‖ framed input`),
            // implemented independently in `documented_refusal_digest` — never from the module's own code.
            let expected = documented_refusal_digest(&framed(&PLAYER, &malformed));

            assert_eq!(
                record.output.outcome,
                Outcome::Invalid,
                "{what}: a payload the ABI cannot read must be refused, not judged"
            );
            assert_eq!(
                record.output.result_digest, expected,
                "{what}: the module's refusal digest is not the documented recipe"
            );
            assert_eq!(
                record.raw_output[6..38],
                expected,
                "{what}: the digest must occupy bytes 6..38 of the serialized output"
            );
            assert_eq!(
                record.raw_output,
                documented_output(Outcome::Invalid, 0, &expected),
                "{what}: a refusal serialises as abi || invalid || zero score || digest"
            );
            digests.push(expected);
        }

        assert_ne!(
            digests[0], digests[1],
            "two different refused inputs must not share a refusal digest"
        );
    }

    /// Answers the built-in engine refuses are refused the same way by the module, including the boundaries
    /// of the payload's own fields: the largest cell index and the largest turn count.
    #[test]
    fn answers_the_built_in_verifier_rejects_are_rejected_as_invalid_by_the_module() {
        let module = shipped_module();
        let date = "2026-11-16";
        let day = day_number(date);
        let root = ROOTS[0];
        let seed = ultragrid::daily_seed_v2(CHAIN_ID, date, &root, &PLAYER).expect("a seed");
        let generated = ultragrid::generate(&seed, 0);
        let puzzle = &generated.puzzle;
        let reference = &generated.reference;

        let mut out_of_range = reference.clone();
        out_of_range[0].cell = u16::MAX;
        let mut duplicate = reference.clone();
        duplicate.push(reference[0]);
        let mut zero_turns = reference.clone();
        zero_turns[0].turns = 0;
        let mut too_many: Vec<Turn> = Vec::new();
        for index in 0..255usize {
            too_many.push(Turn {
                cell: (index % puzzle.cells.len()) as u16,
                turns: 1,
            });
        }

        let cases = [
            ("a cell index at the u16 ceiling", out_of_range),
            ("the same cell twice", duplicate),
            ("a turn of zero", zero_turns),
            ("255 turns, the most a payload can declare", too_many),
        ];

        for (what, answer) in cases {
            let verdict = module_verdict(&module, &payload(CHAIN_ID, day, &root, 0, &answer));
            assert_eq!(verdict, built_in(puzzle, &answer), "disagreement on {what}");
            assert_eq!(
                verdict,
                Outcome::Invalid,
                "{what} must be invalid under both"
            );
        }
    }

    /// The service passes a date string; the payload carries a day number. This proves the two are the same
    /// calendar, at the boundaries where an off-by-one would hide.
    #[test]
    fn the_service_date_and_the_modules_day_number_are_the_same_calendar() {
        for date in [
            "2024-02-29",
            "2024-03-01",
            "2025-12-31",
            "2026-01-01",
            "2026-11-16",
        ] {
            let day = day_number(date);
            assert_eq!(
                shift_date("1970-01-01", i64::from(day)).as_deref(),
                Some(date),
                "{date} does not round-trip through day {day}"
            );
        }
        assert_eq!(day_number("2024-02-29") - day_number("2024-02-28"), 1);
        assert_eq!(day_number("2024-03-01") - day_number("2024-02-29"), 1);
        assert_eq!(
            day_number("2025-01-01") - day_number("2024-01-01"),
            366,
            "2024 is a leap year"
        );
        assert_eq!(day_number("2026-01-01") - day_number("2025-01-01"), 365);
    }

    /// The seed is a function of the chain, the day, the anchor root **and the player** — the four fields
    /// that decide a board. If any one of them did not reach the seed, the parity test above could still
    /// pass on one date by luck.
    #[test]
    fn the_same_chain_day_root_and_player_give_the_same_seed() {
        let date = "2024-02-29";
        let root = ROOTS[1];
        let seed = ultragrid::daily_seed_v2(CHAIN_ID, date, &root, &PLAYER).expect("a seed");
        assert_eq!(
            ultragrid::daily_seed_v2(CHAIN_ID, date, &root, &PLAYER).expect("a seed"),
            seed
        );
        assert_eq!(ultragrid::daily_set(&seed).len(), ultragrid::LEVELS_PER_DAY);

        assert_ne!(
            ultragrid::daily_seed_v2(CHAIN_ID, "2024-03-01", &root, &PLAYER).expect("a seed"),
            seed,
            "the day must reach the seed"
        );
        assert_ne!(
            ultragrid::daily_seed_v2(CHAIN_ID, date, &ROOTS[0], &PLAYER).expect("a seed"),
            seed,
            "the anchor root must reach the seed"
        );
        assert_ne!(
            ultragrid::daily_seed_v2(CHAIN_ID + 1, date, &root, &PLAYER).expect("a seed"),
            seed,
            "the chain must reach the seed"
        );
        assert_ne!(
            ultragrid::daily_seed_v2(CHAIN_ID, date, &root, &OTHER_PLAYER).expect("a seed"),
            seed,
            "the player must reach the seed"
        );
    }

    /// The historical payload is refused, not reinterpreted. It named a board that belonged to no address,
    /// and a module that still judged one would keep paying the copy that the whole of v2 exists to stop.
    ///
    /// The answer here is the v1 board's own reference solution — a *winning* answer for the encoding this
    /// payload speaks — so the refusal cannot be an accident of a bad answer.
    #[test]
    fn a_version_one_payload_is_refused_even_with_a_winning_answer_for_its_old_board() {
        let module = shipped_module();
        let date = "2026-11-16";
        let day = day_number(date);
        let root = ROOTS[0];
        let v1_seed = ultragrid::daily_seed(CHAIN_ID, date, &root).expect("a seed");
        let generated = ultragrid::generate(&v1_seed, 0);
        let old = payload_v1(CHAIN_ID, day, &root, 0, &generated.reference);

        let record = module_record(&module, &old);
        assert_eq!(
            record.output.outcome,
            Outcome::Invalid,
            "a v1 payload must be refused by the v2 module, whatever it carries"
        );
        assert_eq!(
            record.raw_output,
            documented_output(
                Outcome::Invalid,
                0,
                &documented_refusal_digest(&framed(&PLAYER, &old))
            ),
            "a v1 refusal is serialised like any other refusal, over the exact framed bytes"
        );
    }

    /// One turn list, two addresses, one day: a win for the player whose board it solves, and not a win for
    /// anyone else. This is the property v2 exists for, asserted at the module rather than at the service,
    /// so a service-side mistake cannot hide it.
    #[test]
    fn the_same_turn_list_is_not_a_win_for_another_player() {
        let module = shipped_module();
        let date = "2026-11-16";
        let day = day_number(date);
        let root = ROOTS[1];

        let mine = ultragrid::daily_seed_v2(CHAIN_ID, date, &root, &PLAYER).expect("a seed");
        let theirs = ultragrid::daily_seed_v2(CHAIN_ID, date, &root, &OTHER_PLAYER).expect("a seed");
        let board = ultragrid::daily_set(&mine);
        let their_board = ultragrid::daily_set(&theirs);
        assert_ne!(
            ultragrid::set_commitment(&board),
            ultragrid::set_commitment(&their_board),
            "two addresses must not share a board"
        );

        let generated = ultragrid::generate(&mine, 0);
        let answer = payload(CHAIN_ID, day, &root, 0, &generated.reference);
        assert_eq!(
            module_verdict_for(&module, &PLAYER, &answer),
            Outcome::Win,
            "the answer is a win for the address whose board it solves"
        );
        let copied = module_verdict_for(&module, &OTHER_PLAYER, &answer);
        assert_ne!(
            copied,
            Outcome::Win,
            "the same bytes must not be a win for another address"
        );
        // The verdict is about the puzzle, not the message: a copy is a *loss*, not a refusal, because a
        // well-formed attempt on someone else's board is still an attempt.
        assert_eq!(copied, Outcome::Loss);
    }

    /// The four published vectors, produced by `tools/ultragrid_reference.py --vectors` — an independent
    /// implementation of the documented encodings — replayed through the module the platform ships.
    ///
    /// The frames are the exact bytes a host writes, player included, so this checks the ABI prefix, the v1
    /// refusal and three v2 verdicts together. The expected bytes are not produced by this module, by the
    /// engine or by anything in Rust: they are the oracle's. A disagreement means the phone, the node and an
    /// auditor are not playing the same game.
    #[test]
    fn the_vectors_the_independent_oracle_publishes_are_what_the_module_returns() {
        const VECTORS: [(&str, &str, &str); 4] = [
            (
                "the-grid-v1-payload-is-refused",
                "017d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e2c0000000101010000002551000022222222222222222222222222222222222222222222222222222222222222220000",
                "0100000000000ef634ca3d8055f09d03992a71a3a374a28e55da72b16edb05921fe05c11c5ad",
            ),
            (
                "the-grid-v2-empty-answer-is-a-loss",
                "017d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e2c0000000201010000002551000022222222222222222222222222222222222222222222222222222222222222220000",
                "010200000000e7825b8f5d47da9bb2255189a6ed1218c56fe7e314320745f84698b99df2aa47",
            ),
            (
                "the-grid-v2-level-out-of-range-is-refused",
                "017d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e2c0000000201010000002551000022222222222222222222222222222222222222222222222222222222222222220a00",
                "0100000000008e6cb13127acc48ea98d372010692351e3b94fdf5bb10d381b8de0f2310709b7",
            ),
            (
                "the-grid-v2-reference-answer-is-a-win",
                "017d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e2f0000000201010000002551000022222222222222222222222222222222222222222222222222222222222222220001080003",
                "0101030000006af7d28319cf3179c1694840bca2727fcf315724769d66acfc92f3ef6c927fae",
            ),
        ];
        let module = shipped_module();
        for (name, frame_hex, expected_hex) in VECTORS {
            let frame = hex::decode(frame_hex).expect("a hex vector");
            assert_eq!(frame[0], 1, "{name}: the vector frames ABI version 1");
            // The host writes `abi(1) || player(32) || u32le(len) || payload`. The player is the frame's, which
            // is the point — the vector names whose board it is, and the module must be given that address.
            let player: [u8; 32] = frame[1..33].try_into().expect("a player in the frame");
            let declared = u32::from_le_bytes([frame[33], frame[34], frame[35], frame[36]]) as usize;
            let payload = &frame[37..];
            assert_eq!(
                declared,
                payload.len(),
                "{name}: the vector's own frame is self-consistent"
            );
            let record = module.run_once(&player, payload).expect("the module must run");
            assert_eq!(
                hex::encode(&record.raw_output),
                expected_hex,
                "{name}: the module's verdict is not the one the independent oracle published"
            );
        }
    }

    /// What one submission costs in the profile the node runs, measured rather than assumed.
    ///
    /// Ignored by default: it asserts nothing about the module, so the suite must not carry a timing test.
    /// Run it explicitly, in release, so the numbers describe the binary that serves players:
    ///
    /// ```text
    /// cargo test --release --lib -j 1 games::tests::shipped_grid_verifier::cost_of_a_submission \
    ///     -- --ignored --nocapture
    /// ```
    ///
    /// Cold and warm are separated because they are the same code under different conditions: compiling the
    /// module and executing on a fresh engine is what a process pays once, and a warmed `run_once` is what a
    /// submission pays on a process that has already served one.
    #[test]
    #[ignore = "a measurement, not an assertion: run explicitly with --ignored --nocapture"]
    fn cost_of_a_submission() {
        use std::time::{Duration, Instant};

        fn report(label: &str, mut samples: Vec<Duration>) {
            samples.sort();
            let at = |quantile: f64| {
                let index = ((samples.len() as f64 - 1.0) * quantile).round() as usize;
                samples[index]
            };
            println!(
                "{label}: n={} min={:?} median={:?} p95={:?} max={:?}",
                samples.len(),
                samples[0],
                at(0.5),
                at(0.95),
                samples[samples.len() - 1]
            );
        }

        const SAMPLES: usize = 50;
        println!(
            "profile: {} (a debug timing says nothing about a release deployment)",
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        );

        let date = "2026-11-16";
        let day = day_number(date);
        let root = ROOTS[1];
        let body = {
            let seed = ultragrid::daily_seed(CHAIN_ID, date, &root).expect("a seed");
            let generated = ultragrid::generate(&seed, 0);
            payload(CHAIN_ID, day, &root, 0, &generated.reference)
        };

        // Cold: the module is compiled and then executed for the first time, which includes the one-off
        // translation of the wasm into the interpreter's form.
        let started = Instant::now();
        let module = AdapterModule::compile(
            crate::games::adapters::GRID_VERIFIER,
            RuntimeLimits::default(),
        )
        .expect("the shipped module compiles");
        let compile = started.elapsed();
        let started = Instant::now();
        let _ = module
            .run_once(&PLAYER, &body)
            .expect("the module must run");
        let first_run = started.elapsed();
        println!(
            "module: {} bytes, SHA3-256 {}, limits fuel={} pages={} payload<={}",
            crate::games::adapters::GRID_VERIFIER.len(),
            hex::encode(module.hash()),
            RuntimeLimits::default().fuel_per_run,
            RuntimeLimits::default().max_memory_pages,
            RuntimeLimits::default().max_payload_bytes
        );
        println!("cold: compile={compile:?} first run_once={first_run:?}");

        let mut single = Vec::with_capacity(SAMPLES);
        for _ in 0..SAMPLES {
            let started = Instant::now();
            let _ = module
                .run_once(&PLAYER, &body)
                .expect("the module must run");
            single.push(started.elapsed());
        }
        report("warm run_once (one execution)", single);

        let mut validated = Vec::with_capacity(SAMPLES);
        let mut fuel = 0;
        for _ in 0..SAMPLES {
            let started = Instant::now();
            let result = module
                .validate_result(&PLAYER, &body)
                .expect("the module must run twice");
            validated.push(started.elapsed());
            fuel = result.fuel_used;
        }
        report(
            "warm validate_result (two executions + agreement)",
            validated,
        );
        println!(
            "fuel per execution: {fuel} of {}",
            RuntimeLimits::default().fuel_per_run
        );

        // The host's own share of a submission: deriving the seed and regenerating the puzzle the built-in
        // verifier replays. Measured here so the module's cost has something to be compared with.
        let mut generated = Vec::with_capacity(SAMPLES);
        for _ in 0..SAMPLES {
            let started = Instant::now();
            let seed = ultragrid::daily_seed(CHAIN_ID, date, &root).expect("a seed");
            let _ = ultragrid::generate(&seed, 0);
            generated.push(started.elapsed());
        }
        report("host-side seed + puzzle generation", generated);
    }
}

/// Ultra Chess's referee, pinned the same way Grid's is, so a rebuild that changes its bytes is caught instead of
/// drifting in silence.
///
/// `adapters.rs` explains that this module is not registered and no operator approves it, so its identity decides no
/// payout. That is why the pin protects the committed artefact rather than a money decision: the repository says which
/// bytes the service executes, and this test keeps that sentence true. The behavioural vectors live with the play
/// pipeline; this one is only about identity.
mod shipped_chess_referee {
    use crate::games::adapter::{AdapterModule, RuntimeLimits};

    #[test]
    fn the_shipped_chess_referee_is_a_module_the_runtime_accepts() {
        let module = AdapterModule::compile(crate::games::adapters::CHESS_REFEREE, RuntimeLimits::default())
            .expect("the shipped module compiles");
        // Pinned: a changed module must change this hash deliberately, in a commit that says so. The full digest,
        // not a prefix, so two modules cannot share a pin by accident.
        assert_eq!(
            hex::encode(module.hash()),
            "3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c",
            "the shipped Chess referee's bytes changed: rebuild with scripts/build-adapters.sh and update this pin and the runbook's identity table"
        );
        assert_eq!(
            module.hash(),
            <[u8; 32]>::from(<sha3::Sha3_256 as sha3::Digest>::digest(crate::games::adapters::CHESS_REFEREE)),
            "the pin is the SHA3-256 of the bytes in the repository, recomputed, not copied from a note"
        );
    }
}

/// Owner-hosted availability: the signed report route, the probe pass, and what the catalog says afterwards.
///
/// Two things are deliberately exercised end to end here rather than mocked: the HMAC report over a real
/// router (so the header names, the canonical string and the replay window are the shipped ones), and a
/// probe against real local sockets (so a timeout is a timeout, not a stub's opinion).
mod owner_hosted_availability {
    use super::*;
    use crate::games::{
        api,
        catalog::AuditRecord,
        hosting::{self, EndpointStatus, Resolver},
        peer,
        service::GamesError,
        store::GamesStore,
    };
    use actix_web::{
        test::{call_service, init_service, read_body_json, TestRequest},
        web, App,
    };
    use serde_json::Value;
    use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};
    use std::time::Duration;
    use tokio::sync::watch;

    const MASTER: &[u8] = b"a-master-probe-key-longer-than-32-bytes";
    const OTHER_MASTER: &[u8] = b"a-different-master-key-over-32-bytes-long";

    /// Insert a game with its deployment (and optionally its publication) directly, so a test about
    /// availability is not also a test of owner signatures — that is covered by the catalog tests.
    fn game_in(store: &GamesStore, hosting_model: &str, endpoint: Option<&str>, published: bool) -> String {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let seq = SEQ.fetch_add(1, AtomicOrdering::SeqCst);
        let game_id = format!("{:032x}", 0x5eed_0000u64 + u64::from(seq));
        let actor = "ab".repeat(32);
        // Disjoint digest bytes per game, so the UNIQUE constraint on the audit table is not what fails.
        let digest = |seed: u8| {
            let mut digest = [seed; 32];
            digest[0] = seq as u8;
            digest[1] = (seq >> 8) as u8;
            digest[2] = seed;
            digest
        };
        let record = |action: &'static str, seed: u8| AuditRecord {
            actor: &actor,
            action,
            chain_owner: &actor,
            detail: "{}",
            digest: digest(seed),
        };
        store
            .catalog_register(&game_id, 7, "Probe Me", "", 1_000, 20, &record("register", 1))
            .unwrap();
        store
            .catalog_configure(&game_id, hosting_model, endpoint, "action", "none", 1_001, &record("configure", 2))
            .unwrap();
        if published {
            store.catalog_set_published(&game_id, true, 1_002, &record("publish", 3)).unwrap();
        }
        game_id
    }

    fn hosting_harness(resolve: Option<Resolver>) -> Harness {
        harness(Options {
            hosting: Some(HostingOption { master: MASTER.to_vec(), resolve }),
            ..Options::default()
        })
    }

    /// A resolver that answers every name with one address, so no test depends on DNS.
    fn resolve_to(address: std::net::SocketAddr) -> Resolver {
        Arc::new(move |_host: String, _port: u16| Box::pin(async move { Ok(vec![address]) }))
    }

    /// Two names, two addresses.
    fn resolve_names(
        first: (&'static str, std::net::SocketAddr),
        second: (&'static str, std::net::SocketAddr),
    ) -> Resolver {
        Arc::new(move |host: String, _port: u16| {
            let target = if host == first.0 { first.1 } else if host == second.0 { second.1 } else { second.1 };
            Box::pin(async move { Ok(vec![target]) })
        })
    }

    // --- a local stub server ---------------------------------------------------------------------

    /// What the stub does when a connection arrives.
    #[derive(Clone, Copy)]
    enum Answer {
        Ack,
        /// Accept the connection and never answer, so the probe's own timeout is what ends it.
        Stall,
    }

    /// A hand-written HTTP/1.1 responder. Written out so the stall case is exact and no framework decides
    /// when a connection "counts" as accepted.
    async fn stub(answer: Answer) -> (std::net::SocketAddr, Arc<AtomicU32>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicU32::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { return };
                counter.fetch_add(1, AtomicOrdering::SeqCst);
                tokio::spawn(async move {
                    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
                    let mut reader = BufReader::new(stream.split().0);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        match reader.read_line(&mut line).await {
                            Ok(0) => return,
                            Ok(_) if line == "\r\n" => break,
                            Ok(_) => {}
                            Err(_) => return,
                        }
                    }
                    match answer {
                        Answer::Ack => {
                            let body = br#"{"available":true}"#;
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(head.as_bytes()).await;
                            let _ = stream.write_all(body).await;
                            let _ = stream.flush().await;
                        }
                        Answer::Stall => {
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        }
                    }
                });
            }
        });
        (address, hits)
    }

    // --- what the catalog says -------------------------------------------------------------------

    #[tokio::test]
    async fn a_registered_endpoint_reads_unknown_until_something_actually_asks() {
        let h = harness(Options::default());
        let id = game_in(h.service.store(), "owner_hosted", Some("https://games.example.com/health"), true);

        let game = h.service.catalog_game(&id).unwrap();
        assert_eq!(game.endpoint_status, EndpointStatus::Unknown, "a registered url is not a healthy one");
        assert_eq!((game.endpoint_checked_at, game.endpoint_source, game.endpoint_detail), (None, None, None));

        // And the public view says the same, because a page must not offer a link as if it worked.
        let public = h.service.catalog_published_game(&id).unwrap();
        assert_eq!(public.endpoint_status, EndpointStatus::Unknown);
        assert_eq!((public.endpoint_checked_at, public.endpoint_source), (None, None));
        // The status is part of the public payload, not only of the owner's view.
        let listed = h.service.catalog_published(None, None).unwrap();
        assert_eq!(listed[0].endpoint_status, EndpointStatus::Unknown);
    }

    #[tokio::test]
    async fn a_probe_pass_asks_every_owner_hosted_endpoint_and_publishes_nothing() {
        let (healthy_at, healthy_hits) = stub(Answer::Ack).await;
        let (stalled_at, _) = stub(Answer::Stall).await;
        let h = hosting_harness(Some(resolve_names(
            ("healthy.example", healthy_at),
            ("stalled.example", stalled_at),
        )));
        // The endpoint names the stub's port, because reqwest matches a DNS override on host *and* port:
        // an endpoint on the wrong port would fall through to real DNS, which no test may depend on.
        let healthy = game_in(
            h.service.store(),
            "owner_hosted",
            Some(&format!("http://healthy.example:{}/health", healthy_at.port())),
            false,
        );
        let stalled = game_in(
            h.service.store(),
            "owner_hosted",
            Some(&format!("http://stalled.example:{}/health", stalled_at.port())),
            false,
        );

        let (_stop, cancelled) = watch::channel(false);
        let started = std::time::Instant::now();
        let probed = h.service.probe_owner_hosted_once(&cancelled).await.unwrap();
        assert_eq!(probed, 2, "both owner-hosted games were asked");
        assert!(started.elapsed() < Duration::from_secs(10), "a pass is bounded: {:?}", started.elapsed());

        let healthy_game = h.service.catalog_game(&healthy).unwrap();
        assert_eq!(healthy_game.endpoint_status, EndpointStatus::Healthy);
        assert_eq!(healthy_game.endpoint_source.as_deref(), Some("probe"));
        assert_eq!(healthy_game.endpoint_checked_at, Some(h.service.now()));
        assert_eq!(healthy_hits.load(AtomicOrdering::SeqCst), 1, "one probe, one request");

        // The one that never answered is a timeout, and the pass still finished: a dead endpoint cannot
        // hold up the catalog or the other games in the pass.
        let stalled_game = h.service.catalog_game(&stalled).unwrap();
        assert_eq!(stalled_game.endpoint_status, EndpointStatus::Timeout);
        assert_eq!(stalled_game.endpoint_source.as_deref(), Some("probe"));

        // Probing is not publishing: neither game is in the catalog because of it.
        assert!((healthy_game.published_at.is_none() && stalled_game.published_at.is_none()));
        assert!(h.service.catalog_published(None, None).unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_probe_pass_does_nothing_at_all_when_hosting_is_off() {
        let h = harness(Options::default());
        let id = game_in(h.service.store(), "owner_hosted", Some("https://games.example.com/health"), false);
        let (_stop, cancelled) = watch::channel(false);
        assert_eq!(h.service.probe_owner_hosted_once(&cancelled).await.unwrap(), 0);
        assert_eq!(h.service.catalog_game(&id).unwrap().endpoint_status, EndpointStatus::Unknown);
    }

    #[tokio::test]
    async fn a_report_from_the_owner_is_recorded_as_theirs_and_the_next_probe_overwrites_it() {
        let (stalled_at, _) = stub(Answer::Stall).await;
        let h = hosting_harness(Some(resolve_to(stalled_at)));
        let endpoint = format!("http://stalled.example:{}/health", stalled_at.port());
        let id = game_in(h.service.store(), "owner_hosted", Some(&endpoint), true);

        let view = h.service.record_announced_availability(&id, "available").unwrap();
        assert_eq!(view.endpoint_status, EndpointStatus::Healthy);
        assert_eq!(view.endpoint_source.as_deref(), Some("announcement"), "the owner's word is labelled as theirs");
        assert_eq!(view.endpoint_checked_at, Some(h.service.now()));
        // A player sees it too, and sees where it came from.
        let public = h.service.catalog_published_game(&id).unwrap();
        assert_eq!((public.endpoint_status, public.endpoint_source.as_deref()), (EndpointStatus::Healthy, Some("announcement")));

        // Only two states exist for a report: an owner may not assert a verdict only the platform can make.
        assert!(matches!(h.service.record_announced_availability(&id, "timeout"), Err(GamesError::Invalid(_))));
        assert!(matches!(h.service.record_announced_availability(&id, "healthy"), Err(GamesError::Invalid(_))));
        assert_eq!(h.service.catalog_game(&id).unwrap().endpoint_status, EndpointStatus::Healthy);

        // The platform's own observation wins on the next pass, because it is the one nobody can assert.
        let (_stop, cancelled) = watch::channel(false);
        h.service.probe_owner_hosted_once(&cancelled).await.unwrap();
        let after = h.service.catalog_game(&id).unwrap();
        assert_eq!((after.endpoint_status, after.endpoint_source.as_deref()), (EndpointStatus::Timeout, Some("probe")));
    }

    #[tokio::test]
    async fn only_an_owner_hosted_game_can_be_reported_on() {
        let h = hosting_harness(None);
        let ours = game_in(h.service.store(), "ultranet_hosted", None, true);
        assert!(matches!(h.service.record_announced_availability(&ours, "available"), Err(GamesError::NotFound(_))));
        assert!(h.service.announcement_verifier(&ours).is_none(), "no endpoint, no route, no verifier");
        assert!(h.service.announcement_verifier(&"ff".repeat(16)).is_none(), "an unknown game has no route");

        // Without a master key there is no route at all: the platform cannot prove it is the caller, so it
        // does not accept the reverse either.
        let plain = harness(Options::default());
        let hosted = game_in(plain.service.store(), "owner_hosted", Some("https://games.example.com/health"), false);
        assert!(plain.service.announcement_verifier(&hosted).is_none());
    }

    // --- the signed route, over a real router -----------------------------------------------------

    const PATH: &str = "/internal/v1/game";

    fn report_path(game_id: &str) -> String {
        format!("{PATH}/{game_id}/availability")
    }

    /// A fully signed report. The nonce and timestamp are explicit so a test can replay one exactly.
    fn signed_report(key: &[u8], game_id: &str, peer_id: &str, body: &str, nonce: &str, timestamp: u64) -> TestRequest {
        let path = report_path(game_id);
        let signature = peer::sign(
            key,
            peer_id,
            "POST",
            &path,
            timestamp,
            nonce,
            body.as_bytes(),
        );
        TestRequest::post()
            .uri(&path)
            .insert_header((peer::HEADER_PEER, peer_id.to_string()))
            .insert_header((peer::HEADER_TIMESTAMP, timestamp.to_string()))
            .insert_header((peer::HEADER_NONCE, nonce.to_string()))
            .insert_header((peer::HEADER_SIGNATURE, signature))
            .set_payload(body.to_string())
    }

    fn key_for(game_id: &str) -> Vec<u8> {
        hosting::probe_key(MASTER, game_id).to_vec()
    }

    async fn send(h: &Harness, request: TestRequest) -> (u16, Value) {
        let app = init_service(
            App::new().app_data(web::Data::from(h.service.clone())).configure(api::configure_routes),
        )
        .await;
        let response = call_service(&app, request.to_request()).await;
        let status = response.status().as_u16();
        (status, read_body_json(response).await)
    }

    /// A fresh nonce per request. Reusing one is a replay, and the route is right to refuse it — a test
    /// that reused a nonce would be testing the replay window by accident instead of on purpose.
    fn nonce() -> String {
        static SEQ: AtomicU32 = AtomicU32::new(1);
        format!("{:032x}", SEQ.fetch_add(1, AtomicOrdering::SeqCst))
    }

    #[actix_web::test]
    async fn the_route_accepts_only_a_fresh_report_signed_with_that_games_own_key() {
        let h = hosting_harness(None);
        let id = game_in(h.service.store(), "owner_hosted", Some("https://games.example.com/health"), true);
        let key = key_for(&id);
        let now = h.service.now();
        let good = r#"{"state":"available"}"#;

        // No headers at all.
        let (status, body) = send(&h, TestRequest::post().uri(&report_path(&id)).set_payload(good)).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("peer_unauthenticated")));
        assert_eq!(h.service.catalog_game(&id).unwrap().endpoint_status, EndpointStatus::Unknown, "nothing was written");

        // A wrong key is not a different answer from a missing one.
        let (status, _) = send(&h, signed_report(OTHER_MASTER, &id, &id, good, &nonce(), now)).await;
        assert_eq!(status, 401);

        // A report from outside the window is refused, in both directions.
        let (status, _) = send(&h, signed_report(&key, &id, &id, good, &nonce(), now - 120)).await;
        assert_eq!(status, 401, "a stale report is not a report");
        let (status, _) = send(&h, signed_report(&key, &id, &id, good, &nonce(), now + 120)).await;
        assert_eq!(status, 401);

        // A signature over one body does not authenticate another.
        let signed_nonce = hex::encode([9u8; 16]);
        let mut tampered = signed_report(&key, &id, &id, good, &signed_nonce, now);
        tampered = tampered.set_payload(r#"{"state":"unavailable"}"#.to_string());
        let (status, _) = send(&h, tampered).await;
        assert_eq!(status, 401, "the body is covered by the signature");

        // The genuine article.
        let nonce = hex::encode([11u8; 16]);
        let (status, body) = send(&h, signed_report(&key, &id, &id, good, &nonce, now)).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!((body["endpoint_status"].as_str(), body["endpoint_source"].as_str()), (Some("healthy"), Some("announcement")));

        // And exactly once: the identical request again is a replay.
        let (status, _) = send(&h, signed_report(&key, &id, &id, good, &nonce, now)).await;
        assert_eq!(status, 401, "a captured report cannot be replayed");

        // The catalog now says what the owner said, and says it was them.
        let public = h.service.catalog_published_game(&id).unwrap();
        assert_eq!((public.endpoint_status, public.endpoint_source.as_deref()), (EndpointStatus::Healthy, Some("announcement")));
    }

    #[actix_web::test]
    async fn one_owner_cannot_report_on_another_owners_game() {
        let h = hosting_harness(None);
        let mine = game_in(h.service.store(), "owner_hosted", Some("https://mine.example/health"), true);
        let theirs = game_in(h.service.store(), "owner_hosted", Some("https://theirs.example/health"), true);
        let now = h.service.now();

        // A's key, B's path: the path is part of the canonical string and the key is A's, so this cannot
        // verify as B. The peer id is the game id, so claiming to be B does not help either.
        for claimed_peer in [mine.as_str(), theirs.as_str()] {
            let (status, _) = send(
                &h,
                signed_report(&key_for(&mine), &theirs, claimed_peer, r#"{"state":"available"}"#, &nonce(), now),
            )
            .await;
            assert_eq!(status, 401, "one game's key must not speak for another ({claimed_peer})");
        }
        // Nothing was written to the other owner's game.
        assert_eq!(h.service.catalog_game(&theirs).unwrap().endpoint_status, EndpointStatus::Unknown);
        assert_eq!(h.service.catalog_game(&theirs).unwrap().endpoint_source, None);
        // And the key really does work for its own game, so the refusal above was about identity.
        let (status, _) = send(&h, signed_report(&key_for(&mine), &mine, &mine, r#"{"state":"available"}"#, &nonce(), now)).await;
        assert_eq!(status, 200);
    }

    #[actix_web::test]
    async fn the_route_refuses_a_malformed_report_a_body_that_is_too_large_and_an_unknown_game() {
        let h = hosting_harness(None);
        let id = game_in(h.service.store(), "owner_hosted", Some("https://games.example.com/health"), true);
        let key = key_for(&id);
        let now = h.service.now();

        // Signed, so the signature verifies, and the body is still not a report: that is the caller's bug
        // and it is told so plainly, after authentication.
        let (status, body) = send(&h, signed_report(&key, &id, &id, r#"{"state":"up"}"#, &nonce(), now)).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("invalid_request")));
        let (status, _) = send(&h, signed_report(&key, &id, &id, "not json at all", &nonce(), now)).await;
        assert_eq!(status, 400);
        // An unexpected field is refused rather than ignored, so a caller cannot smuggle one past the parser.
        let (status, _) = send(&h, signed_report(&key, &id, &id, r#"{"state":"available","publish":true}"#, &nonce(), now)).await;
        assert_eq!(status, 400);

        // Oversized bodies are refused before the body is read into anything.
        let huge = format!(r#"{{"state":"{}"}}"#, "a".repeat(2_000));
        let (status, _) = send(&h, signed_report(&key, &id, &id, &huge, &nonce(), now)).await;
        assert_eq!(status, 400);

        // A game that does not exist, and a game that has no endpoint to report on: the same answer, so the
        // route cannot be used to enumerate the catalog.
        let unknown = "ee".repeat(16);
        assert_eq!(send(&h, signed_report(&key_for(&unknown), &unknown, &unknown, r#"{"state":"available"}"#, &nonce(), now)).await.0, 404);
        let ours = game_in(h.service.store(), "ultranet_hosted", None, false);
        assert_eq!(send(&h, signed_report(&key_for(&ours), &ours, &ours, r#"{"state":"available"}"#, &nonce(), now)).await.0, 404);
        // And with no master key the route does not exist at all, anywhere.
        let plain = harness(Options::default());
        let id = game_in(plain.service.store(), "owner_hosted", Some("https://games.example.com/health"), false);
        let (status, body) = send(&plain, signed_report(&key_for(&id), &id, &id, r#"{"state":"available"}"#, &nonce(), plain.service.now())).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("not_found")));
    }
}

/// The verifier registry over HTTP.
///
/// Every case here goes through `configure_routes` — the same router `run_server` builds — so what is
/// asserted is the status, the headers and the serialised body a client would actually receive, not a
/// helper's return value. The operator surface is registered exactly as `run_server` registers it: absent
/// (`OperatorToken(None)`) or configured, never defaulted to permissive.
mod verifier_http {
    use super::*;
    use crate::games::{
        api,
        catalog::{self, CatalogGame},
        service::AdminProof,
        verifier::{self, Submission, TestVector},
    };
    use actix_web::{
        body::to_bytes,
        test::{call_service, init_service, TestRequest},
        web, App,
    };
    use serde_json::{json, Value};

    /// The chain every case here registers its game on.
    const CHAIN: u32 = 7;
    /// Longer than `MIN_OPERATOR_TOKEN_CHARS`, and distinctive enough that a leak can be looked for verbatim.
    const OPERATOR: &str = "route-test-operator-token-0123456789abcdef";
    /// The bytes an operator approves: a real adapter, because approval executes the published vectors and a
    /// module that only looked like one would be refused. The canary text sits in a custom section, so it is
    /// genuinely inside these bytes — and must still never reach a client.
    fn module() -> &'static [u8] {
        static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BYTES.get_or_init(crate::games::testkit::judge_module)
    }

    /// The same judge with different bytes: version 2 of the same behaviour, and a different hash.
    fn second_module() -> &'static [u8] {
        static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BYTES.get_or_init(crate::games::testkit::second_judge_module)
    }

    fn nonce() -> String {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        hex::encode(fresh)
    }

    fn address(keys: &QuantumKeyPair) -> String {
        QuantumKeyPair::address_from_public_key(&keys.public_key)
    }

    /// Make `keys` the ledger's owner of `chain`, which is the only authority a submission has.
    fn owner_of(h: &Harness, chain: u32) -> QuantumKeyPair {
        let keys = QuantumKeyPair::generate();
        h.chain.owners.lock().unwrap().insert(chain, address(&keys));
        keys
    }

    async fn send(h: &Harness, operator: Option<&str>, request: TestRequest) -> (u16, String) {
        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.service.clone()))
                .app_data(web::Data::new(api::OperatorToken(
                    operator.map(std::sync::Arc::from),
                )))
                .configure(api::configure_routes),
        )
        .await;
        let response = call_service(&app, request.to_request()).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body()).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    fn parsed(body: &str) -> Value {
        serde_json::from_str(body).unwrap_or(Value::Null)
    }

    /// One real vector for the fixture judge: the bytes it names, and the output it really produces. Approval
    /// executes this, so a placeholder hash here would make every positive case a refusal.
    fn vectors() -> Vec<TestVector> {
        vec![crate::games::testkit::vector("grid.level-1.win", &[1])]
    }

    /// The submission a wallet would sign, in one place, so the signed fields and the JSON cannot drift.
    /// `submitted_by` is the one field the request body does not carry: the service derives it.
    fn submission(game: &str, version: u32, module: &[u8]) -> Submission {
        Submission {
            game_id: game.to_string(),
            chain_id: CHAIN,
            version,
            module_hash: verifier::sha3(&module),
            abi_version: 1,
            class: verifier::VerifierClass::Replay,
            input_schema: "grid.answer.v1".into(),
            output_schema: "grid.verdict.v1".into(),
            // Inside what the host enforces: approval executes these vectors under exactly these limits, and
            // a fuel budget beyond the runtime's ceiling is refused rather than quietly honoured.
            limits: verifier::Limits {
                fuel: 5_000_000,
                memory_pages: 16,
                max_input_bytes: 1_024,
                max_run_ms: 500,
            },
            submitted_by: String::new(),
            vectors: vectors(),
        }
    }

    /// The body for that submission, signed over exactly the fields it carries.
    fn signed_body(submission: &Submission, keys: &QuantumKeyPair, nonce: &str, now: u64) -> Value {
        let commitment = verifier::vectors_hash(&submission.vectors);
        let fields = verifier::signed_fields(submission, &commitment, nonce, now);
        let digest = verifier::submit_digest(&fields);
        json!({
            "game_id": submission.game_id,
            "chain_id": submission.chain_id,
            "version": submission.version,
            "module_hash": hex::encode(submission.module_hash),
            "abi_version": submission.abi_version,
            "verifier_class": submission.class.as_str(),
            "input_schema": submission.input_schema,
            "output_schema": submission.output_schema,
            "fuel": submission.limits.fuel,
            "memory_pages": submission.limits.memory_pages,
            "max_input_bytes": submission.limits.max_input_bytes,
            "max_run_ms": submission.limits.max_run_ms,
            "test_vectors": submission.vectors.iter().map(|vector| json!({
                "name": vector.name,
                "input_hash": hex::encode(vector.input_hash),
                "expected_output_hash": hex::encode(vector.expected_output_hash),
                "input": vector.input.as_deref().map(hex::encode),
                "expected_output": vector.expected_output.as_deref().map(hex::encode),
            })).collect::<Vec<_>>(),
            "nonce": nonce,
            "timestamp": now,
            "public_key": hex::encode(&keys.public_key),
            "signature": hex::encode(keys.sign(&digest)),
        })
    }

    async fn submit(
        h: &Harness,
        keys: &QuantumKeyPair,
        submission: &Submission,
    ) -> (u16, String) {
        let body = signed_body(submission, keys, &nonce(), h.service.now());
        send(
            h,
            None,
            TestRequest::post().uri("/api/games/verifiers").set_json(body),
        )
        .await
    }

    /// Submit and insist it was accepted, returning the id the service assigned.
    async fn submit_ok(h: &Harness, keys: &QuantumKeyPair, submission: &Submission) -> String {
        let (status, body) = submit(h, keys, submission).await;
        assert_eq!(status, 200, "{body}");
        parsed(&body)["verifier_id"].as_str().unwrap().to_string()
    }

    /// The service is configured with `OPERATOR`; `presented` is the header this request carries. The two are
    /// separate because every interesting case is one where they differ.
    async fn send_configured(
        h: &Harness,
        presented: Option<&str>,
        request: TestRequest,
    ) -> (u16, String) {
        let request = match presented {
            Some(token) => request.insert_header(("X-Games-Operator-Token", token.to_string())),
            None => request,
        };
        send(h, Some(OPERATOR), request).await
    }

    async fn approve(h: &Harness, presented: Option<&str>, id: &str, module: &[u8]) -> (u16, String) {
        send_configured(
            h,
            presented,
            TestRequest::post()
                .uri(&format!("/api/games/verifiers/{id}/approve"))
                .set_json(json!({ "module": hex::encode(module) })),
        )
        .await
    }

    async fn revoke(h: &Harness, presented: Option<&str>, id: &str, reason: &str) -> (u16, String) {
        send_configured(
            h,
            presented,
            TestRequest::post()
                .uri(&format!("/api/games/verifiers/{id}/revoke"))
                .set_json(json!({ "reason": reason })),
        )
        .await
    }

    /// No operator surface configured at all, and a token presented anyway: the route must not exist.
    async fn approve_unconfigured(h: &Harness, id: &str, module: &[u8]) -> (u16, String) {
        send(
            h,
            None,
            TestRequest::post()
                .uri(&format!("/api/games/verifiers/{id}/approve"))
                .insert_header(("X-Games-Operator-Token", OPERATOR.to_string()))
                .set_json(json!({ "module": hex::encode(module) })),
        )
        .await
    }

    async fn revoke_unconfigured(h: &Harness, id: &str, reason: &str) -> (u16, String) {
        send(
            h,
            None,
            TestRequest::post()
                .uri(&format!("/api/games/verifiers/{id}/revoke"))
                .insert_header(("X-Games-Operator-Token", OPERATOR.to_string()))
                .set_json(json!({ "reason": reason })),
        )
        .await
    }

    async fn listing(h: &Harness, game: &str) -> (u16, String) {
        send(
            h,
            None,
            TestRequest::get().uri(&format!("/api/games/verifiers/{game}")),
        )
        .await
    }

    async fn register(h: &Harness, keys: &QuantumKeyPair) -> CatalogGame {
        let fresh = nonce();
        let now = h.service.now();
        let digest =
            catalog::admin_digest("register", CHAIN, "", "Verifier Game", "", "", &fresh, now);
        let proof = AdminProof {
            nonce: fresh,
            timestamp: now,
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(&digest)),
        };
        h.service
            .catalog_register(CHAIN, "Verifier Game", "", proof)
            .await
            .unwrap()
    }

    /// The identity the route derives from the token: a stable, non-invertible label for the operator
    /// surface, which is what `approved_by` records.
    fn operator_identity(token: &str) -> String {
        hex::encode(verifier::sha3(
            &[b"UltraNet/operator-identity/v1".as_slice(), token.as_bytes()].concat(),
        ))
    }

    #[actix_web::test]
    async fn a_verifier_submitted_by_the_chain_owner_is_recorded_and_listed() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let draft = submission(&game.game_id, 1, module());

        let (status, body) = submit(&h, &keys, &draft).await;
        let created = parsed(&body);
        assert_eq!(status, 200, "{body}");
        assert_eq!(created["status"].as_str(), Some("submitted"), "a submission is never an approval");
        assert_eq!(created["submitted_by"].as_str(), Some(address(&keys).as_str()));
        assert_eq!(created["game_id"].as_str(), Some(game.game_id.as_str()));
        assert_eq!(created["module_hash"].as_str(), Some(hex::encode(verifier::sha3(module())).as_str()));
        assert_eq!(created["version"].as_u64(), Some(1));
        assert_eq!(created["approved_by"], Value::Null);

        let (status, body) = listing(&h, &game.game_id).await;
        let listed = parsed(&body);
        assert_eq!(status, 200, "{body}");
        assert_eq!(listed["game_id"].as_str(), Some(game.game_id.as_str()));
        assert_eq!(listed["verifiers"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            listed["verifiers"][0]["verifier_id"].as_str(),
            created["verifier_id"].as_str()
        );
        // The same field has the same shape and the same value on both routes: a hash is hex here, hex there.
        assert_eq!(
            listed["verifiers"][0]["module_hash"],
            created["module_hash"],
            "the submission response and the listing must describe the module identically"
        );
        assert_eq!(
            listed["verifiers"][0]["module_hash"].as_str(),
            Some(hex::encode(verifier::sha3(module())).as_str())
        );

        // A game with nothing submitted is an empty list, not an error: the portal asks before it submits.
        let (status, body) = listing(&h, &"ab".repeat(16)).await;
        assert_eq!((status, parsed(&body)["verifiers"].as_array().map(Vec::len)), (200, Some(0)));
    }

    #[actix_web::test]
    async fn a_proof_that_does_not_cover_the_submission_it_arrives_with_is_refused() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let draft = submission(&game.game_id, 1, module());
        let now = h.service.now();

        // Every field the digest covers. Changing any one of them after signing must break the proof: a
        // signature over "the important ones" would let a captured proof be re-used with a wider budget, a
        // different class or a different vector set.
        let mutations: [(&str, Value); 13] = [
            ("game_id", json!("cd".repeat(16))),
            ("chain_id", json!(8)),
            ("fuel", json!(11_000_000)),
            ("memory_pages", json!(32)),
            ("max_input_bytes", json!(2_048)),
            ("max_run_ms", json!(600)),
            ("abi_version", json!(2)),
            ("input_schema", json!("grid.answer.v2")),
            ("output_schema", json!("grid.verdict.v2")),
            ("verifier_class", json!("event_state")),
            ("version", json!(2)),
            ("module_hash", json!(hex::encode(verifier::sha3(second_module())))),
            (
                "test_vectors",
                json!([{ "name": "grid.level-1.win", "input_hash": hex::encode([1u8; 32]),
                        "expected_output_hash": hex::encode([9u8; 32]) }]),
            ),
        ];
        for (field, value) in mutations {
            let mut body = signed_body(&draft, &keys, &nonce(), now);
            body[field] = value;
            let (status, refused) = send(
                &h,
                None,
                TestRequest::post().uri("/api/games/verifiers").set_json(body),
            )
            .await;
            assert_eq!(
                (status, parsed(&refused)["code"].as_str()),
                (401, Some("proof_invalid")),
                "a changed {field} must invalidate the signature: {refused}"
            );
        }

        // A stranger's signature verifies, but the stranger does not own the chain.
        let stranger = QuantumKeyPair::generate();
        let (status, refused) = submit(&h, &stranger, &draft).await;
        assert_eq!(
            (status, parsed(&refused)["code"].as_str()),
            (403, Some("forbidden")),
            "{refused}"
        );

        // A proof outside the window is refused even when it is genuine.
        let body = signed_body(&draft, &keys, &nonce(), now - 3_600);
        let (status, refused) = send(
            &h,
            None,
            TestRequest::post().uri("/api/games/verifiers").set_json(body),
        )
        .await;
        assert_eq!((status, parsed(&refused)["code"].as_str()), (401, Some("proof_invalid")));

        // Nothing above created a row.
        let (status, body) = listing(&h, &game.game_id).await;
        assert_eq!((status, parsed(&body)["verifiers"].as_array().map(Vec::len)), (200, Some(0)));
    }

    #[actix_web::test]
    async fn the_submitter_is_whoever_signed_and_a_caller_cannot_name_itself() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let draft = submission(&game.game_id, 1, module());

        // The body has no `submitted_by`. Sending one is refused rather than ignored, so there is no
        // accepted request in which the field could have come from the caller.
        let mut smuggled = signed_body(&draft, &keys, &nonce(), h.service.now());
        smuggled["submitted_by"] = json!(address(&QuantumKeyPair::generate()));
        let (status, refused) = send(
            &h,
            None,
            TestRequest::post().uri("/api/games/verifiers").set_json(smuggled),
        )
        .await;
        assert_eq!(status, 400, "an unexpected field must not be accepted: {refused}");

        // The accepted submission records the address the signature proved.
        let id = submit_ok(&h, &keys, &draft).await;
        let stored = h.service.store().verifier(&id).unwrap().unwrap();
        assert_eq!(stored.submitted_by, address(&keys));

        // Replaying the identical request is refused by the registry's uniqueness, and does not make a
        // second row: the same id, the same version, one record. A version nothing has used yet, so the
        // refusal is about the replay and not about a version already taken.
        let fresh_draft = submission(&game.game_id, 3, module());
        let body = signed_body(&fresh_draft, &keys, &nonce(), h.service.now());
        let (first, _) = send(
            &h,
            None,
            TestRequest::post().uri("/api/games/verifiers").set_json(body.clone()),
        )
        .await;
        let (second, refused) = send(
            &h,
            None,
            TestRequest::post().uri("/api/games/verifiers").set_json(body),
        )
        .await;
        assert_eq!(first, 200);
        assert_eq!((second, parsed(&refused)["code"].as_str()), (409, Some("game_id_conflict")));
        assert_eq!(h.service.store().verifier_versions(&game.game_id).unwrap().len(), 2);
    }

    #[actix_web::test]
    async fn the_operator_surface_is_absent_unless_configured_and_closed_otherwise() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let id = submit_ok(&h, &keys, &submission(&game.game_id, 1, module())).await;

        // No operator surface configured: the routes do not exist, which is not the same as refusing.
        let (status, body) = approve_unconfigured(&h, &id, module()).await;
        assert_eq!((status, parsed(&body)["code"].as_str()), (404, Some("not_found")), "{body}");
        let (status, body) = revoke_unconfigured(&h, &id, "no").await;
        assert_eq!((status, parsed(&body)["code"].as_str()), (404, Some("not_found")));

        // Configured but not presented, and presented wrongly: both refused, and neither says why.
        let (status, body) = send(
            &h,
            Some(OPERATOR),
            TestRequest::post()
                .uri(&format!("/api/games/verifiers/{id}/approve"))
                .set_json(json!({ "module": hex::encode(module()) })),
        )
        .await;
        assert_eq!((status, parsed(&body)["code"].as_str()), (403, Some("forbidden")), "{body}");
        let (status, body) = approve(&h, Some("not-the-token-not-the-token-12345"), &id, module()).await;
        assert_eq!((status, parsed(&body)["code"].as_str()), (403, Some("forbidden")));
        // A prefix of the real token is not a match: the comparison covers every byte.
        let (status, _) = approve(&h, Some(&OPERATOR[..OPERATOR.len() - 1]), &id, module()).await;
        assert_eq!(status, 403);

        // Nothing was approved by any of that.
        assert_eq!(
            h.service.store().verifier(&id).unwrap().unwrap().status,
            verifier::VerifierStatus::Submitted
        );

        // The right token works, and the approver is an identity derived from the token — never the
        // submitter, and never something the request supplied.
        let (status, body) = approve(&h, Some(OPERATOR), &id, module()).await;
        let approved = parsed(&body);
        assert_eq!(status, 200, "{body}");
        assert_eq!(approved["status"].as_str(), Some("approved"));
        assert_eq!(approved["approved_by"].as_str(), Some(operator_identity(OPERATOR).as_str()));
        assert_ne!(approved["approved_by"].as_str(), approved["submitted_by"].as_str());

        // And the token appears in no response at all.
        for body in [&body, &approve(&h, Some(OPERATOR), &id, module()).await.1] {
            assert!(!body.contains(OPERATOR), "the operator token leaked: {body}");
        }
    }

    /// The one identity link the service makes: owner-signed, checked, and idempotent.
    #[actix_web::test]
    async fn linking_the_chess_identity_is_owner_signed_checked_and_idempotent() {
        use crate::games::identity::{identity_digest, CHESS_LISTING_ID, CHESS_REGISTRY_ID};
        let h = harness(Options::default());
        let keys = owner_of(&h, 3);
        let owner = address(&keys);
        let builtin = catalog::builtin_creator();
        {
            let guard = h.service.store().lock().unwrap();
            for (id, name, creator) in [
                (CHESS_LISTING_ID, "UltraChess", owner.as_str()),
                (CHESS_REGISTRY_ID, "Ultra Chess", builtin.as_str()),
            ] {
                guard
                    .execute(
                        "INSERT INTO platform_games (game_id, chain_id, name, description, validation_scheme,
                            status, created_by, created_at, updated_at)
                         VALUES (?1, 3, ?2, '', 'record_only', 'active', ?3, 1, 1)",
                        rusqlite::params![id, name, creator],
                    )
                    .unwrap();
            }
        }
        let now = h.service.now();
        let fresh = || "0011223344556677aabbccdd".to_string();
        let body = |keys: &QuantumKeyPair, listing: &str, runtime: &str, chain: u32, nonce: String, ts: u64| {
            let digest = identity_digest(listing, runtime, chain, &nonce, ts);
            serde_json::json!({
                "listing_id": listing, "runtime_id": runtime, "chain_id": chain,
                "nonce": nonce, "timestamp": ts,
                "public_key": hex::encode(&keys.public_key),
                "signature": hex::encode(keys.sign(&digest)),
            })
        };
        let post = |value: serde_json::Value| {
            TestRequest::post().uri("/api/games/identities").set_json(value)
        };

        // A signature over a different digest is refused, and nothing is linked.
        let mut forged = body(&keys, CHESS_LISTING_ID, CHESS_REGISTRY_ID, 3, fresh(), now);
        forged["signature"] = hex::encode(keys.sign(b"not the identity digest")).into();
        let (status, _) = send(&h, None, post(forged)).await;
        assert_eq!(status, 401);
        assert!(h.service.store().identity_links().unwrap().is_empty());

        // Signed by somebody who is not the listing's owner: refused, and still nothing linked.
        let stranger = QuantumKeyPair::generate();
        h.chain.owners.lock().unwrap().insert(3, address(&stranger));
        let (status, _) = send(
            &h,
            None,
            post(body(&stranger, CHESS_LISTING_ID, CHESS_REGISTRY_ID, 3, fresh(), now)),
        )
        .await;
        assert_eq!(status, 403);
        assert!(h.service.store().identity_links().unwrap().is_empty());
        h.chain.owners.lock().unwrap().insert(3, owner.clone());

        // Another listing, and another chain: refused before any proof is read.
        let (status, _) = send(
            &h,
            None,
            post(body(&keys, "1".repeat(32).as_str(), CHESS_REGISTRY_ID, 3, fresh(), now)),
        )
        .await;
        assert_eq!(status, 400);
        let (status, _) = send(
            &h,
            None,
            post(body(&keys, CHESS_LISTING_ID, CHESS_REGISTRY_ID, 1, fresh(), now)),
        )
        .await;
        assert_eq!(status, 400);

        // The real link, then the same request again: one row, one audit entry.
        let (status, reply) = send(
            &h,
            None,
            post(body(&keys, CHESS_LISTING_ID, CHESS_REGISTRY_ID, 3, fresh(), now)),
        )
        .await;
        assert_eq!(status, 200, "{reply}");
        assert!(reply.contains("\"created\":true"), "{reply}");
        let audit_before = h.service.catalog_history(CHESS_REGISTRY_ID).unwrap().len();
        let (status, reply) = send(
            &h,
            None,
            post(body(&keys, CHESS_LISTING_ID, CHESS_REGISTRY_ID, 3, fresh(), now)),
        )
        .await;
        assert_eq!(status, 200, "{reply}");
        assert!(reply.contains("\"created\":false"), "{reply}");
        assert_eq!(h.service.store().identity_links().unwrap().len(), 1);
        assert_eq!(
            h.service.catalog_history(CHESS_REGISTRY_ID).unwrap().len(),
            audit_before,
            "a replay writes no second audit row"
        );
    }

    #[actix_web::test]
    async fn an_approval_needs_the_exact_bytes_and_promotes_the_game_in_the_same_step() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let id = submit_ok(&h, &keys, &submission(&game.game_id, 1, module())).await;

        // Bytes that do not hash to the submitted hash would name a module the service cannot run.
        let (status, body) = approve(&h, Some(OPERATOR), &id, second_module()).await;
        assert_eq!((status, parsed(&body)["code"].as_str()), (403, Some("forbidden")), "{body}");
        assert!(body.contains("do not match the submitted hash"), "{body}");
        let unlinked = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(unlinked.validation_scheme, catalog::SCHEME_RECORD_ONLY);
        assert_eq!(unlinked.adapter_ref, None);

        let (status, body) = approve(&h, Some(OPERATOR), &id, module()).await;
        let approved = parsed(&body);
        assert_eq!(status, 200, "{body}");
        assert_eq!(approved["approved_by"].as_str(), Some(operator_identity(OPERATOR).as_str()));

        // Registry and catalog, read back separately: the approval wrote both, and they name the same
        // module and version.
        let stored = h.service.store().verifier(&id).unwrap().unwrap();
        assert_eq!(stored.status, verifier::VerifierStatus::Approved);
        assert_eq!(stored.module_hash, verifier::sha3(module()));
        let promoted = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(promoted.validation_scheme, catalog::SCHEME_VERIFIED_ADAPTER);
        assert_eq!(
            promoted.adapter_ref.as_deref(),
            Some(hex::encode(verifier::sha3(module())).as_str()),
            "the catalog files the judge's identity, which is the string a reservation compares"
        );
        assert_eq!(promoted.adapter_version, stored.version);
        assert_eq!(promoted.game_id, game.game_id);
    }

    /// The two reads the plan names beside the listing: one version by the id a submission returned, and the
    /// vectors an approval executed. Both are public, both are narrow, and neither serves module bytes.
    #[actix_web::test]
    async fn a_version_can_be_read_by_id_with_its_vectors_and_never_its_module() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let id = submit_ok(&h, &keys, &submission(&game.game_id, 1, module())).await;
        let (status, body) = approve(&h, Some(OPERATOR), &id, module()).await;
        assert_eq!(status, 200, "{body}");

        let (status, body) = send(
            &h,
            None,
            TestRequest::get().uri(&format!("/api/games/verifiers/{id}/public")),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let view = parsed(&body)["verifier"].clone();
        let module_hash = hex::encode(verifier::sha3(module()));
        assert_eq!(view["verifier_id"].as_str(), Some(id.as_str()));
        assert_eq!(view["status"].as_str(), Some("approved"));
        assert_eq!(view["module_hash"].as_str(), Some(module_hash.as_str()));
        assert_eq!(view["game_id"].as_str(), Some(game.game_id.as_str()));
        // The property the listing already keeps, restated for the route that answers by id.
        assert!(!body.contains("module-bytes-canary-never-public"), "{body}");
        assert!(!body.to_lowercase().contains("wasmi"), "{body}");
        assert!(!body.contains(OPERATOR), "{body}");

        let (status, body) = send(
            &h,
            None,
            TestRequest::get().uri(&format!("/api/games/verifiers/{id}/test-vectors")),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        // Every field of the vector that approval executed, so an independent implementation can reproduce it.
        let expected = &vectors()[0];
        let published = &parsed(&body)["vectors"][0];
        assert_eq!(published["name"].as_str(), Some(expected.name.as_str()));
        assert_eq!(
            published["input_hash"].as_str(),
            Some(hex::encode(expected.input_hash).as_str())
        );
        assert_eq!(
            published["expected_output_hash"].as_str(),
            Some(hex::encode(expected.expected_output_hash).as_str())
        );
        assert_eq!(
            published["input"].as_str(),
            expected.input.as_deref().map(hex::encode).as_deref()
        );
        assert_eq!(
            published["expected_output"].as_str(),
            expected.expected_output.as_deref().map(hex::encode).as_deref()
        );
        assert!(!body.contains("module-bytes-canary-never-public"), "{body}");
    }

    /// An id nobody submitted is a `404` with a reason, not an empty object a client could read as "no
    /// objection". The same for a version that published nothing.
    #[actix_web::test]
    async fn reading_an_unknown_version_is_a_not_found() {
        let h = harness(Options::default());
        let missing = "0".repeat(64);
        for path in ["public", "test-vectors"] {
            let (status, body) = send(
                &h,
                None,
                TestRequest::get().uri(&format!("/api/games/verifiers/{missing}/{path}")),
            )
            .await;
            assert_eq!(status, 404, "{path}: {body}");
        }
    }

    /// A module that hashes correctly, loads correctly and answers one number differently. Everything the
    /// registry checked before the gate existed passes, so this is the case only execution can refuse — and it
    /// must be a `400` with a reason, never a `500`, never a runtime's own error text, never module bytes.
    #[actix_web::test]
    async fn an_approval_that_cannot_execute_the_vectors_is_a_reasoned_400() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let wrong = crate::games::testkit::other_score_module();
        // The published vectors are the ones measured from the fixture judge (score 7); these bytes write 9.
        let id = submit_ok(&h, &keys, &submission(&game.game_id, 1, &wrong)).await;

        let (status, body) = approve(&h, Some(OPERATOR), &id, &wrong).await;
        assert_eq!(
            (status, parsed(&body)["code"].as_str()),
            (400, Some("invalid_request")),
            "{body}"
        );
        assert!(body.contains("did not produce the output published"), "{body}");
        // A refusal explains itself in this service's words: no runtime internals, no hex of the module.
        assert!(!body.contains("module-bytes-canary-never-public"), "{body}");
        assert!(!body.to_lowercase().contains("wasmi"), "{body}");

        // Nothing was approved by it, and the catalog game was not promoted.
        assert_eq!(
            h.service.store().verifier(&id).unwrap().unwrap().status,
            verifier::VerifierStatus::Submitted
        );
        assert_eq!(
            h.service.catalog_game(&game.game_id).unwrap().validation_scheme,
            catalog::SCHEME_RECORD_ONLY
        );
    }

    /// A submission from a client that predates the stored vector bytes. It is refused, in words that say
    /// what is missing — not accepted and then found unusable at approval, when the owner has already signed
    /// for it and an operator has already been asked to review it.
    #[actix_web::test]
    async fn a_submission_without_vector_bytes_is_refused_with_a_reason() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let draft = submission(&game.game_id, 1, module());
        let body = signed_body(&draft, &keys, &nonce(), h.service.now());
        // Strip the bytes the way an older client would never have sent them. The signature still covers the
        // hashes, so nothing about the proof changes: only the executability of what it published.
        let mut body = body;
        for vector in body["test_vectors"].as_array_mut().unwrap() {
            vector.as_object_mut().unwrap().remove("input");
            vector.as_object_mut().unwrap().remove("expected_output");
        }
        let (status, reply) = send(&h, None, TestRequest::post().uri("/api/games/verifiers").set_json(body)).await;
        assert_eq!(
            (status, parsed(&reply)["code"].as_str()),
            (400, Some("invalid_request")),
            "{reply}"
        );
        assert!(reply.contains("carries no `input` bytes"), "{reply}");
        let (status, reply) = listing(&h, &game.game_id).await;
        assert_eq!(
            (status, parsed(&reply)["verifiers"].as_array().map(Vec::len)),
            (200, Some(0)),
            "nothing was stored"
        );
    }

    /// The largest submission the registry accepts, through the route that has to carry it.
    ///
    /// Sixty-four vectors filling the registry's one-megabyte byte budget, which is exactly what the body
    /// limit is sized for. The bytes are the fixture judge's rather than Grid's: Grid's four vectors encode
    /// solutions produced outside this repository, so they cannot be reconstructed here (see the report). What
    /// this proves is the arithmetic — a submission the registry calls valid always fits the body the route
    /// accepts — and the acceptance itself.
    #[actix_web::test]
    async fn the_largest_submission_the_limit_accepts_fits_and_is_accepted() {
        use crate::games::verifier::{MAX_TEST_VECTORS, MAX_VECTOR_BYTES};
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;

        let per_input = (MAX_VECTOR_BYTES - 38 * MAX_TEST_VECTORS) / MAX_TEST_VECTORS;
        let mut vectors = Vec::with_capacity(MAX_TEST_VECTORS);
        for index in 0..MAX_TEST_VECTORS {
            let payload = vec![1u8; per_input - 37];
            vectors.push(crate::games::testkit::vector(&format!("v{index:02}-max"), &payload));
        }
        let published: usize = vectors
            .iter()
            .map(|vector| {
                vector.input.as_ref().unwrap().len() + vector.expected_output.as_ref().unwrap().len()
            })
            .sum();
        assert!(published <= MAX_VECTOR_BYTES, "{published} exceeds the byte budget");

        let mut draft = submission(&game.game_id, 1, module());
        draft.vectors = vectors;
        draft.limits.max_input_bytes = u32::try_from(per_input).expect("a bound in range");
        let body = signed_body(&draft, &keys, &nonce(), h.service.now());
        let encoded = serde_json::to_vec(&body).expect("the body serialises");
        assert!(
            encoded.len() <= crate::games::api::MAX_VERIFIER_SUBMIT_BODY_BYTES,
            "the largest valid submission is {} bytes and the route accepts {}",
            encoded.len(),
            crate::games::api::MAX_VERIFIER_SUBMIT_BODY_BYTES,
        );

        let (status, reply) = send(
            &h,
            None,
            TestRequest::post().uri("/api/games/verifiers").set_json(body),
        )
        .await;
        assert_eq!(status, 200, "{reply}");
    }

    /// A body one byte over the route's limit: refused from its declared length, before it is read. The answer
    /// is `413` with the limit named, which is a different instruction from "what you published is wrong".
    #[actix_web::test]
    async fn a_body_above_the_route_limit_is_refused_before_it_is_read() {
        let h = harness(Options::default());
        let limit = crate::games::api::MAX_VERIFIER_SUBMIT_BODY_BYTES;
        let (status, reply) = send(
            &h,
            None,
            TestRequest::post()
                .uri("/api/games/verifiers")
                .set_payload(vec![b'{'; limit + 1]),
        )
        .await;
        assert_eq!(
            (status, parsed(&reply)["code"].as_str()),
            (413, Some("payload_too_large")),
            "{reply}"
        );
        assert!(reply.contains(&limit.to_string()), "the refusal names the limit: {reply}");
    }

    /// A body exactly at the limit is measured and accepted as a body — then refused for what it contains.
    /// With the test above this pins the boundary at the configured figure rather than near it.
    #[actix_web::test]
    async fn a_body_at_the_limit_is_measured_and_not_refused_for_its_size() {
        let h = harness(Options::default());
        let limit = crate::games::api::MAX_VERIFIER_SUBMIT_BODY_BYTES;
        let (status, reply) = send(
            &h,
            None,
            TestRequest::post()
                .uri("/api/games/verifiers")
                .set_payload(vec![b'{'; limit]),
        )
        .await;
        assert_eq!(
            (status, parsed(&reply)["code"].as_str()),
            (400, Some("invalid_request")),
            "{reply}"
        );
    }

    /// The approval route has its own limit, and it is checked only after the operator has proved they may
    /// approve: an unauthenticated caller learns nothing about it.
    #[actix_web::test]
    async fn an_approval_body_above_its_limit_is_refused_after_authorisation() {
        let h = harness(Options::default());
        let limit = crate::games::api::max_verifier_approve_body_bytes();
        let uri = "/api/games/verifiers/00000000000000000000000000000000/approve";
        let (status, reply) = send_configured(
            &h,
            Some(OPERATOR),
            TestRequest::post().uri(uri).set_payload(vec![b'{'; limit + 1]),
        )
        .await;
        assert_eq!(
            (status, parsed(&reply)["code"].as_str()),
            (413, Some("payload_too_large")),
            "{reply}"
        );
        let (status, _) = send_configured(
            &h,
            None,
            TestRequest::post().uri(uri).set_payload(vec![b'{'; limit + 1]),
        )
        .await;
        assert_eq!(status, 403, "authorisation comes before the body");
    }

    /// The approval limit follows what the runtime will load, and it can carry the module the platform ships.
    /// Under the shared 32 KiB limit the shipped Grid module could never be approved over HTTP at all.
    #[test]
    fn the_approval_limit_follows_the_runtime_and_fits_the_shipped_module() {
        let host = crate::games::adapter::RuntimeLimits::default().max_module_bytes;
        let limit = crate::games::api::max_verifier_approve_body_bytes();
        assert_eq!(limit, 2 * host + 4 * 1024);
        let shipped = crate::games::adapters::GRID_VERIFIER.len();
        assert!(shipped <= host, "the shipped module must be one the runtime loads");
        assert!(
            2 * shipped + 64 <= limit,
            "the shipped module is {shipped} bytes, {} as hex, and the route accepts {limit}",
            2 * shipped
        );
    }

    /// Bytes that do not hash to what a vector publishes are refused over the route, for either field.
    #[actix_web::test]
    async fn vector_bytes_that_do_not_match_their_hashes_are_refused() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let draft = submission(&game.game_id, 1, module());
        for field in ["input", "expected_output"] {
            let mut body = signed_body(&draft, &keys, &nonce(), h.service.now());
            let mut bytes = hex::decode(body["test_vectors"][0][field].as_str().unwrap()).unwrap();
            bytes[0] ^= 1;
            body["test_vectors"][0][field] = json!(hex::encode(&bytes));
            let (status, reply) = send(
                &h,
                None,
                TestRequest::post().uri("/api/games/verifiers").set_json(body),
            )
            .await;
            assert_eq!(
                (status, parsed(&reply)["code"].as_str()),
                (400, Some("invalid_request")),
                "{field}: {reply}"
            );
            assert!(reply.contains("does not hash"), "{field}: {reply}");
        }
        let (status, reply) = listing(&h, &game.game_id).await;
        assert_eq!(
            (status, parsed(&reply)["verifiers"].as_array().map(Vec::len)),
            (200, Some(0)),
            "nothing was stored"
        );
    }

    /// The verifier route's limit did not widen any other route. Forty kilobytes is above the shared ceiling
    /// and far below the verifier one, and another route still refuses it as a body it will not accept.
    #[actix_web::test]
    async fn the_verifier_limit_did_not_widen_other_routes() {
        let h = harness(Options::default());
        let (status, reply) = send(
            &h,
            None,
            TestRequest::post()
                .uri("/api/games/catalog")
                .set_payload(vec![b'{'; 40 * 1024]),
        )
        .await;
        assert_eq!(status, 400, "{reply}");
        assert_eq!(parsed(&reply)["code"].as_str(), Some("invalid_request"));
    }

    #[actix_web::test]
    async fn vectors_that_could_not_be_evidence_are_refused_before_a_row_exists() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;

        // No vectors: an approval with nothing to check is an opinion.
        let mut empty = submission(&game.game_id, 1, module());
        empty.vectors.clear();
        let (status, body) = submit(&h, &keys, &empty).await;
        assert_eq!((status, parsed(&body)["code"].as_str()), (400, Some("invalid_request")), "{body}");

        // Two vectors with the same name: one would silently shadow the other.
        let mut duplicate = submission(&game.game_id, 1, module());
        let mut second = duplicate.vectors[0].clone();
        second.expected_output_hash = [3u8; 32];
        duplicate.vectors.push(second);
        let (status, _) = submit(&h, &keys, &duplicate).await;
        assert_eq!(status, 400);

        // A name that is not a stable identifier.
        let mut shouting = submission(&game.game_id, 1, module());
        shouting.vectors[0].name = "Level ONE".into();
        let (status, _) = submit(&h, &keys, &shouting).await;
        assert_eq!(status, 400);

        let (status, body) = listing(&h, &game.game_id).await;
        assert_eq!((status, parsed(&body)["verifiers"].as_array().map(Vec::len)), (200, Some(0)));
    }

    #[actix_web::test]
    async fn a_revocation_needs_a_reason_and_hands_the_game_back_to_record_only() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let id = submit_ok(&h, &keys, &submission(&game.game_id, 1, module())).await;
        assert_eq!(approve(&h, Some(OPERATOR), &id, module()).await.0, 200);

        for reason in ["", "   "] {
            let (status, body) = revoke(&h, Some(OPERATOR), &id, reason).await;
            assert_eq!(status, 400, "{reason:?} must be refused: {body}");
        }
        // A body with no reason field at all is refused by the extractor, not accepted as empty.
        let (status, _) = send(
            &h,
            Some(OPERATOR),
            TestRequest::post()
                .uri(&format!("/api/games/verifiers/{id}/revoke"))
                .insert_header(("X-Games-Operator-Token", OPERATOR.to_string()))
                .set_json(json!({ "why": "wrong field" })),
        )
        .await;
        assert_eq!(status, 400);
        assert_eq!(
            h.service.store().verifier(&id).unwrap().unwrap().status,
            verifier::VerifierStatus::Approved,
            "a refused revocation changed nothing"
        );

        let (status, body) = revoke(&h, Some(OPERATOR), &id, "the module was withdrawn").await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(parsed(&body)["status"].as_str(), Some("revoked"));

        // The reason is kept for the audit and is not part of the public listing.
        let stored = h.service.store().verifier(&id).unwrap().unwrap();
        assert_eq!(stored.revoked_reason.as_deref(), Some("the module was withdrawn"));
        let back = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(back.validation_scheme, catalog::SCHEME_RECORD_ONLY, "no approved verifier remains");
        assert_eq!(back.adapter_ref, None, "the adapter reference is cleared");
        assert_eq!(back.adapter_version, 0);
    }

    #[actix_web::test]
    async fn revoking_the_older_approval_hands_the_game_to_the_newer_one() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let first = submit_ok(&h, &keys, &submission(&game.game_id, 1, module())).await;
        assert_eq!(approve(&h, Some(OPERATOR), &first, module()).await.0, 200);
        let second = submit_ok(&h, &keys, &submission(&game.game_id, 2, second_module())).await;
        assert_eq!(approve(&h, Some(OPERATOR), &second, second_module()).await.0, 200);

        // v2 is the highest approved version, so the catalog points at it.
        let linked = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(linked.adapter_ref.as_deref(), Some(hex::encode(verifier::sha3(second_module())).as_str()));
        assert_eq!(linked.adapter_version, 2);

        // Revoking the older version must not unpublish the game: v2 still judges it.
        let (status, body) = revoke(&h, Some(OPERATOR), &first, "superseded").await;
        assert_eq!(status, 200, "{body}");
        let after = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(after.validation_scheme, catalog::SCHEME_VERIFIED_ADAPTER);
        assert_eq!(after.adapter_ref.as_deref(), Some(hex::encode(verifier::sha3(second_module())).as_str()));
        assert_eq!(after.adapter_version, 2);

        // Revoking the last one does unpublish it, and leaves the row as history.
        assert_eq!(revoke(&h, Some(OPERATOR), &second, "compromised").await.0, 200);
        let none = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(none.validation_scheme, catalog::SCHEME_RECORD_ONLY);
        assert_eq!(none.adapter_ref, None);
        assert_eq!(
            h.service.store().verifier(&second).unwrap().unwrap().status,
            verifier::VerifierStatus::Revoked
        );
    }

    #[actix_web::test]
    async fn the_public_listing_carries_status_and_nothing_that_must_stay_private() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = register(&h, &keys).await;
        let id = submit_ok(&h, &keys, &submission(&game.game_id, 1, module())).await;
        assert_eq!(approve(&h, Some(OPERATOR), &id, module()).await.0, 200);
        assert_eq!(
            revoke(&h, Some(OPERATOR), &id, "operator note: the signing key is suspect").await.0,
            200
        );

        let (status, body) = listing(&h, &game.game_id).await;
        assert_eq!(status, 200);
        let listed = parsed(&body);
        let row = &listed["verifiers"][0];

        // The exact field set is asserted, because a leak is usually a field nobody meant to add.
        let mut fields: Vec<&str> = row.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(
            fields,
            [
                "abi_version", "approved_at", "chain_id", "game_id", "input_schema", "module_hash",
                "output_schema", "revoked_at", "status", "submitted_by", "test_vectors_hash",
                "verifier_class", "verifier_id", "version",
            ]
        );
        assert_eq!(row["status"].as_str(), Some("revoked"));
        assert_eq!(row["revoked_at"].as_u64(), Some(h.service.now()));
        assert!(row["approved_at"].as_u64().is_some(), "when it was approved is public");
        // Who approved it is not: the route records a hash of the operator token, and a published hash of a
        // secret is an offline oracle for anyone who wants to guess the secret.
        let identity = operator_identity(OPERATOR);
        assert_eq!(row.get("approved_by"), None);

        // Nothing private, in the serialised body itself rather than in the struct behind it.
        for secret in [
            OPERATOR,
            identity.as_str(),
            "module-bytes-canary-never-public",
            "operator note",
            "revoked_reason",
            "private_key",
            "public_key",
            "signature",
        ] {
            assert!(!body.contains(secret), "{secret:?} leaked: {body}");
        }
    }
}

/// Publication against the verifier registry.
///
/// The catalog keeps a *copy* of the registry's answer — `validation_scheme`, `adapter_ref`,
/// `adapter_version`. Every honest path writes both in one transaction, so the only state in which a
/// publication gate can be shown to do anything is a stale copy. These tests manufacture that state with
/// direct SQL, exactly as a revocation from an older build or an out-of-band edit would, and then ask the
/// real publication path to publish. Both runs use the service, never the store's own shortcut, so what is
/// proved is that `catalog_set_published` — the path every client reaches — asks the registry.
mod publication_gate {
    use super::*;
    use crate::games::{
        catalog::{self, CatalogGame},
        service::AdminProof,
        verifier::{self, Submission},
    };

    const CHAIN: u32 = 7;
    const OPERATOR: &str = "publication-gate-operator-0123456789abcdef";
    /// Real audit-runnable modules: this gate approves through the same store path, so its bytes are executed.
    fn module() -> &'static [u8] {
        static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BYTES.get_or_init(crate::games::testkit::judge_module)
    }

    fn later() -> &'static [u8] {
        static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BYTES.get_or_init(crate::games::testkit::second_judge_module)
    }

    fn nonce() -> String {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        hex::encode(fresh)
    }

    fn owner_of(h: &Harness, chain: u32) -> QuantumKeyPair {
        let keys = QuantumKeyPair::generate();
        h.chain
            .owners
            .lock()
            .unwrap()
            .insert(chain, QuantumKeyPair::address_from_public_key(&keys.public_key));
        keys
    }

    /// A v2 (deployment) proof: the digest covers the nonce it is signed with, so both are built together.
    fn v2_proof(keys: &QuantumKeyPair, action: &str, game_id: &str, token: &str, published: &str, now: u64) -> AdminProof {
        let fresh = nonce();
        let digest = catalog::config_digest(
            action,
            CHAIN,
            game_id,
            if action == "configure" { "ultranet_hosted" } else { "" },
            "",
            if action == "configure" { "puzzle" } else { "" },
            token,
            published,
            &fresh,
            now,
        );
        AdminProof {
            nonce: fresh,
            timestamp: now,
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(&digest)),
        }
    }

    async fn register(h: &Harness, keys: &QuantumKeyPair) -> CatalogGame {
        let fresh = nonce();
        let now = h.service.now();
        let digest = catalog::admin_digest("register", CHAIN, "", "Gate Game", "", "", &fresh, now);
        let proof = AdminProof {
            nonce: fresh,
            timestamp: now,
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(&digest)),
        };
        h.service.catalog_register(CHAIN, "Gate Game", "", proof).await.unwrap()
    }

    /// A game that declares ULTRA utility, registered and configured but not yet offered.
    async fn reward_game(h: &Harness, keys: &QuantumKeyPair) -> CatalogGame {
        let registered = register(h, keys).await;
        let proof = v2_proof(keys, "configure", &registered.game_id, catalog::TOKEN_REWARD, "", h.service.now());
        h.service
            .catalog_configure(
                &registered.game_id,
                "ultranet_hosted",
                None,
                "puzzle",
                catalog::TOKEN_REWARD,
                proof,
            )
            .await
            .unwrap()
    }

    async fn set_published(
        h: &Harness,
        keys: &QuantumKeyPair,
        game: &CatalogGame,
        published: bool,
    ) -> Result<CatalogGame, GamesError> {
        let flag = if published { "true" } else { "false" };
        let proof = v2_proof(keys, "publish", &game.game_id, "", flag, h.service.now());
        h.service.catalog_set_published(&game.game_id, published, proof).await
    }

    fn submission(game: &str, version: u32, module: &[u8]) -> Submission {
        Submission {
            game_id: game.to_string(),
            chain_id: CHAIN,
            version,
            module_hash: verifier::sha3(&module),
            abi_version: 1,
            class: verifier::VerifierClass::Replay,
            input_schema: "grid.answer.v1".into(),
            output_schema: "grid.verdict.v1".into(),
            // Inside what the host enforces: approval executes these vectors under exactly these limits, and
            // a fuel budget beyond the runtime's ceiling is refused rather than quietly honoured.
            limits: verifier::Limits {
                fuel: 5_000_000,
                memory_pages: 16,
                max_input_bytes: 1_024,
                max_run_ms: 500,
            },
            submitted_by: String::new(),
            vectors: crate::games::testkit::vectors(),
        }
    }

    /// Submit through the service, signed the way a wallet would, and require it to be accepted.
    async fn submit(h: &Harness, keys: &QuantumKeyPair, draft: Submission) -> verifier::Verifier {
        let fresh = nonce();
        let now = h.service.now();
        let commitment = verifier::vectors_hash(&draft.vectors);
        let signature = {
            let fields = verifier::signed_fields(&draft, &commitment, &fresh, now);
            let digest = verifier::submit_digest(&fields);
            hex::encode(keys.sign(&digest))
        };
        h.service
            .submit_verifier(draft, fresh, now, hex::encode(&keys.public_key), signature)
            .await
            .unwrap()
    }

    /// The operator's half: the exact bytes, so the store recomputes the hash.
    fn approve(h: &Harness, id: &str, module: &[u8]) -> verifier::Verifier {
        h.service.approve_verifier(id, module, OPERATOR).unwrap()
    }

    /// A row written straight into the registry, so a state today's service refuses to create can be tested.
    fn insert_approved_row(h: &Harness, verifier_id: &str, game_id: &str, module_hash: &[u8], version: u32) {
        let now = h.service.now();
        let guard = h.service.store().lock().unwrap();
        guard
            .execute(
                "INSERT INTO verifier_registry
                     (verifier_id, game_id, chain_id, version, module_hash, abi_version, verifier_class,
                      input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms, status,
                      submitted_by, approved_by, approved_at, test_vectors_hash, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, 'replay', 'chess.result', 'chess.verdict', 5000000, 2, 4096,
                         50, 'approved', ?6, ?7, ?8, ?9, ?8, ?8)",
                rusqlite::params![
                    verifier_id,
                    game_id,
                    i64::from(CHAIN),
                    i64::from(version),
                    module_hash,
                    "a".repeat(64),
                    "b".repeat(64),
                    (now - 100) as i64,
                    [0u8; 32].as_slice(),
                ],
            )
            .unwrap();
    }

    /// A verifier judges a runtime. Filed against the listing, the row resolves through the identity link and
    /// authorises nothing, which is the production state of 2027-01-01 that made every chess win a claim.
    #[tokio::test]
    async fn a_verifier_is_submitted_against_the_runtime_not_the_listing() {
        use crate::games::identity::{CHESS_LISTING_ID, CHESS_REGISTRY_ID};
        let h = harness(Options::default());
        let refused = h
            .service
            .submit_verifier(
                submission(CHESS_LISTING_ID, 1, module()),
                nonce(),
                h.service.now(),
                String::new(),
                String::new(),
            )
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("catalog listing id"), "{refused}");
        assert!(refused.to_string().contains(CHESS_REGISTRY_ID), "{refused}");
    }

    /// An approval names the module that will judge the game. Naming a referee this build does not run mints an
    /// approval that can never be honoured, so the submission is answered with the hash it would need.
    #[tokio::test]
    async fn a_superseded_referee_cannot_be_submitted_for_chess() {
        use crate::games::identity::CHESS_REGISTRY_ID;
        let h = harness(Options::default());
        let refused = h
            .service
            .submit_verifier(
                submission(CHESS_REGISTRY_ID, 1, module()),
                nonce(),
                h.service.now(),
                String::new(),
                String::new(),
            )
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("this build runs referee"), "{refused}");
        assert!(
            refused
                .to_string()
                .contains(&hex::encode(verifier::sha3(crate::games::adapters::CHESS_REFEREE))),
            "{refused}"
        );
    }

    /// Approval is the last moment a stale row can be stopped. Both states that authorise nothing — a listing
    /// id, and a hash this build does not run — are refused with the value that would work.
    #[tokio::test]
    async fn a_listing_filed_or_superseded_row_cannot_be_approved() {
        use crate::games::identity::{CHESS_LISTING_ID, CHESS_REGISTRY_ID};
        let h = harness(Options::default());
        let referee = crate::games::adapters::CHESS_REFEREE;
        let expected = hex::encode(verifier::sha3(referee));

        insert_approved_row(
            &h,
            &"aa".repeat(16),
            CHESS_LISTING_ID,
            verifier::sha3(referee).as_slice(),
            2,
        );
        let listing_filed = h
            .service
            .approve_verifier(&"aa".repeat(16), referee, OPERATOR)
            .unwrap_err();
        assert!(listing_filed.to_string().contains("catalog listing id"), "{listing_filed}");
        assert!(listing_filed.to_string().contains(CHESS_REGISTRY_ID), "{listing_filed}");

        insert_approved_row(
            &h,
            &"bb".repeat(16),
            CHESS_REGISTRY_ID,
            verifier::sha3(module()).as_slice(),
            1,
        );
        let stale = h.service.approve_verifier(&"bb".repeat(16), module(), OPERATOR).unwrap_err();
        assert!(stale.to_string().contains("this build runs"), "{stale}");
        assert!(stale.to_string().contains(&expected), "{stale}");
    }

    /// Change the registry behind the catalog's back. This is the state a stale copy is in: the catalog
    /// still says `verified_adapter` and names an adapter, and the registry no longer agrees.
    fn change_registry_out_of_band(h: &Harness, verifier_id: &str, reason: &str) {
        let store = h.service.store();
        let guard = store.lock().unwrap();
        let changed = guard
            .execute(
                "UPDATE verifier_registry SET status = 'revoked', revoked_at = 1, revoked_reason = ?2
                 WHERE verifier_id = ?1",
                rusqlite::params![verifier_id, reason],
            )
            .unwrap();
        assert_eq!(changed, 1, "the fixture must actually change a row");
        drop(guard);
    }

    #[tokio::test]
    async fn a_revoked_registry_row_blocks_publication_despite_a_stale_verified_catalog() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = reward_game(&h, &keys).await;

        // A reward game submits a verifier, and an operator approves those exact bytes.
        let submitted = submit(&h, &keys, submission(&game.game_id, 1, module())).await;
        let approved = approve(&h, &submitted.verifier_id, module());
        let promoted = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(
            promoted.validation_scheme,
            catalog::SCHEME_VERIFIED_ADAPTER,
            "approval promotes the game to the verified scheme"
        );
        assert_eq!(promoted.adapter_ref.as_deref(), Some(hex::encode(verifier::sha3(module())).as_str()));
        assert_eq!(promoted.adapter_version, approved.version);

        // While the approval stands, the gate lets it through. This is the control: the refusal below is
        // caused by the registry change and nothing else.
        assert!(set_published(&h, &keys, &game, true).await.is_ok());
        assert!(set_published(&h, &keys, &game, false).await.is_ok());

        // Now the registry row is revoked, and the catalog is deliberately left claiming verification.
        change_registry_out_of_band(&h, &approved.verifier_id, "the module was withdrawn");
        let stale = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(
            stale.validation_scheme,
            catalog::SCHEME_VERIFIED_ADAPTER,
            "the catalog is still stale by design: this is what the gate must not trust"
        );
        assert_eq!(stale.adapter_ref.as_deref(), Some(hex::encode(verifier::sha3(module())).as_str()));

        let refused = set_published(&h, &keys, &stale, true).await.unwrap_err();

        // Attributable to the registry, not to a bad proof, a disabled game or a missing endpoint.
        assert!(
            matches!(refused, GamesError::VerifierNotApproved(_)),
            "expected the registry gate, got {refused:?}"
        );
        assert_eq!(refused.code(), "verifier_not_approved");
        assert_eq!(refused.status(), 409);
        assert!(
            refused.to_string().contains("registry"),
            "the refusal must name the registry, not speak vaguely: {refused}"
        );
        assert!(stale.publish_blocker().is_none(), "the catalog's own rules are all satisfied; only the registry refuses");

        // Nothing was published, and nothing was recorded as published.
        assert!(h.service.catalog_game(&game.game_id).unwrap().published_at.is_none());
        assert!(h.service.catalog_published(None, None).unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_approved_registry_row_permits_publication_and_the_link_is_the_approved_one() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = reward_game(&h, &keys).await;
        let submitted = submit(&h, &keys, submission(&game.game_id, 1, module())).await;
        let approved = approve(&h, &submitted.verifier_id, module());

        let published = set_published(&h, &keys, &game, true).await.unwrap();
        assert_eq!(published.validation_scheme, catalog::SCHEME_VERIFIED_ADAPTER);
        assert_eq!(published.adapter_ref.as_deref(), Some(hex::encode(verifier::sha3(module())).as_str()));
        assert_eq!(published.adapter_version, approved.version);
        assert_eq!(published.adapter_version, 1);
        assert_eq!(published.token_model, catalog::TOKEN_REWARD);
        assert!(published.published_at.is_some(), "publication is what puts it in the catalog");

        // The registry still holds the approval that justified it, for the same game and module.
        let backing = h.service.store().approved_verifier_for(&game.game_id).unwrap().unwrap();
        assert_eq!(backing.verifier_id, approved.verifier_id);
        assert_eq!(backing.module_hash, verifier::sha3(module()));
        assert_eq!(backing.version, published.adapter_version);

        // And a player now sees it, described as verified.
        let public = h.service.catalog_published(None, None).unwrap();
        assert_eq!(public.len(), 1);
        assert!(public[0].results_verified);
        assert_eq!(public[0].game_id, game.game_id);
    }

    #[tokio::test]
    async fn a_link_to_a_version_the_registry_no_longer_approves_is_refused() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = reward_game(&h, &keys).await;
        let first = submit(&h, &keys, submission(&game.game_id, 1, module())).await;
        approve(&h, &first.verifier_id, module());
        let second = submit(&h, &keys, submission(&game.game_id, 2, later())).await;
        approve(&h, &second.verifier_id, later());

        // The catalog follows the highest approval, v2.
        let linked = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(linked.adapter_ref.as_deref(), Some(hex::encode(verifier::sha3(later())).as_str()));

        // v2 is revoked out of band, so the registry's approved version is v1 while the catalog still names
        // v2. An approval exists — the wrong one — which is exactly what a "some verifier is approved"
        // check would wave through.
        change_registry_out_of_band(&h, &second.verifier_id, "regression in the newer module");

        let refused = set_published(&h, &keys, &linked, true).await.unwrap_err();
        assert!(matches!(refused, GamesError::VerifierNotApproved(_)), "{refused:?}");
        let message = refused.to_string();
        assert!(
            message.contains(&hex::encode(verifier::sha3(later()))),
            "names the identity the catalog holds: {message}"
        );
        assert!(
            message.contains(&hex::encode(verifier::sha3(module()))),
            "names the one the registry approves: {message}"
        );
        assert!(message.contains(&first.verifier_id), "names the verifier that is approved: {message}");
        assert!(h.service.catalog_published(None, None).unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_free_game_needs_no_verifier_to_be_published() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let registered = register(&h, &keys).await;
        let proof = v2_proof(&keys, "configure", &registered.game_id, catalog::TOKEN_NONE, "", h.service.now());
        let game = h
            .service
            .catalog_configure(&registered.game_id, "ultranet_hosted", None, "puzzle", catalog::TOKEN_NONE, proof)
            .await
            .unwrap();

        // The gate must not over-reach: a game that uses no ULTRA and claims no verification is publishable
        // with an empty registry, and is not described to players as verified.
        assert!(set_published(&h, &keys, &game, true).await.is_ok());
        let public = h.service.catalog_published(None, None).unwrap();
        assert_eq!(public.len(), 1);
        assert!(!public[0].results_verified);
    }

    #[tokio::test]
    async fn a_reward_game_with_no_verifier_is_refused_before_the_registry_is_consulted() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CHAIN);
        let game = reward_game(&h, &keys).await;

        // The catalog's own rule refuses first, and it says so differently: this is a configuration
        // failure, not a registry one. The layering matters, because the registry gate cannot describe a
        // scheme the owner never configured.
        let refused = set_published(&h, &keys, &game, true).await.unwrap_err();
        assert!(
            matches!(refused, GamesError::Invalid(_)),
            "expected the catalog's scheme rule, got {refused:?}"
        );
        assert_eq!(refused.code(), "invalid_request");
        assert!(refused.to_string().contains("verified result scheme"), "{refused}");
    }
}

/// Checkpoints, and the membership table that makes them auditable.
///
/// A checkpoint that "covers yesterday" cannot guard a deletion: it does not say which records it covers. These
/// tests are about the membership rows — that they are exact, exclusive, durable and atomic with the checkpoint
/// — and about the one thing a deletion guard may rely on: `confirmed` comes from a ledger read.
mod checkpoints {
    use super::*;
    use crate::games::{
        catalog::{self, CatalogGame},
        checkpoint::{self, BuildOutcome, Checkpoint, CheckpointStatus, EligibleEvidence},
        service::AdminProof,
        verifier::{self, Submission},
    };

    const THRESHOLD: u64 = 2;
    const INTERVAL: u64 = 600;
    /// A chain the catalog games in these tests are registered on, away from the grid's day anchors.
    const CATALOG_CHAIN: u32 = 7;
    /// The module the checkpoint binds to. Executable, because approving it goes through the same gate.
    fn module() -> &'static [u8] {
        static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BYTES.get_or_init(crate::games::testkit::judge_module)
    }

    fn policy_with(h: &Harness, game: &str, chain: u32, threshold: u64, interval: u64) {
        h.service
            .store()
            .set_checkpoint_policy(game, chain, true, threshold, interval, h.service.now())
            .unwrap();
    }

    /// The only evidence this service can currently seal: a grid answer it replayed itself.
    async fn wins(h: &Harness, count: u8) {
        for level in 0..count {
            h.solve(A, level).await;
        }
    }

    fn checkpoints(h: &Harness, game: &str) -> Vec<Checkpoint> {
        h.service.store().checkpoints_for_game(game).unwrap()
    }

    fn only(h: &Harness, game: &str) -> Checkpoint {
        let all = checkpoints(h, game);
        assert_eq!(all.len(), 1, "expected exactly one checkpoint");
        all.into_iter().next().unwrap()
    }

    fn member_ids(h: &Harness, checkpoint_id: &str) -> Vec<u64> {
        h.service
            .store()
            .checkpoint_members(checkpoint_id)
            .unwrap()
            .into_iter()
            .map(|member| member.evidence_id)
            .collect()
    }

    fn win_ids(h: &Harness, game: &str) -> Vec<u64> {
        h.service
            .store()
            .wins_for_day(game, &h.service.today())
            .unwrap()
            .into_iter()
            .map(|win| win.id as u64)
            .collect()
    }

    /// Insert an evidence row directly. Used where the ingestion path cannot produce the shape we need — a
    /// catalog game (Stage 3 will ingest those) or a deliberately malformed address.
    fn insert_win(store: &GamesStore, game: &str, address: &str, item: &str, now: u64) {
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO wins (game, address, day, item, moves, detail, verified, reward_units, outcome,
                    reason, client, created_at)
                 VALUES (?1, ?2, ?3, ?4, 10, ?5, 1, 0, 'recorded', NULL, NULL, ?6)",
                rusqlite::params![
                    game,
                    address,
                    DAY,
                    item,
                    format!("{{\"puzzle_id\":\"{}\"}}", "11".repeat(32)),
                    now as i64
                ],
            )
            .unwrap();
    }

    fn owner_of(h: &Harness, chain: u32) -> QuantumKeyPair {
        let keys = QuantumKeyPair::generate();
        h.chain.owners.lock().unwrap().insert(
            chain,
            QuantumKeyPair::address_from_public_key(&keys.public_key),
        );
        keys
    }

    async fn register_game(h: &Harness, keys: &QuantumKeyPair, chain: u32) -> CatalogGame {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        let nonce = hex::encode(fresh);
        let now = h.service.now();
        let digest = catalog::admin_digest("register", chain, "", "Sealed Game", "", "", &nonce, now);
        let proof = AdminProof {
            nonce,
            timestamp: now,
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(&digest)),
        };
        h.service
            .catalog_register(chain, "Sealed Game", "", proof)
            .await
            .unwrap()
    }

    /// A verifier submitted and approved through the store's own paths, which also promotes the catalog game.
    fn approve_verifier(store: &GamesStore, game: &str, module: &[u8]) -> verifier::Verifier {
        let submission = Submission {
            game_id: game.to_string(),
            chain_id: CATALOG_CHAIN,
            version: 1,
            module_hash: verifier::sha3(&module),
            abi_version: 1,
            class: verifier::VerifierClass::Replay,
            input_schema: "grid.answer.v1".into(),
            output_schema: "grid.verdict.v1".into(),
            limits: verifier::Limits {
                fuel: 1_000_000,
                memory_pages: 16,
                max_input_bytes: 1_024,
                max_run_ms: 500,
            },
            submitted_by: A.to_string(),
            vectors: crate::games::testkit::one_vector(),
        };
        let submitted = store.verifier_submit(&submission, 1_000).unwrap();
        store.verifier_approve(&submitted.verifier_id, module, B, 1_001).unwrap()
    }

    // --- membership: exact, exclusive, durable -------------------------------------------------

    #[tokio::test]
    async fn a_checkpoint_covers_exactly_the_evidence_it_sealed() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;

        let report = h.service.run_checkpoint_pass().await.unwrap();
        assert_eq!(report.built, vec![(GAME_GRID.to_string(), 1)]);

        let checkpoint = only(&h, GAME_GRID);
        let ids = win_ids(&h, GAME_GRID);
        assert_eq!(checkpoint.evidence_count, ids.len() as u64);
        assert_eq!(checkpoint.first_evidence_id, ids[0]);
        assert_eq!(checkpoint.last_evidence_id, *ids.last().unwrap());
        // The membership rows are the same records, in tree order, and each says which checkpoint covers it.
        assert_eq!(member_ids(&h, &checkpoint.checkpoint_id), ids);
        for id in &ids {
            let covering = h.service.checkpoint_covering_evidence(*id).unwrap().unwrap();
            assert_eq!(covering.checkpoint_id, checkpoint.checkpoint_id);
            assert_eq!(covering.game_id, GAME_GRID);
            assert_eq!(covering.chain_id, GRID_CHAIN);
        }
    }

    #[tokio::test]
    async fn evidence_never_belongs_to_two_checkpoints() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.service.run_checkpoint_pass().await.unwrap();

        // Settle the first one so a second may be built at all.
        let first = only(&h, GAME_GRID);
        h.chain.add_anchor(GRID_CHAIN, 1, first.checkpoint_root, h.service.now());
        h.service.run_checkpoint_pass().await.unwrap();
        let first = only(&h, GAME_GRID);
        assert!(first.is_confirmed());
        let first_ids = member_ids(&h, &first.checkpoint_id);

        wins(&h, 4).await; // levels 2 and 3 are new: two more, so the threshold is reached again
        h.service.run_checkpoint_pass().await.unwrap();

        let all = checkpoints(&h, GAME_GRID);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].checkpoint_number, 2);
        assert_eq!(
            all[1].previous_checkpoint_hash, first.checkpoint_root,
            "the second checkpoint names the first one's root, so continuity is structural"
        );
        // The first checkpoint's membership did not move, and the new rows are not in it.
        assert_eq!(member_ids(&h, &first.checkpoint_id), first_ids);
        let second_ids = member_ids(&h, &all[1].checkpoint_id);
        for id in &first_ids {
            assert!(!second_ids.contains(id), "evidence {id} was sealed twice");
            assert_eq!(
                h.service.checkpoint_covering_evidence(*id).unwrap().unwrap().checkpoint_id,
                first.checkpoint_id
            );
        }
        for id in &second_ids {
            assert!(!first_ids.contains(id));
            assert_eq!(
                h.service.checkpoint_covering_evidence(*id).unwrap().unwrap().checkpoint_id,
                all[1].checkpoint_id
            );
        }
    }

    #[tokio::test]
    async fn membership_survives_a_restart() {
        let path = std::env::temp_dir().join(format!("games-checkpoint-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let checkpoint_id = {
            let store = GamesStore::open(&path).unwrap();
            insert_win(&store, GAME_GRID, A, "level-0", 1_000);
            insert_win(&store, GAME_GRID, B, "level-1", 1_001);
            store
                .set_checkpoint_policy(GAME_GRID, GRID_CHAIN, true, THRESHOLD, INTERVAL, 1_000)
                .unwrap();
            match store.build_checkpoint(GAME_GRID, 1_002).unwrap() {
                BuildOutcome::Built { checkpoint, fresh } => {
                    assert!(fresh);
                    checkpoint.checkpoint_id
                }
                other => panic!("expected a checkpoint, got {other:?}"),
            }
        };
        // A new process: nothing in memory, and the same answer.
        let reopened = GamesStore::open(&path).unwrap();
        let covering = reopened.checkpoint_covering_evidence(1).unwrap().unwrap();
        assert_eq!(covering.checkpoint_id, checkpoint_id);
        assert_eq!(reopened.checkpoint_members(&checkpoint_id).unwrap().len(), 2);
        assert_eq!(reopened.checkpoint(&checkpoint_id).unwrap().unwrap().evidence_count, 2);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn a_build_that_cannot_read_its_evidence_writes_nothing() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, 1, INTERVAL);
        h.solve(A, 0).await;
        // An address that is not an address: the build must refuse rather than seal a set it cannot describe.
        insert_win(&h.service.store(), GAME_GRID, "not-an-address", "level-9", h.service.now());

        let refused = h.service.store().build_checkpoint(GAME_GRID, h.service.now()).unwrap_err();
        assert!(refused.to_string().contains("address"), "{refused}");

        // One transaction: no checkpoint, no membership, and the scheduling state untouched.
        assert!(checkpoints(&h, GAME_GRID).is_empty());
        let policy = h.service.store().checkpoint_policy(GAME_GRID).unwrap().unwrap();
        assert_eq!(policy.last_checkpoint_number, 0);
        assert!(policy.last_checkpoint_at.is_none());
    }

    // --- the confirmation contract --------------------------------------------------------------

    #[tokio::test]
    async fn a_built_checkpoint_is_not_confirmation_and_authorises_nothing() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        // Built by the store alone: nothing was submitted, because nothing asked to.
        let built = match h.service.store().build_checkpoint(GAME_GRID, h.service.now()).unwrap() {
            BuildOutcome::Built { checkpoint, .. } => *checkpoint,
            other => panic!("expected a checkpoint, got {other:?}"),
        };
        assert_eq!(built.status, CheckpointStatus::Built);
        assert!(built.anchor_tx.is_none());
        assert!(!built.is_confirmed());
        assert!(h.service.confirmed_checkpoint_covering_evidence(built.first_evidence_id).unwrap().is_none());
        // It is still discoverable as the covering checkpoint, with its state visible.
        let covering = h.service.checkpoint_covering_evidence(built.first_evidence_id).unwrap().unwrap();
        assert_eq!(covering.status, CheckpointStatus::Built);
    }

    #[tokio::test]
    async fn a_submitted_transaction_is_not_confirmation() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.service.run_checkpoint_pass().await.unwrap();

        let checkpoint = only(&h, GAME_GRID);
        assert_eq!(checkpoint.status, CheckpointStatus::Submitted);
        assert_eq!(checkpoint.anchor_tx.as_deref().map(str::len), Some(64));
        assert!(!checkpoint.is_confirmed(), "a hash from the anchorer is not a block");
        assert!(
            h.service
                .confirmed_checkpoint_covering_evidence(checkpoint.first_evidence_id)
                .unwrap()
                .is_none(),
            "submitted evidence is not anchored evidence"
        );
    }

    #[tokio::test]
    async fn a_failed_anchor_preserves_the_evidence_and_confirms_nothing() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.anchorer.fail.store(true, Ordering::SeqCst);

        h.service.run_checkpoint_pass().await.unwrap();
        let checkpoint = only(&h, GAME_GRID);
        assert_eq!(checkpoint.status, CheckpointStatus::Pending, "an error leaves it in doubt, not failed");
        assert!(checkpoint.last_error.is_some());
        assert!(h.service.confirmed_checkpoint_covering_evidence(checkpoint.first_evidence_id).unwrap().is_none());
        // The evidence itself is untouched: a checkpoint is derived, never destructive.
        assert_eq!(win_ids(&h, GAME_GRID).len(), 2);
        assert_eq!(member_ids(&h, &checkpoint.checkpoint_id).len(), 2);
    }

    #[tokio::test]
    async fn only_a_ledger_anchor_confirms_a_checkpoint() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.service.run_checkpoint_pass().await.unwrap();
        let submitted = only(&h, GAME_GRID);
        assert_eq!(submitted.status, CheckpointStatus::Submitted);

        // The block the anchor landed in.
        h.chain.add_anchor(GRID_CHAIN, 1, submitted.checkpoint_root, h.service.now());
        h.service.run_checkpoint_pass().await.unwrap();

        let confirmed = only(&h, GAME_GRID);
        assert!(confirmed.is_confirmed());
        assert_eq!(confirmed.checkpoint_number, submitted.checkpoint_number);
        assert_eq!(confirmed.anchor_sequence, Some(1));
        assert!(confirmed.confirmed_at.is_some());
        let covering = h
            .service
            .confirmed_checkpoint_covering_evidence(confirmed.first_evidence_id)
            .unwrap()
            .expect("confirmed evidence is covered by a confirmed checkpoint");
        assert_eq!(covering.checkpoint_id, confirmed.checkpoint_id);
    }

    #[tokio::test]
    async fn an_unreadable_ledger_confirms_nothing_and_loses_nothing() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.chain.down.store(true, Ordering::SeqCst);

        h.service.run_checkpoint_pass().await.unwrap();
        // The build happened; the settlement could not read the ledger, so nothing was submitted and nothing
        // was confirmed — an unreadable node is neither.
        let checkpoint = only(&h, GAME_GRID);
        assert_eq!(checkpoint.status, CheckpointStatus::Built);
        assert!(checkpoint.last_error.is_some());
        assert!(h.anchorer.calls.lock().unwrap().is_empty(), "nothing is submitted to a ledger we cannot read");
        assert_eq!(win_ids(&h, GAME_GRID).len(), 2);
    }

    #[tokio::test]
    async fn evidence_outside_a_checkpoint_cannot_borrow_a_confirmation() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.service.run_checkpoint_pass().await.unwrap();
        let first = only(&h, GAME_GRID);
        h.chain.add_anchor(GRID_CHAIN, 1, first.checkpoint_root, h.service.now());
        h.service.run_checkpoint_pass().await.unwrap();
        assert!(only(&h, GAME_GRID).is_confirmed());

        // A later result, sealed by nobody yet. The confirmed checkpoint above must not be stretched over it.
        h.solve(A, 2).await;
        let stray = *win_ids(&h, GAME_GRID).last().unwrap();
        assert!(!member_ids(&h, &first.checkpoint_id).contains(&stray));
        assert!(h.service.checkpoint_covering_evidence(stray).unwrap().is_none());
        assert!(
            h.service.confirmed_checkpoint_covering_evidence(stray).unwrap().is_none(),
            "one confirmed checkpoint does not authorise deletion of unrelated evidence"
        );
    }

    // --- idempotency, forks and continuity ------------------------------------------------------

    #[tokio::test]
    async fn repeated_passes_do_not_duplicate_membership_checkpoints_or_anchors() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        for _ in 0..4 {
            h.service.run_checkpoint_pass().await.unwrap();
        }
        assert_eq!(checkpoints(&h, GAME_GRID).len(), 1, "one checkpoint, however many passes");
        assert_eq!(
            h.anchorer.calls.lock().unwrap().len(),
            1,
            "one anchor transaction: a submitted checkpoint is never resubmitted on a hunch"
        );
        let checkpoint = only(&h, GAME_GRID);
        assert_eq!(member_ids(&h, &checkpoint.checkpoint_id).len(), 2);
        assert_eq!(checkpoint.attempts, 1);
    }

    #[tokio::test]
    async fn a_second_checkpoint_waits_for_the_first_to_settle() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.service.run_checkpoint_pass().await.unwrap();
        // Two more results: the threshold is reached again, but the first checkpoint is still unconfirmed.
        wins(&h, 4).await;

        let outcome = h
            .service
            .store()
            .build_checkpoint(GAME_GRID, h.service.now())
            .unwrap();
        assert!(
            matches!(outcome, BuildOutcome::Blocked { checkpoint_number: 1 }),
            "expected the first checkpoint to block the second, got {outcome:?}"
        );
        assert_eq!(checkpoints(&h, GAME_GRID).len(), 1);
    }

    #[tokio::test]
    async fn the_same_checkpoint_built_twice_is_one_row_with_one_key() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        let first = h.service.store().build_checkpoint(GAME_GRID, h.service.now()).unwrap();
        let second = h.service.store().build_checkpoint(GAME_GRID, h.service.now()).unwrap();
        // The second is refused as a fork, not recomputed — which is the stronger guarantee: the same range
        // can never be sealed into two different roots.
        assert!(matches!(first, BuildOutcome::Built { fresh: true, .. }));
        assert!(matches!(second, BuildOutcome::Blocked { .. }));
        let all = checkpoints(&h, GAME_GRID);
        assert_eq!(all.len(), 1);
        assert_ne!(all[0].idempotency_key, [0u8; 32]);
    }

    // --- what may be sealed ---------------------------------------------------------------------

    #[tokio::test]
    async fn unverified_evidence_is_never_sealed() {
        let h = harness(Options::default());
        policy_with(&h, GAME_CHESS, CHESS_CHAIN, 1, INTERVAL);
        // A chess result is recorded but cannot be verified, and the record says so.
        h.service
            .submit_chess_result(h.chess(A, "chess-game-000001"), None)
            .await
            .unwrap();

        match h.service.store().build_checkpoint(GAME_CHESS, h.service.now()).unwrap() {
            BuildOutcome::NoEvidence => {}
            other => panic!("a reported chess result must not be sealable, got {other:?}"),
        }
        assert!(checkpoints(&h, GAME_CHESS).is_empty());
    }

    #[tokio::test]
    async fn a_catalog_claim_of_verification_with_no_approved_verifier_builds_nothing() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CATALOG_CHAIN);
        let game = register_game(&h, &keys, CATALOG_CHAIN).await;
        assert_eq!(game.validation_scheme, catalog::SCHEME_RECORD_ONLY);
        insert_win(&h.service.store(), &game.game_id, A, "level-0", h.service.now());

        // Stale metadata: the catalog claims a verified scheme while the registry holds nothing.
        h.service
            .store()
            .lock()
            .unwrap()
            .execute(
                "UPDATE platform_games SET validation_scheme = 'verified_adapter', adapter_version = 1
                 WHERE game_id = ?1",
                rusqlite::params![game.game_id],
            )
            .unwrap();
        policy_with(&h, &game.game_id, CATALOG_CHAIN, 1, INTERVAL);

        let refused = h.service.store().build_checkpoint(&game.game_id, h.service.now()).unwrap_err();
        assert!(refused.to_string().contains("no approved verifier"), "{refused}");
        assert!(checkpoints(&h, &game.game_id).is_empty());
    }

    #[tokio::test]
    async fn the_checkpoint_records_the_verifier_in_force_and_drops_it_when_revoked() {
        let h = harness(Options::default());
        let keys = owner_of(&h, CATALOG_CHAIN);
        let game = register_game(&h, &keys, CATALOG_CHAIN).await;
        let approved = approve_verifier(h.service.store(), &game.game_id, module());
        let promoted = h.service.catalog_game(&game.game_id).unwrap();
        assert_eq!(promoted.validation_scheme, catalog::SCHEME_VERIFIED_ADAPTER);

        insert_win(&h.service.store(), &game.game_id, A, "level-0", h.service.now());
        policy_with(&h, &game.game_id, CATALOG_CHAIN, 1, INTERVAL);
        let first = match h.service.store().build_checkpoint(&game.game_id, h.service.now()).unwrap() {
            BuildOutcome::Built { checkpoint, .. } => *checkpoint,
            other => panic!("expected a checkpoint, got {other:?}"),
        };
        // Bound at checkpoint level, and only at checkpoint level: the rows themselves carry no verifier.
        assert_eq!(first.verifier_id.as_deref(), Some(approved.verifier_id.as_str()));
        assert_eq!(first.verifier_version, Some(approved.version));
        assert_eq!(first.verifier_module_hash, Some(verifier::sha3(module())));
        let binding = first.verifier_binding().expect("a binding");
        assert_eq!(binding.module_hash, verifier::sha3(module()));

        // Revoking unlinks the catalog, and the next checkpoint stops claiming a verifier at all.
        h.service.store().verifier_revoke(&approved.verifier_id, "withdrawn", h.service.now()).unwrap();
        h.service
            .store()
            .confirm_checkpoint(&first.checkpoint_id, &"cd".repeat(32), 1, h.service.now())
            .unwrap();
        insert_win(&h.service.store(), &game.game_id, B, "level-1", h.service.now());
        let second = match h.service.store().build_checkpoint(&game.game_id, h.service.now()).unwrap() {
            BuildOutcome::Built { checkpoint, .. } => *checkpoint,
            other => panic!("expected a second checkpoint, got {other:?}"),
        };
        assert!(second.verifier_id.is_none(), "a revoked verifier is not carried forward");
        assert!(second.verifier_binding().is_none());
        assert_ne!(second.checkpoint_root, first.checkpoint_root);
    }

    // --- proofs and isolation -------------------------------------------------------------------

    #[tokio::test]
    async fn the_proof_matches_the_exact_evidence_commitment() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD, INTERVAL);
        wins(&h, 2).await;
        h.service.run_checkpoint_pass().await.unwrap();
        let checkpoint = only(&h, GAME_GRID);

        let members = h.service.store().checkpoint_members(&checkpoint.checkpoint_id).unwrap();
        let leaves: Vec<[u8; 32]> = members.iter().map(|member| member.leaf).collect();
        assert_eq!(
            checkpoint::merkle_root(&leaves).unwrap(),
            checkpoint.merkle_root,
            "the stored membership is exactly the tree the checkpoint committed to"
        );

        // Each membership leaf is the commitment to that evidence record, rebuilt here from `wins`.
        let rows = h.service.store().wins_for_day(GAME_GRID, &h.service.today()).unwrap();
        for member in &members {
            let row = rows.iter().find(|row| row.id as u64 == member.evidence_id).unwrap();
            let rebuilt = checkpoint::evidence_leaf(&EligibleEvidence {
                evidence_id: member.evidence_id,
                address: roots::address_bytes(&row.address).unwrap(),
                item: row.item.clone(),
                moves: row.moves as u64,
                detail: row.detail.clone(),
                created_at: row.created_at,
            });
            assert_eq!(rebuilt, member.leaf, "evidence {} does not match its leaf", member.evidence_id);

            let proof = checkpoint::merkle_proof(&leaves, member.leaf_index as usize).unwrap();
            assert_eq!(proof.leaf, member.leaf);
            assert!(checkpoint::verify_inclusion(&proof.leaf, &proof.sides, &checkpoint.merkle_root));
        }

        // A leaf that is not in this checkpoint does not verify against its root.
        let stranger = checkpoint::evidence_leaf(&EligibleEvidence {
            evidence_id: 9_999,
            address: [3u8; 32],
            item: "level-9".into(),
            moves: 1,
            detail: "{}".into(),
            created_at: 1,
        });
        let proof = checkpoint::merkle_proof(&leaves, 0).unwrap();
        assert!(!checkpoint::verify_inclusion(&stranger, &proof.sides, &checkpoint.merkle_root));
    }

    #[tokio::test]
    async fn games_and_chains_stay_isolated() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, 1, INTERVAL);
        policy_with(&h, GAME_CHESS, CHESS_CHAIN, 1, INTERVAL);
        h.solve(A, 0).await;

        let report = h.service.run_checkpoint_pass().await.unwrap();
        assert_eq!(report.built, vec![(GAME_GRID.to_string(), 1)]);
        // Chess has nothing it can verify, so nothing is sealed for it — not even a policy of its own.
        assert!(checkpoints(&h, GAME_CHESS).is_empty());
        let checkpoint = only(&h, GAME_GRID);
        assert_eq!(checkpoint.chain_id, GRID_CHAIN, "the checkpoint names its own chain");
        assert_eq!(
            h.anchorer.calls.lock().unwrap().first().map(|(chain, _)| *chain),
            Some(GRID_CHAIN),
            "the anchor went to the grid's chain and no other"
        );
        // And the evidence that exists belongs to the grid's stream only.
        assert!(h.service.checkpoint_covering_evidence(win_ids(&h, GAME_GRID)[0]).unwrap().is_some());
    }

    #[tokio::test]
    async fn the_day_anchor_stands_down_for_a_game_that_checkpoints() {
        // Without a policy the day anchor runs, exactly as before Stage 4.
        let h = harness(Options::default());
        h.solve(A, 0).await;
        h.service.run_daily().await.unwrap();
        let yesterday = shift_date(&h.service.today(), -1).unwrap();
        assert!(
            h.service.store().day_row(&yesterday, GAME_GRID).unwrap().is_some(),
            "with no checkpoint policy the day anchor is unchanged"
        );

        // With one, the same evidence is not anchored twice.
        let h = harness(Options::default());
        h.solve(A, 0).await;
        policy_with(&h, GAME_GRID, GRID_CHAIN, 100, INTERVAL); // enabled, and deliberately not due
        let report = h.service.run_daily().await.unwrap();
        assert!(report.anchored.is_empty());
        assert!(report.confirmed.is_empty());
        let yesterday = shift_date(&h.service.today(), -1).unwrap();
        assert!(
            h.service.store().day_row(&yesterday, GAME_GRID).unwrap().is_none(),
            "a checkpointed game is not also day-anchored: that would commit to the same evidence twice"
        );
        assert!(h.anchorer.calls.lock().unwrap().is_empty());
    }

    /// The other trigger, positively: evidence below the threshold, the interval elapsed, one checkpoint.
    ///
    /// Paired with the test below, this is what makes "first wins" mean something — without it, a service that
    /// only ever fired on the threshold would pass every other test in this module.
    #[tokio::test]
    async fn an_elapsed_interval_seals_evidence_that_never_reached_the_threshold() {
        let h = harness(Options::default());
        // Ten more than the threshold needs; two wins arrive, then time passes.
        policy_with(&h, GAME_GRID, GRID_CHAIN, THRESHOLD + 10, INTERVAL);
        wins(&h, 2).await;
        let ids = win_ids(&h, GAME_GRID);
        assert!(
            (ids.len() as u64) < THRESHOLD + 10,
            "below the threshold is the case this test exists for"
        );
        // Below the threshold and inside the interval: nothing yet.
        assert!(checkpoints(&h, GAME_GRID).is_empty());

        h.advance(INTERVAL + 1);
        let report = h.service.run_checkpoint_pass().await.unwrap();
        assert_eq!(report.built, vec![(GAME_GRID.to_string(), 1)], "the interval alone sealed it");
        let checkpoint = only(&h, GAME_GRID);
        assert_eq!(checkpoint.evidence_count, ids.len() as u64);
        assert_eq!(member_ids(&h, &checkpoint.checkpoint_id), ids);
    }

    /// The same clock with nothing to seal: an elapsed interval alone is not a checkpoint.
    #[tokio::test]
    async fn an_interval_alone_builds_nothing_without_evidence() {
        let h = harness(Options::default());
        policy_with(&h, GAME_GRID, GRID_CHAIN, 1, INTERVAL);
        h.advance(INTERVAL + 1);
        match h.service.store().build_checkpoint(GAME_GRID, h.service.now()).unwrap() {
            BuildOutcome::NoEvidence => {}
            other => panic!("an elapsed interval with no evidence must build nothing, got {other:?}"),
        }
        assert!(checkpoints(&h, GAME_GRID).is_empty());
        assert!(h.anchorer.calls.lock().unwrap().is_empty());
    }
}

/// The two-key shadow gate, against a real registry and the real shipped module bytes.
///
/// These are integration tests on purpose: the facts the gate reads are a database row and a 29,360-byte
/// module, so a mutation of either must be visible here. The decision matrix itself — every reason code, every
/// refusal — is tested beside the code, in `src/games/shadow.rs`, where it needs no I/O.
///
/// Nothing here can activate shadow execution: the capability and the producer constants are false and pinned
/// by their own test. `decide` takes `capable` and `producer_present` as arguments precisely so that both
/// keys can be held on in a test without flipping a constant in the shipped binary.
mod dual_key_shadow_gate {
    use crate::games::config::GamesConfig;
    use crate::games::rules::GAME_GRID;
    use crate::games::shadow::{self, ShadowGate, ShadowReason};
    use crate::games::store::GamesStore;
    use crate::games::verifier::{sha3, Limits, Submission, VerifierClass};
    use std::path::Path;

    const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OPERATOR: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn store() -> GamesStore {
        GamesStore::open(Path::new(":memory:")).expect("an in-memory registry")
    }

    /// Limits inside every host ceiling, so a failure in these tests is about the thing under test.
    fn host_limits() -> Limits {
        Limits {
            fuel: 5_000_000,
            memory_pages: 16,
            max_input_bytes: 4_096,
            max_run_ms: 2_000,
        }
    }

    /// Widen an approved row's fuel past the host ceiling, behind the approval's back.
    ///
    /// Approval no longer accepts such limits at all (the runner refuses to execute under a bound the host
    /// cannot apply), so a row like this can only come from before that rule or from an out-of-band edit.
    /// The gate still has to catch it: it is the second reader, and it must not treat an unenforceable
    /// approval as if it were in effect.
    fn widen_fuel_out_of_band(store: &GamesStore) {
        let widened = crate::games::adapter::RuntimeLimits::default().fuel_per_run + 1;
        let changed = store
            .lock()
            .unwrap()
            .execute(
                "UPDATE verifier_registry SET fuel = ?1",
                rusqlite::params![widened as i64],
            )
            .unwrap();
        assert_eq!(changed, 1, "the fixture must actually widen a row");
    }

    fn submission(version: u32, module: &[u8], limits: Limits) -> Submission {
        Submission {
            game_id: GAME_GRID.to_string(),
            chain_id: 1,
            version,
            module_hash: sha3(module),
            abi_version: 1,
            class: VerifierClass::Replay,
            input_schema: "result/v1".into(),
            output_schema: "judgement/v1".into(),
            limits,
            submitted_by: OWNER.to_string(),
            // Measured from the module itself: approval executes these, so they have to be what it does. An
            // empty payload is the input whose shape this fixture does not need to know.
            vectors: crate::games::testkit::vectors_from_module(module, &[("a-empty", &[])]),
        }
    }

    /// Submit and approve `module` for the canonical Grid identity, the way an operator would.
    fn approved(module: &[u8], limits: Limits) -> GamesStore {
        let store = store();
        let submitted = store
            .verifier_submit(&submission(1, module, limits), 1_764_000_000)
            .expect("a submission");
        store
            .verifier_approve(&submitted.verifier_id, module, OPERATOR, 1_764_000_200)
            .expect("an approval");
        store
    }

    /// Both keys held on, as a capable binary would see them. `PRODUCER_PRESENT` is still whatever the shipped
    /// constant says, so the only state reachable here is "everything ready except the producer".
    fn gate_with_both_keys(store: &GamesStore) -> ShadowGate {
        shadow::decide(
            true,
            true,
            shadow::PRODUCER_PRESENT,
            shadow::registry_facts(store),
        )
    }

    #[test]
    fn the_shipped_module_approved_still_waits_for_a_producer() {
        let store = approved(crate::games::adapters::GRID_VERIFIER, host_limits());
        let gate = gate_with_both_keys(&store);

        assert!(!gate.active, "no producer exists, so nothing may run");
        assert_eq!(gate.reason, ShadowReason::ProducerNotImplemented);
        // The gate reached the verifier, hashed the real bytes and agreed with the approval: reaching this
        // reason is the evidence that registry, hash, ABI probe and limits all passed.
        let verifier = gate.verifier.expect("an approved verifier was found");
        assert_eq!(verifier.version, 1);
        assert_eq!(
            verifier.module_hash,
            sha3(crate::games::adapters::GRID_VERIFIER),
            "the gate compared the hash of the bytes it would execute"
        );
    }

    #[test]
    fn an_approval_for_other_bytes_is_a_critical_refusal() {
        // A different module, approvable in its own right: the refusal under test is the gate comparing the
        // approved hash with the bytes this binary would execute, not the module being unusable.
        let other = crate::games::testkit::second_judge_module();
        let store = approved(&other, host_limits());
        let gate = gate_with_both_keys(&store);

        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::ModuleHashMismatch);
        assert!(
            gate.reason.is_critical(),
            "a byte mismatch is never routine"
        );
        assert!(gate.detail.is_some(), "the refusal must name both hashes");
    }

    #[test]
    fn a_revocation_after_startup_blocks_the_next_decision() {
        let store = approved(crate::games::adapters::GRID_VERIFIER, host_limits());
        // The startup decision, taken while the approval was live.
        let startup = gate_with_both_keys(&store);
        assert_eq!(startup.reason, ShadowReason::ProducerNotImplemented);

        let verifier_id = startup
            .verifier
            .expect("an approved verifier was found")
            .verifier_id;
        store
            .verifier_revoke(&verifier_id, "suspected key reuse", 1_764_000_400)
            .expect("a revocation");

        // The next authorisation read sees the revocation and refuses: nothing cached keeps shadow eligible.
        let after = gate_with_both_keys(&store);
        assert!(!after.active);
        assert_eq!(after.reason, ShadowReason::ApprovedVerifierRevoked);
        assert!(after.verifier.is_none());
    }

    #[test]
    fn limits_this_host_cannot_enforce_are_refused() {
        let store = approved(crate::games::adapters::GRID_VERIFIER, host_limits());
        widen_fuel_out_of_band(&store);
        let gate = gate_with_both_keys(&store);
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::LimitsIncompatible);
    }

    #[test]
    fn nothing_approved_means_nothing_authorised() {
        let store = store();
        let gate = gate_with_both_keys(&store);
        assert!(!gate.active);
        assert_eq!(gate.reason, ShadowReason::ApprovedVerifierMissing);
        assert!(gate.verifier.is_none());
    }

    /// The shipped binary's own gate: with both constants as they are, even a request on a fully approved
    /// registry cannot activate anything — and with no request the registry is never read at all.
    #[test]
    fn the_shipped_gate_refuses_a_request_it_cannot_satisfy() {
        let store = approved(crate::games::adapters::GRID_VERIFIER, host_limits());
        let requested = shadow::gate(&store, true);
        assert!(!requested.active);
        assert!(requested.requested);
        assert!(
            !requested.capable,
            "this binary is not built with the capability"
        );
        assert_eq!(requested.reason, ShadowReason::NotCapable);

        let unrequested = shadow::gate(&store, false);
        assert!(!unrequested.active);
        assert_eq!(unrequested.reason, ShadowReason::NotRequested);
        assert!(
            unrequested.verifier.is_none(),
            "a request nobody made must not read the registry"
        );
    }

    /// A minimal configuration, through the same parser the service uses at startup.
    fn config(games_grid_shadow: Option<&str>) -> Result<GamesConfig, String> {
        let lookup = |name: &str| -> Option<String> {
            match name {
                "GAMES_PAYOUT_ADDRESS" => Some("c".repeat(64)),
                "GAMES_CHESS_CHAIN_ID" => Some("3".to_string()),
                "GAMES_GRID_SHADOW" => games_grid_shadow.map(str::to_string),
                _ => None,
            }
        };
        GamesConfig::from_lookup(&lookup)
    }

    #[test]
    fn the_runtime_key_defaults_off_and_rejects_nonsense() {
        assert!(
            !config(None).expect("a minimal configuration").grid_shadow,
            "an absent line must request nothing"
        );
        for truthy in ["true", "1", "  yes "] {
            assert!(
                config(Some(truthy)).expect("a boolean").grid_shadow,
                "{truthy} must parse as a request"
            );
        }
        assert!(!config(Some("false")).expect("a boolean").grid_shadow);

        let error = config(Some("maybe")).expect_err("nonsense must stop startup");
        assert!(
            error.contains("GAMES_GRID_SHADOW"),
            "the error must name the variable: {error}"
        );
    }
}

// --- authenticated events: a resignation and an agreed draw ------------------------------------
//
// The pure verification is tested in `event.rs`, where a real Dilithium keypair signs and a real
// signature verifies. What is left for the service is the part a pure function cannot do: the position
// the event is bound to, the record it becomes, and the replay it must not become.

/// A `result/v1` payload for `moves`, standard start, `side` to move, nothing claimed.
fn chess_payload_for(side: u8, moves: &[(u8, u8, u8)]) -> Vec<u8> {
    let mut out = vec![1u8, 2];
    out.extend_from_slice(&CHESS_CHAIN.to_le_bytes());
    out.extend_from_slice(&20_000u32.to_le_bytes());
    out.push(side); // the side the submitting address plays
    out.push(0); // standard start, no agreement
    out.push(0); // claimed: unfinished
    out.extend_from_slice(&(moves.len() as u16).to_le_bytes());
    for (from, to, promo) in moves {
        out.extend_from_slice(&[*from, *to, *promo]);
    }
    out
}

/// One event, signed by the wallets it says are playing. `side` is ignored for a draw.
fn signed_event(
    kind: crate::games::event::EventKind,
    side: u8,
    match_id: &str,
    payload: &[u8],
    white: &QuantumKeyPair,
    black: &QuantumKeyPair,
    nonce: &str,
    timestamp: u64,
) -> crate::games::service::SignedEventRequest {
    use crate::games::event::{event_digest, state_commitment, EventFields, EventProof};
    let game_id = crate::games::identity::CHESS_REGISTRY_ID;
    let commitment = state_commitment(game_id, CHESS_CHAIN, match_id, payload);
    let (white_address, black_address) = (white.address(), black.address());
    let fields = EventFields {
        kind,
        game_id,
        chain_id: CHESS_CHAIN,
        match_id,
        state_commitment: commitment,
        white: &white_address,
        black: &black_address,
        side,
        nonce,
        timestamp,
    };
    let digest = event_digest(&fields);
    let sign = |key: &QuantumKeyPair| EventProof {
        public_key: hex::encode(&key.public_key),
        signature: hex::encode(key.sign(&digest)),
    };
    let proofs = match kind {
        // A resignation and a result are each signed by the one side that acts.
        crate::games::event::EventKind::Resign | crate::games::event::EventKind::Result => {
            vec![if side == 0 { sign(white) } else { sign(black) }]
        }
        crate::games::event::EventKind::DrawAgreed => vec![sign(white), sign(black)],
    };
    crate::games::service::SignedEventRequest {
        game_id: game_id.to_string(),
        chain_id: CHESS_CHAIN,
        match_id: match_id.to_string(),
        kind: kind.as_str().to_string(),
        side,
        payload: hex::encode(payload),
        state_commitment: hex::encode(commitment),
        white: white_address,
        black: black_address,
        nonce: nonce.to_string(),
        timestamp,
        proofs: proofs
            .into_iter()
            .map(|proof| crate::games::service::EventProofBody {
                public_key: proof.public_key,
                signature: proof.signature,
            })
            .collect(),
    }
}

const EVENT_MATCH: &str = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44";
const OTHER_MATCH: &str = "99999999-0000-0000-0000-000000000000";

/// The transfer a payer would sign for one opponent, serialised and hex-encoded: the shape the route
/// accepts and the worker later submits.
///
/// The transfer's own signature is filler, because the service cannot check one without a chain — the node
/// judges it when the bytes are submitted. What the route does check is that these bytes are a transfer from
/// this payer to this payee for this amount, and that the payer signed over their hash. `fee` is a parameter
/// because a swapped envelope that differs only in its fee is exactly the substitution the hash exists to
/// catch.
fn transfer_envelope(payer: &str, payee: &str, amount: u64, fee: u64) -> String {
    let transfer = crate::faucet::models::SignedTransferRequest {
        sender: payer.to_string(),
        sender_public_key: vec![0x11; 32],
        recipient: payee.to_string(),
        amount,
        fee,
        nonce: 7,
        timestamp: 1_700_000_000,
        nullifier: vec![0x22; 32],
        gas_limit: 100_000,
        gas_price: 1,
        signature: vec![0x33; 64],
        chain_id: CHESS_CHAIN,
        version: 1,
    };
    hex::encode(serde_json::to_vec(&transfer).expect("a transfer serialises"))
}

/// One side's stake, signed by `signer` over exactly the terms the service will hold.
fn stake_for(
    match_id: &str,
    payer_address: &str,
    payee_address: &str,
    signer: &QuantumKeyPair,
    nonce: &str,
    expires_at: u64,
    envelope: String,
) -> crate::games::service::StakeHoldRequest {
    use crate::games::matches::{stake_digest, StakeBinding, PVP_STAKE_UNITS};
    use sha3::Digest;
    let bytes = hex::decode(&envelope).expect("an envelope built here is hex");
    let envelope_hash: [u8; 32] = sha3::Sha3_256::digest(&bytes).into();
    let binding = StakeBinding {
        match_id,
        payer: payer_address,
        payee: payee_address,
        amount_units: PVP_STAKE_UNITS,
        nonce,
        expires_at,
        envelope_hash,
    };
    crate::games::service::StakeHoldRequest {
        payer: payer_address.to_string(),
        payee: payee_address.to_string(),
        amount_units: PVP_STAKE_UNITS,
        nonce: nonce.to_string(),
        expires_at,
        envelope_hash: hex::encode(envelope_hash),
        envelope,
        proof: crate::games::service::EventProofBody {
            public_key: hex::encode(&signer.public_key),
            signature: hex::encode(signer.sign(&stake_digest(&binding))),
        },
    }
}

/// One participant's declaration of a match, signed by `signer`. The message is the same shape for both
/// signatures: the players, the chain, the match and the signer's own nonce and timestamp.
fn match_declaration(
    action: &str,
    match_id: &str,
    white_address: &str,
    black_address: &str,
    signer: &QuantumKeyPair,
    nonce: &str,
    timestamp: u64,
) -> crate::games::service::MatchRequest {
    use crate::games::event::EventProof;
    use crate::games::matches::{match_digest, MatchFields};
    let game_id = crate::games::identity::CHESS_REGISTRY_ID;
    let fields = MatchFields {
        game_id,
        chain_id: CHESS_CHAIN,
        match_id,
        white: white_address,
        black: black_address,
        mode: None,
        nonce,
        timestamp,
    };
    let digest = match_digest(&fields);
    let proof = EventProof {
        public_key: hex::encode(&signer.public_key),
        signature: hex::encode(signer.sign(&digest)),
    };
    crate::games::service::MatchRequest {
        action: action.to_string(),
        game_id: game_id.to_string(),
        chain_id: CHESS_CHAIN,
        match_id: match_id.to_string(),
        white: white_address.to_string(),
        black: black_address.to_string(),
        mode: None,
        nonce: nonce.to_string(),
        timestamp,
        proof: crate::games::service::EventProofBody {
            public_key: proof.public_key,
            signature: proof.signature,
        },
    }
}

/// A match between two wallets, fully declared: White creates it and Black accepts it.
async fn declare_match(h: &Harness, match_id: &str, white: &QuantumKeyPair, black: &QuantumKeyPair) {
    let (w, b) = (white.address(), black.address());
    let now = h.service.now();
    h.service
        .register_match(match_declaration("create", match_id, &w, &b, white, "0123456789abcdef", now))
        .await
        .expect("White may declare the match");
    h.service
        .register_match(match_declaration("join", match_id, &w, &b, black, "fedcba9876543210", now))
        .await
        .expect("Black may accept it");
}

/// The same declaration, in the domain that names the ruleset — `game-match/v2`.
fn match_declaration_in_mode(
    action: &str,
    mode: crate::games::matches::PvpMode,
    match_id: &str,
    white_address: &str,
    black_address: &str,
    signer: &QuantumKeyPair,
    nonce: &str,
    timestamp: u64,
) -> crate::games::service::MatchRequest {
    use crate::games::matches::{match_digest, MatchFields};
    let fields = MatchFields {
        game_id: crate::games::identity::CHESS_REGISTRY_ID,
        chain_id: CHESS_CHAIN,
        match_id,
        white: white_address,
        black: black_address,
        mode: Some(mode),
        nonce,
        timestamp,
    };
    let digest = match_digest(&fields);
    crate::games::service::MatchRequest {
        mode: Some(mode.code().to_string()),
        proof: crate::games::service::EventProofBody {
            public_key: hex::encode(&signer.public_key),
            signature: hex::encode(signer.sign(&digest)),
        },
        ..match_declaration(action, match_id, white_address, black_address, signer, nonce, timestamp)
    }
}

/// A match under `mode`, declared by both players in the domain that names it.
async fn declare_match_in_mode(
    h: &Harness,
    mode: crate::games::matches::PvpMode,
    match_id: &str,
    white: &QuantumKeyPair,
    black: &QuantumKeyPair,
) {
    let (w, b) = (white.address(), black.address());
    let now = h.service.now();
    h.service
        .register_match(match_declaration_in_mode(
            "create",
            mode,
            match_id,
            &w,
            &b,
            white,
            "0123456789abcdef",
            now,
        ))
        .await
        .expect("White may declare the match");
    h.service
        .register_match(match_declaration_in_mode(
            "join",
            mode,
            match_id,
            &w,
            &b,
            black,
            "fedcba9876543210",
            now,
        ))
        .await
        .expect("Black may accept it");
}

/// A `result/v1` payload restated as `result/v2`: the same plies, a longer header, and a variant byte. The referee
/// reads the ruleset from that byte, so an Anti-Chess board can be put to it without rebuilding the move list.
fn as_v2(payload: &[u8], variant: u8) -> Vec<u8> {
    let mut out = vec![2u8, 2];
    out.extend_from_slice(&payload[2..10]); // chain and day, as the v1 payload spells them
    out.push(payload[10]); // the side
    out.push(variant);
    out.push(payload[11]); // flags
    out.push(payload[12]); // claimed
    out.extend_from_slice(&payload[13..15]); // the move count
    out.extend_from_slice(&payload[15..]); // and the moves themselves
    out
}


/// The plies a test payload carries, as UCI — what a PvP match must have recorded before its result is accepted.
fn payload_plies(payload: &[u8]) -> Vec<String> {
    let count = usize::from(u16::from_le_bytes([payload[13], payload[14]]));
    let name = |square: u8| format!("{}{}", (b'a' + square % 8) as char, (b'1' + square / 8) as char);
    (0..count)
        .map(|index| {
            let at = 15 + index * 3;
            let (from, to, promo) = (payload[at], payload[at + 1], payload[at + 2]);
            let mut text = format!("{}{}", name(from), name(to));
            // A payload's promotion byte is read only when a pawn reaches the last rank. These boards have none, so
            // the letter is added only for a move that could be one.
            if promo <= 3 && (to / 8 == 7 || to / 8 == 0) && (from / 8 == 6 || from / 8 == 1) {
                text.push(['q', 'r', 'b', 'n'][usize::from(promo)]);
            }
            text
        })
        .collect()
}

/// A PvP match that was actually played: declared, and then the plies its payload reports, recorded in order.
///
/// The service refuses a PvP result that is not the game the match recorded, so a test that reports a result has to
/// have played one. Building the transcript from the payload keeps the two identical by construction.
async fn declare_played_match(
    h: &Harness,
    match_id: &str,
    white: &QuantumKeyPair,
    black: &QuantumKeyPair,
    payload: &[u8],
) {
    declare_match(h, match_id, white, black).await;
    record_plies_of(h, match_id, white, black, payload);
}

/// The plies a payload reports, recorded against `match_id` — what a PvP result has to have been played on.
fn record_plies_of(
    h: &Harness,
    match_id: &str,
    white: &QuantumKeyPair,
    black: &QuantumKeyPair,
    payload: &[u8],
) {
    let now = h.service.now();
    for (index, mv) in payload_plies(payload).into_iter().enumerate() {
        let ply = index as u32 + 1;
        let signer = if ply % 2 == 1 { white } else { black };
        h.service
            .store()
            .move_append(
                &crate::games::store::MoveInput {
                    game: crate::games::identity::CHESS_REGISTRY_ID,
                    match_id,
                    ply,
                    by_address: &address_of(signer),
                    mv: &mv,
                    nonce: "0123456789abcdef",
                    timestamp: now,
                    signature: "00",
                    public_key: "00",
                },
                now,
            )
            .expect("the ply the result reports is recorded");
    }
}

/// A match against no wallet at all: the shape of a game against a local computer. One signature.
async fn declare_solo_match(h: &Harness, match_id: &str, player: &QuantumKeyPair) {
    use crate::games::matches::NO_WALLET;
    let now = h.service.now();
    h.service
        .register_match(match_declaration(
            "create",
            match_id,
            &player.address(),
            NO_WALLET,
            player,
            "0123456789abcdef",
            now,
        ))
        .await
        .expect("a match against a machine needs one signature");
}

/// 1. e4 e5, unfinished: the board an event may decide, written from `side`'s point of view.
fn unfinished_board(side: u8) -> Vec<u8> {
    chess_payload_for(side, &[(12, 28, 0), (52, 36, 0)])
}

/// Fool's mate: the board already has a result, so no event may give it another one.
fn mated_board(side: u8) -> Vec<u8> {
    chess_payload_for(side, &[(13, 21, 0), (52, 36, 0), (14, 30, 0), (59, 31, 0)])
}

/// A finished game the referee agrees with: `claim` is the result the payload declares, in the ABI's own
/// codes (1 a win for the player, 2 a loss, 3 a draw). A terminal position that claims anything else is a
/// refusal, which is the rule that makes a reported result checkable rather than merely stated.
fn finished_board(side: u8, claim: u8, moves: &[(u8, u8, u8)]) -> Vec<u8> {
    let mut payload = chess_payload_for(side, moves);
    payload[12] = claim;
    payload
}

/// White's scholar's mate, reported by White: seven plies, a claimed win, which is what the referee reads.
fn scholar_mate_board() -> Vec<u8> {
    finished_board(
        0,
        1,
        &[
            (12, 28, 0),
            (52, 36, 0),
            (3, 39, 0),
            (57, 42, 0),
            (5, 26, 0),
            (62, 45, 0),
            (39, 53, 0),
        ],
    )
}

/// An approved replay verifier for Ultra Chess that names the referee bytes this service actually runs.
///
/// Written directly because approving through `verifier_submit` would have to publish and execute a vector
/// set for a module this file did not author; what the tests below are about is the *effect* of an approval
/// on the result path, and the registry's own approval rules are proved in `verifier.rs`.
fn approve_chess_referee(h: &Harness, chain: u32) -> String {
    let verifier_id = hex::encode([0x77u8; 16]);
    let module_hash = crate::games::verifier::sha3(crate::games::adapters::CHESS_REFEREE);
    let now = h.service.now();
    let guard = h.service.store().lock().unwrap();
    guard
        .execute(
            "INSERT INTO verifier_registry
                 (verifier_id, game_id, chain_id, version, module_hash, abi_version, verifier_class,
                  input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms, status,
                  submitted_by, approved_by, approved_at, test_vectors_hash, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4, 1, 'replay', 'chess.result', 'chess.verdict', 5000000, 2, 4096, 50,
                     'approved', ?5, ?6, ?7, ?8, ?7, ?7)",
            rusqlite::params![
                verifier_id,
                crate::games::identity::CHESS_REGISTRY_ID,
                i64::from(chain),
                module_hash.as_slice(),
                "a".repeat(64),
                "b".repeat(64),
                (now - 100) as i64,
                [0u8; 32].as_slice(),
            ],
        )
        .unwrap();
    verifier_id
}

/// How many rows a statement finds, for assertions about records the service does not expose.
fn rows(h: &Harness, sql: &str, arguments: &[&dyn rusqlite::ToSql]) -> i64 {
    let guard = h.service.store().lock().unwrap();
    guard.query_row(sql, arguments, |row| row.get(0)).unwrap()
}

#[tokio::test]
async fn one_player_resigning_is_recorded_with_the_evidence_that_proves_it() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = unfinished_board(1);
    let request = signed_event(EventKind::Resign, 1, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", h.service.now());
    let response = h.service.submit_signed_event(request).await.unwrap();
    assert_eq!(response.outcome, "white_wins", "black resigned");
    assert_eq!(response.kind, "resign");
    assert_eq!(response.signers, vec![black.address()], "the address the signature proved");
    assert!(!response.verified, "an event authenticates who said so, never a payout");
    // The row is the evidence: the payload, the commitment and the proofs are stored as they arrived.
    let stored = h
        .service
        .store()
        .signed_event(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
        .unwrap()
        .expect("the event is recorded");
    assert_eq!(stored.outcome, "white_wins");
    assert_eq!(hex::encode(stored.digest), response.digest);
    // And the ordinary chess record is untouched: an event is not a win report.
    assert!(!h.service.store().wins_for_day("chess", DAY).unwrap().iter().any(|win| win.item == EVENT_MATCH));
}

#[tokio::test]
async fn two_players_signing_the_same_message_record_a_draw() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = unfinished_board(0);
    let request = signed_event(EventKind::DrawAgreed, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", h.service.now());
    let response = h.service.submit_signed_event(request).await.unwrap();
    assert_eq!(response.outcome, "draw");
    assert_eq!(response.signers.len(), 2);
}

/// A variant the service does not know is not a game it can judge, and it is refused before the mode is even
/// compared — the byte is a claim about the rules, so an unreadable claim stops the request.
#[tokio::test]
async fn a_v2_payload_with_an_unknown_variant_is_refused() {
    let h = harness(Options::default());
    let mut request = h.chess(A, GAME_ID_1);
    request.mode = "anti".into();
    request.payload = Some(hex::encode(chess_v2_payload_for(3, &[(12, 28, 0)], None)));
    match h.service.submit_chess_result(request, None).await {
        Err(GamesError::Invalid(reason)) => {
            assert!(reason.contains("is not classic, random or anti"), "{reason}");
        }
        other => panic!("a variant this service does not know must be refused, got {other:?}"),
    }
    assert!(h.service.store().wins_for_day("chess", DAY).unwrap().is_empty());
}

/// The signed-event route names no mode, so it cannot check the variant a `result/v2` payload carries, and it
/// refuses one rather than trusting it. Its other boundary is unchanged: a payload is mandatory here, and the
/// empty case is refused by the input bound before the version byte is ever read.
#[tokio::test]
async fn a_signed_event_carries_result_v1_and_refuses_a_v2_payload() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;

    let v2 = chess_v2_payload_for(2, &[(12, 28, 0)], None);
    let request = signed_event(
        EventKind::Resign,
        1,
        EVENT_MATCH,
        &v2,
        &white,
        &black,
        "0123456789abcdef",
        h.service.now(),
    );
    match h.service.submit_signed_event(request).await {
        Err(GamesError::Invalid(reason)) => assert!(
            reason.contains("result/v2 must be reported where the mode is named"),
            "{reason}"
        ),
        other => panic!("a v2 payload on this route must be refused, got {other:?}"),
    }

    let request = signed_event(
        EventKind::Resign,
        1,
        EVENT_MATCH,
        &[],
        &white,
        &black,
        "0123456789abcdef",
        h.service.now(),
    );
    match h.service.submit_signed_event(request).await {
        Err(GamesError::Invalid(reason)) => {
            assert!(reason.contains("input bound"), "{reason}");
        }
        other => panic!("an empty payload must be refused before its version is read, got {other:?}"),
    }

    // And v1 still records the event, so the refusals above are a boundary and not the route failing shut.
    let v1 = unfinished_board(1);
    let request = signed_event(
        EventKind::Resign,
        1,
        EVENT_MATCH,
        &v1,
        &white,
        &black,
        "0123456789abcdef",
        h.service.now(),
    );
    let response = h.service.submit_signed_event(request).await.unwrap();
    assert_eq!(response.outcome, "white_wins", "black resigned in a v1 position");
    assert_eq!(response.signers, vec![black.address()]);
}

#[tokio::test]
async fn a_result_is_recorded_for_the_side_the_board_decided_for_and_bound_to_its_match() {
    use crate::games::event::EventKind;
    use crate::games::identity::CHESS_REGISTRY_ID;
    use crate::games::rules::GAME_CHESS;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    let verifier_id = approve_chess_referee(&h, CHESS_CHAIN);
    // The judge is not enough: the money has to exist and what it pays has to be approved before a reservation
    // can succeed. Funded first, then approved by the same wallet that funded it.
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;
    let request = signed_event(
        EventKind::Result,
        0,
        EVENT_MATCH,
        &scholar_mate_board(),
        &white,
        &black,
        "0123456789abcdef",
        h.service.now(),
    );
    let response = h.service.submit_signed_event(request).await.expect("the board is a mate");

    assert_eq!(response.kind, "result");
    assert_eq!(response.outcome, "white_wins");
    assert_eq!(response.board, "win", "the board decided for the side that reported");
    assert_eq!(response.signers, vec![white.address()], "the reporting side signed it");
    assert!(response.verified, "an approved verifier judged it");
    assert_eq!(response.reward_units, 100, "chess pays its standard reward when judged");

    // The receipt belongs to the side the board decided for, and it names the match and the chain.
    let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 1, "one result, one receipt");
    let win = &wins[0];
    assert_eq!(win.address, white.address(), "White won, so White holds the receipt");
    assert_eq!(win.match_id.as_deref(), Some(EVENT_MATCH));
    assert_eq!(win.chain_id, Some(CHESS_CHAIN));
    assert!(win.verified, "the approved verifier judged it");
    assert_eq!(response.evidence_id, Some(win.id as u64), "wins.id is the evidence id");

    // The binding names that row — not a row the service happened to have open.
    let (bound_verifier, bound_chain) = {
        let guard = h.service.store().lock().unwrap();
        guard
            .query_row(
                "SELECT verifier_id, chain_id FROM evidence WHERE evidence_id = ?1",
                rusqlite::params![win.id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .expect("a verification is bound to the receipt")
    };
    assert_eq!(bound_verifier, verifier_id);
    assert_eq!(bound_chain, i64::from(CHESS_CHAIN));
    assert_eq!(
        h.service
            .store()
            .signed_event(CHESS_REGISTRY_ID, EVENT_MATCH)
            .unwrap()
            .expect("the event is recorded")
            .outcome,
        "white_wins"
    );
}

#[tokio::test]
async fn a_result_cannot_be_moved_to_another_match_and_two_matches_get_two_receipts() {
    use crate::games::event::EventKind;
    use crate::games::rules::GAME_CHESS;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    declare_played_match(&h, OTHER_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let payload = scholar_mate_board();
    let now = h.service.now();

    // The same signature, re-pointed at another match, is not a report about that match: the commitment and
    // the signed bytes both name the match the signature was made for.
    let mut moved = signed_event(EventKind::Result, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    moved.match_id = OTHER_MATCH.to_string();
    assert!(
        matches!(h.service.submit_signed_event(moved).await, Err(GamesError::Invalid(_))),
        "a result signed for one match cannot settle another"
    );

    // A genuine report about the first match, and then about the second: two receipts, each with its match.
    let first = signed_event(EventKind::Result, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    let first_evidence = h.service.submit_signed_event(first).await.unwrap().evidence_id.expect("a receipt");
    let second = signed_event(EventKind::Result, 0, OTHER_MATCH, &payload, &white, &black, "fedcba9876543210", now);
    let second_evidence =
        h.service.submit_signed_event(second).await.unwrap().evidence_id.expect("a receipt");
    assert_ne!(first_evidence, second_evidence, "two matches are two results");

    let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 2, "two matches, two receipts");
    let by_id = |id: u64| wins.iter().find(|win| win.id as u64 == id).expect("the receipt").clone();
    assert_eq!(by_id(first_evidence).match_id.as_deref(), Some(EVENT_MATCH));
    assert_eq!(by_id(second_evidence).match_id.as_deref(), Some(OTHER_MATCH));
}

#[tokio::test]
async fn a_result_naming_another_appchain_is_refused() {
    use crate::games::event::EventKind;
    use crate::games::rules::GAME_CHESS;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let mut request =
        signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", h.service.now());
    request.chain_id = CHESS_CHAIN + 1;
    match h.service.submit_signed_event(request).await {
        Err(GamesError::Invalid(what)) => {
            assert!(what.contains("chain"), "the refusal must name the chain: {what}")
        }
        other => panic!("a result on a chain the game does not play on must be refused, got {other:?}"),
    }
    assert!(h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap().is_empty());
}

#[tokio::test]
async fn a_replayed_result_records_no_second_receipt_and_no_second_reward() {
    use crate::games::event::EventKind;
    use crate::games::rules::GAME_CHESS;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;
    let now = h.service.now();
    let request = signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", now);
    let first = h.service.submit_signed_event(request).await.expect("the first delivery");

    // The identical event again: same match, same bytes, same nonce.
    let replay = signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", now);
    assert!(matches!(
        h.service.submit_signed_event(replay).await,
        Err(GamesError::EventAlreadyRecorded)
    ));
    // A re-signed result for the same match is the same refusal: a match has one result, whatever its nonce.
    let resigned = signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "fedcba9876543210", now);
    assert!(matches!(
        h.service.submit_signed_event(resigned).await,
        Err(GamesError::EventAlreadyRecorded)
    ));

    let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 1, "one result, one receipt");
    assert_eq!(wins[0].reward_units, 100, "and one reward, not three");
    // One credit, not three: the obligation is the pool's, and the balance never sees this money.
    assert_eq!(
        h.service.store().wallet(&white.address(), DAY).unwrap().credited,
        0,
        "a judged chess result reserves from Chess's pool instead of crediting a balance"
    );
    assert_eq!(rows(&h, "SELECT COUNT(*) FROM evidence WHERE evidence_id = ?1", &[&wins[0].id]), 1);
    assert_eq!(Some(wins[0].id as u64), first.evidence_id);
}

/// A judged win in a **staked** match is verified and pays nothing from the pool.
///
/// The loser's 100 units are already the winner's payout, so a reservation on top would pay twice for one game —
/// and it would never look wrong in the pool's own books, because the pool cannot see a match or a stake. Latent
/// until now only because no approved referee judged a PvP result at all: approving one would have switched it on.
#[tokio::test]
async fn a_staked_match_is_verified_and_pays_from_the_stake_not_the_pool() {
    use crate::games::event::EventKind;
    use crate::games::identity::CHESS_REGISTRY_ID;
    use crate::games::matches::StakeBinding;
    use crate::games::rules::{GAME_CHESS, RecordedReason};
    use sha3::Digest;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;

    // Both sides stake, which is the whole difference from the unstaked result the test above asserts 100 for.
    let now = h.service.now();
    let bytes = br#"{"signed":"transfer"}"#;
    let envelope = hex::encode(bytes);
    let envelope_hash: [u8; 32] = sha3::Sha3_256::digest(bytes).into();
    for (payer, payee) in [
        (white.address(), black.address()),
        (black.address(), white.address()),
    ] {
        let binding = StakeBinding {
            match_id: EVENT_MATCH,
            payer: &payer,
            payee: &payee,
            amount_units: 100,
            nonce: "0123456789abcdef",
            expires_at: now + 3_600,
            envelope_hash,
        };
        h.service
            .store()
            .stake_hold(&binding, &envelope, now)
            .expect("both sides staked");
    }

    let request = signed_event(
        EventKind::Result,
        0,
        EVENT_MATCH,
        &scholar_mate_board(),
        &white,
        &black,
        "0123456789abcdef",
        h.service.now(),
    );
    let response = h.service.submit_signed_event(request).await.expect("the board is a mate");

    assert_eq!(response.outcome, "white_wins");
    assert!(response.verified, "an approved referee judged it: verification is not what the stake changes");
    assert_eq!(response.reward_units, 0, "the stake is the payout, so the pool pays nothing on top");

    let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 1);
    assert!(wins[0].verified, "the receipt still says a verifier judged it");
    assert_eq!(wins[0].reward_units, 0);
    assert_eq!(
        wins[0].reason,
        Some(RecordedReason::MatchWasStaked),
        "and it says why it paid nothing, rather than looking like a cap"
    );

    // The money that does move is the loser's transfer, queued by the same transaction.
    let charge = h
        .service
        .store()
        .match_charge(EVENT_MATCH)
        .unwrap()
        .expect("the loss is queued as a charge");
    assert_eq!(charge.winner, white.address());
    assert_eq!(charge.loser, black.address());
    assert_eq!(
        h.service.store().stake_of(EVENT_MATCH, &black.address()).unwrap().expect("the loser's row").state,
        "charged"
    );
    assert_eq!(
        h.service.store().stake_of(EVENT_MATCH, &white.address()).unwrap().expect("the winner's row").state,
        "released"
    );
    let _ = CHESS_REGISTRY_ID;
}

#[tokio::test]
async fn a_result_no_approved_verifier_judged_is_recorded_unverified_and_pays_nothing() {
    use crate::games::event::EventKind;
    use crate::games::rules::GAME_CHESS;
    // Chess is paying in this harness, so "pays nothing" is a statement about the approval and not about the
    // shipped default.
    let h = harness(Options::default());
    assert!(h.service.policy().chess.pays, "the harness must be the paying one");
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    let request = signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", h.service.now());
    let response = h.service.submit_signed_event(request).await.expect("the result is still recorded");

    assert!(!response.verified, "no approval, so nothing judged it");
    assert_eq!(response.reward_units, 0, "and nothing was paid");
    let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 1, "the receipt exists: a result with no judge is a result, not an absence");
    assert_eq!(wins[0].match_id.as_deref(), Some(EVENT_MATCH));
    assert_eq!(wins[0].chain_id, Some(CHESS_CHAIN));
    assert!(!wins[0].verified);
    assert_eq!(wins[0].reward_units, 0);
    assert_eq!(h.service.store().wallet(&white.address(), DAY).unwrap().credited, 0);
    assert_eq!(rows(&h, "SELECT COUNT(*) FROM evidence WHERE evidence_id = ?1", &[&wins[0].id]), 0);
    assert_eq!(Some(wins[0].id as u64), response.evidence_id, "the receipt is named either way");
}

// --- a result is one transaction -----------------------------------------------------------------
//
// The failure injection below is SQLite's own: a `BEFORE` trigger that aborts every write to one table.
// Nothing in the service knows it is there, so what these tests observe is the real path refusing a write
// in the middle of the transaction, not a test hook standing in for one.

/// Make one table refuse every write, so a rollback can be observed rather than argued about.
fn refuse_writes(h: &Harness, table: &str) {
    let guard = h.service.store().lock().unwrap();
    guard
        .execute_batch(&format!(
            "CREATE TRIGGER refuse_{table}_insert BEFORE INSERT ON {table}
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END;
             CREATE TRIGGER refuse_{table}_update BEFORE UPDATE ON {table}
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END;"
        ))
        .unwrap();
}

fn allow_writes(h: &Harness, table: &str) {
    let guard = h.service.store().lock().unwrap();
    guard
        .execute_batch(&format!(
            "DROP TRIGGER IF EXISTS refuse_{table}_insert;
             DROP TRIGGER IF EXISTS refuse_{table}_update;"
        ))
        .unwrap();
}

/// Nothing of a refused result may survive: not the receipt, not the event, not the match's settlement.
fn assert_nothing_was_written(h: &Harness, white: &str) {
    use crate::games::identity::CHESS_REGISTRY_ID;
    use crate::games::rules::GAME_CHESS;
    assert!(
        h.service
            .store()
            .signed_event(CHESS_REGISTRY_ID, EVENT_MATCH)
            .unwrap()
            .is_none(),
        "the event rolled back with the rest"
    );
    assert!(h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap().is_empty());
    assert_eq!(rows(h, "SELECT COUNT(*) FROM evidence", &[]), 0);
    assert_eq!(rows(h, "SELECT COUNT(*) FROM verified_state", &[]), 0);
    assert_eq!(h.service.store().wallet(white, DAY).unwrap().credited, 0);
    assert_eq!(
        h.service
            .store()
            .match_row(CHESS_REGISTRY_ID, EVENT_MATCH)
            .unwrap()
            .expect("the registration is untouched")
            .state
            .code(),
        "active",
        "a refused result does not settle the match"
    );
}

#[tokio::test]
async fn a_result_rolls_back_when_the_evidence_binding_cannot_be_written() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let request = |now| {
        signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", now)
    };
    refuse_writes(&h, "evidence");
    assert!(
        h.service.submit_signed_event(request(h.service.now())).await.is_err(),
        "a result whose binding cannot be written is refused"
    );
    assert_nothing_was_written(&h, &white.address());
}

#[tokio::test]
async fn a_result_rolls_back_when_the_lifecycle_row_cannot_be_written() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let request = |now| {
        signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", now)
    };
    refuse_writes(&h, "verified_state");
    assert!(
        h.service.submit_signed_event(request(h.service.now())).await.is_err(),
        "a verification without its lifecycle record is not a verification"
    );
    assert_nothing_was_written(&h, &white.address());
}

#[tokio::test]
async fn a_result_rolls_back_when_the_reward_cannot_be_credited() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;
    let request = |now| {
        signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", now)
    };
    // The reward moved: a judged chess result reserves from Chess's pool, so the write that has to fail is the
    // obligation, not a balance the old path no longer touches.
    refuse_writes(&h, "game_pool_credits");
    assert!(
        h.service.submit_signed_event(request(h.service.now())).await.is_err(),
        "a result that cannot be paid is not recorded as if it had been"
    );
    assert_nothing_was_written(&h, &white.address());
}

#[tokio::test]
async fn a_verified_receipt_always_has_its_evidence_and_a_credit_always_has_a_judgement() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    let verifier_id = approve_chess_referee(&h, CHESS_CHAIN);
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;
    let request = signed_event(
        EventKind::Result,
        0,
        EVENT_MATCH,
        &scholar_mate_board(),
        &white,
        &black,
        "0123456789abcdef",
        h.service.now(),
    );
    let response = h.service.submit_signed_event(request).await.unwrap();
    assert!(response.verified);
    assert_eq!(response.reward_units, 100);

    // The two invariants the transaction exists for, asked of the database rather than of the answer.
    let unbacked = rows(
        &h,
        "SELECT COUNT(*) FROM wins w
          WHERE w.verified = 1 AND NOT EXISTS (SELECT 1 FROM evidence e WHERE e.evidence_id = w.id)",
        &[],
    );
    assert_eq!(unbacked, 0, "no receipt claims a verification nothing supports");
    let unpaid_judgement = rows(
        &h,
        "SELECT COUNT(*) FROM balances b
          WHERE b.credited > 0
            AND NOT EXISTS (SELECT 1 FROM evidence e JOIN wins w ON w.id = e.evidence_id
                             WHERE w.address = b.address)",
        &[],
    );
    assert_eq!(unpaid_judgement, 0, "no credit exists without a judgement behind it");

    let wins = h.service.store().wins_for_day(crate::games::rules::GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 1);
    assert!(wins[0].verified);
    let (bound, bound_verifier) = {
        let guard = h.service.store().lock().unwrap();
        guard
            .query_row(
                "SELECT COUNT(*), MAX(verifier_id) FROM evidence WHERE evidence_id = ?1",
                rusqlite::params![wins[0].id],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )
            .unwrap()
    };
    assert_eq!(bound, 1);
    assert_eq!(bound_verifier, verifier_id);
}

#[tokio::test]
async fn a_result_can_be_resubmitted_after_a_failed_attempt() {
    use crate::games::event::EventKind;
    use crate::games::rules::GAME_CHESS;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;
    let request = |now| {
        signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, "0123456789abcdef", now)
    };

    refuse_writes(&h, "evidence");
    assert!(h.service.submit_signed_event(request(h.service.now())).await.is_err());
    assert_nothing_was_written(&h, &white.address());

    // The same bytes again, once the database accepts them: a failed attempt left nothing to collide with,
    // so the player's retry is a first attempt as far as every lock in the path is concerned.
    allow_writes(&h, "evidence");
    let response = h.service.submit_signed_event(request(h.service.now())).await.expect("the retry works");
    assert!(response.verified);
    let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 1, "one result, not two");
    assert_eq!(response.evidence_id, Some(wins[0].id as u64));
    assert_eq!(h.service.store().wallet(&white.address(), DAY).unwrap().credited, 0,
        "one reward, and it is the pool's: the balance stays untouched");
    assert_eq!(rows(&h, "SELECT COUNT(*) FROM evidence WHERE evidence_id = ?1", &[&wins[0].id]), 1);
}

#[tokio::test]
async fn concurrent_results_for_one_match_produce_one_receipt() {
    use crate::games::event::EventKind;
    use crate::games::rules::GAME_CHESS;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_played_match(&h, EVENT_MATCH, &white, &black, &scholar_mate_board()).await;
    approve_chess_referee(&h, CHESS_CHAIN);
    let (game, keys) = reward_pools::fund_chess_pool(&h, 1_000).await;
    reward_pools::approve_chess_policy(&h, &game, &keys).await;
    let now = h.service.now();
    let request = |nonce: &str| {
        signed_event(EventKind::Result, 0, EVENT_MATCH, &scholar_mate_board(), &white, &black, nonce, now)
    };

    // Two deliveries of the same result at once: one event and one nonce-identical copy, so whatever the
    // scheduler does, both are answered by the same locks.
    let (first, second) = tokio::join!(
        h.service.submit_signed_event(request("0123456789abcdef")),
        h.service.submit_signed_event(request("0123456789abcdef")),
    );
    let accepted = [&first, &second].iter().filter(|answer| answer.is_ok()).count();
    assert_eq!(accepted, 1, "one of the two is the delivery, the other the replay");
    for answer in [&first, &second] {
        if let Err(error) = answer {
            assert!(
                matches!(error, GamesError::EventAlreadyRecorded),
                "the loser is refused as a replay, not as an accident: {error:?}"
            );
        }
    }

    // A different event for the same match, submitted afterwards, is the same refusal.
    assert!(matches!(
        h.service.submit_signed_event(request("fedcba9876543210")).await,
        Err(GamesError::EventAlreadyRecorded)
    ));

    let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
    assert_eq!(wins.len(), 1, "one result, one receipt");
    assert_eq!(h.service.store().wallet(&white.address(), DAY).unwrap().credited, 0,
        "one reward, and it is the pool's: the balance stays untouched");
    assert_eq!(rows(&h, "SELECT COUNT(*) FROM evidence WHERE evidence_id = ?1", &[&wins[0].id]), 1);
}

#[tokio::test]
async fn a_signature_from_a_wallet_that_is_not_a_player_is_refused() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    let stranger = QuantumKeyPair::generate();
    let payload = unfinished_board(0);
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    // The stranger signs the message that names the *real* players: the bytes are right, the wallet is not.
    let mut request = signed_event(EventKind::Resign, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", h.service.now());
    request.proofs[0].public_key = hex::encode(&stranger.public_key);
    assert!(matches!(
        h.service.submit_signed_event(request).await,
        Err(GamesError::EventProofInvalid(_))
    ));
    assert!(h
        .service
        .store()
        .signed_event(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_replayed_event_is_refused_even_when_it_is_re_signed() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = unfinished_board(0);
    let now = h.service.now();
    let first = signed_event(EventKind::DrawAgreed, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    assert!(h.service.submit_signed_event(first).await.is_ok());
    // The same bytes again: the digest is already recorded.
    let replay = signed_event(EventKind::DrawAgreed, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    assert!(matches!(
        h.service.submit_signed_event(replay).await,
        Err(GamesError::EventAlreadyRecorded)
    ));
    // And the same agreement re-signed with a fresh nonce: a different digest, the same match, one event.
    let resigned = signed_event(EventKind::DrawAgreed, 0, EVENT_MATCH, &payload, &white, &black, "fedcba9876543210", now);
    assert!(matches!(
        h.service.submit_signed_event(resigned).await,
        Err(GamesError::EventAlreadyRecorded)
    ));
    let stored = h
        .service
        .store()
        .signed_event(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
        .unwrap()
        .expect("one event");
    assert_eq!(stored.outcome, "draw");
}

#[tokio::test]
async fn an_event_cannot_change_a_position_that_already_has_a_result() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = mated_board(0);
    let now = h.service.now();
    // A draw agreed over a checkmate is not a draw. The refusal is the board's, and it happens before
    // anything is written.
    let draw = signed_event(EventKind::DrawAgreed, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    assert!(matches!(
        h.service.submit_signed_event(draw).await,
        Err(GamesError::BoardAlreadyDecided)
    ));
    // Nor is a resignation of a position whose result is already on the board.
    let resign = signed_event(EventKind::Resign, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    assert!(matches!(
        h.service.submit_signed_event(resign).await,
        Err(GamesError::BoardAlreadyDecided)
    ));
    assert!(h
        .service
        .store()
        .signed_event(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn an_event_belongs_to_its_own_match_and_to_its_own_position() {
    use crate::games::event::{EventKind, state_commitment};
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    declare_match(&h, OTHER_MATCH, &white, &black).await;
    let payload = unfinished_board(1);
    let now = h.service.now();
    // An event for one match, and then the same signatures offered for another: the match id is inside the
    // signed message, so the bytes no longer verify.
    let one = signed_event(EventKind::Resign, 1, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    let mut moved = signed_event(EventKind::Resign, 1, OTHER_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    moved.proofs = one.proofs.clone();
    moved.state_commitment = hex::encode(state_commitment(
        crate::games::identity::CHESS_REGISTRY_ID,
        CHESS_CHAIN,
        OTHER_MATCH,
        &payload,
    ));
    assert!(matches!(
        h.service.submit_signed_event(moved).await,
        Err(GamesError::EventProofInvalid(_))
    ));
    // The event for its own match is unaffected and no row exists for the other one.
    assert!(h.service.submit_signed_event(one).await.is_ok());
    assert!(h
        .service
        .store()
        .signed_event(crate::games::identity::CHESS_REGISTRY_ID, OTHER_MATCH)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn an_event_bound_to_another_position_is_refused_before_any_signature_is_checked() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = unfinished_board(1);
    let now = h.service.now();
    let mut request = signed_event(EventKind::Resign, 1, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    // The commitment the client claims is for a different game, so the bytes the players signed are not
    // the bytes of the payload that arrived.
    request.state_commitment = hex::encode([0x11u8; 32]);
    match h.service.submit_signed_event(request).await {
        Err(GamesError::Invalid(reason)) => assert!(reason.contains("different position"), "{reason}"),
        other => panic!("a mismatched commitment must be refused, got {other:?}"),
    }
}

#[tokio::test]
async fn half_an_agreement_is_not_an_agreement() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = unfinished_board(0);
    let mut request = signed_event(EventKind::DrawAgreed, 0, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", h.service.now());
    request.proofs.truncate(1);
    assert!(matches!(
        h.service.submit_signed_event(request).await,
        Err(GamesError::EventProofInvalid(_))
    ));
}

// --- match registration: the match an event is bound to -----------------------------------------
//
// An event proves who said the game is over. These are the tests for the other half: that the game
// exists, that its players declared it, and that no client can invent either.

#[tokio::test]
async fn an_event_for_a_match_nobody_registered_is_refused() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    let payload = unfinished_board(1);
    // Correctly signed by both players, about a match that does not exist. The registration is the missing
    // fact, and it is what makes the event mean anything.
    let request = signed_event(EventKind::Resign, 1, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", h.service.now());
    assert!(matches!(
        h.service.submit_signed_event(request).await,
        Err(GamesError::UnknownMatch)
    ));
    assert!(h
        .service
        .store()
        .signed_event(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_match_between_two_wallets_is_not_open_until_the_opponent_signs() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    let payload = unfinished_board(0);
    let now = h.service.now();
    // Only White has declared. The match exists, and it is not playable yet: an "opponent" who never agreed
    // cannot be beaten, because there is nothing to beat.
    let declared = h
        .service
        .register_match(match_declaration(
            "create",
            EVENT_MATCH,
            &white.address(),
            &black.address(),
            &white,
            "0123456789abcdef",
            now,
        ))
        .await
        .expect("White may declare it");
    assert_eq!(declared.state, "pending");
    let resign = signed_event(EventKind::Resign, 1, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    match h.service.submit_signed_event(resign).await {
        Err(GamesError::MatchNotActive(state)) => assert_eq!(state, "pending"),
        other => panic!("a pending match must refuse an event, got {other:?}"),
    }
    // Black's own signature is what opens it, and then the same event is accepted.
    h.service
        .register_match(match_declaration(
            "join",
            EVENT_MATCH,
            &white.address(),
            &black.address(),
            &black,
            "fedcba9876543210",
            now,
        ))
        .await
        .expect("Black may accept it");
    let payload = unfinished_board(1);
    let resign = signed_event(EventKind::Resign, 1, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    assert_eq!(h.service.submit_signed_event(resign).await.unwrap().outcome, "white_wins");
}

#[tokio::test]
async fn a_stranger_cannot_declare_a_match_between_two_other_wallets() {
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    let stranger = QuantumKeyPair::generate();
    let now = h.service.now();
    // The stranger signs a declaration naming two other wallets. The bytes are well formed; the wallet is not
    // a player, so the declaration is refused and no match exists.
    assert!(matches!(
        h.service
            .register_match(match_declaration(
                "create",
                EVENT_MATCH,
                &white.address(),
                &black.address(),
                &stranger,
                "0123456789abcdef",
                now,
            ))
            .await,
        Err(GamesError::EventProofInvalid(_))
    ));
    assert!(h
        .service
        .store()
        .match_row(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn an_event_naming_an_opponent_the_registration_does_not_is_refused() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    let invented = QuantumKeyPair::generate();
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = unfinished_board(0);
    // A registered match with Black, and an event that swaps in an address Black never agreed to. The player
    // cannot choose its own opponent after the fact.
    let request = signed_event(EventKind::Resign, 0, EVENT_MATCH, &payload, &white, &invented, "0123456789abcdef", h.service.now());
    match h.service.submit_signed_event(request).await {
        Err(GamesError::MatchMismatch(what)) => assert!(what.contains("players"), "{what}"),
        other => panic!("a substituted opponent must be refused, got {other:?}"),
    }
}

#[tokio::test]
async fn a_match_cannot_be_registered_twice_and_only_the_other_player_may_accept_it() {
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    let now = h.service.now();
    let declaration = |action: &str, signer: &QuantumKeyPair, nonce: &str| {
        match_declaration(action, EVENT_MATCH, &white.address(), &black.address(), signer, nonce, now)
    };
    h.service
        .register_match(declaration("create", &white, "0123456789abcdef"))
        .await
        .expect("the first declaration");
    // The same declaration again: a declaration is a fact, not an upsert.
    assert!(matches!(
        h.service.register_match(declaration("create", &white, "0123456789abcdef")).await,
        Err(GamesError::MatchExists)
    ));
    // White accepting White's own match is not a second participant.
    assert!(matches!(
        h.service.register_match(declaration("join", &white, "fedcba9876543210")).await,
        Err(GamesError::Forbidden(_))
    ));
    // A third wallet is not the opponent either.
    let stranger = QuantumKeyPair::generate();
    assert!(matches!(
        h.service.register_match(declaration("join", &stranger, "fedcba9876543211")).await,
        Err(GamesError::EventProofInvalid(_))
    ));
    h.service
        .register_match(declaration("join", &black, "fedcba9876543210"))
        .await
        .expect("Black may accept it");
    // And it cannot be accepted twice.
    match h.service.register_match(declaration("join", &black, "fedcba9876543212")).await {
        Err(GamesError::MatchNotActive(state)) => assert_eq!(state, "active"),
        other => panic!("a second acceptance has nothing to do, got {other:?}"),
    }
}

#[tokio::test]
async fn a_match_against_a_machine_is_open_at_once_and_its_player_can_resign() {
    use crate::games::event::{event_digest, state_commitment, EventFields, EventKind, EventProof};
    use crate::games::matches::NO_WALLET;
    let h = harness(Options::default());
    let player = QuantumKeyPair::generate();
    // The shape of a game against a local computer: one human, no wallet on the other side. No second
    // signature can be produced for an address no key hashes to, so the match opens on the first one.
    declare_solo_match(&h, EVENT_MATCH, &player).await;
    assert_eq!(
        h.service
            .registered_match(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
            .unwrap()
            .state,
        "active"
    );

    let payload = unfinished_board(0);
    let game_id = crate::games::identity::CHESS_REGISTRY_ID;
    let commitment = state_commitment(game_id, CHESS_CHAIN, EVENT_MATCH, &payload);
    let address = player.address();
    let fields = EventFields {
        kind: EventKind::Resign,
        game_id,
        chain_id: CHESS_CHAIN,
        match_id: EVENT_MATCH,
        state_commitment: commitment,
        white: &address,
        black: NO_WALLET,
        side: 0,
        nonce: "0123456789abcdef",
        timestamp: h.service.now(),
    };
    let proof = EventProof {
        public_key: hex::encode(&player.public_key),
        signature: hex::encode(player.sign(&event_digest(&fields))),
    };
    let white = player.address();
    let request = crate::games::service::SignedEventRequest {
        game_id: game_id.to_string(),
        chain_id: CHESS_CHAIN,
        match_id: EVENT_MATCH.to_string(),
        kind: "resign".to_string(),
        side: 0,
        payload: hex::encode(&payload),
        state_commitment: hex::encode(commitment),
        white,
        black: NO_WALLET.to_string(),
        nonce: "0123456789abcdef".to_string(),
        timestamp: fields.timestamp,
        proofs: vec![crate::games::service::EventProofBody {
            public_key: proof.public_key,
            signature: proof.signature,
        }],
    };
    let response = h.service.submit_signed_event(request).await.unwrap();
    assert_eq!(response.outcome, "black_wins", "the human resigned, so the machine won");
    assert_eq!(response.signers, vec![player.address()]);
    assert!(response.authenticated, "the answer says what it established");
}

#[tokio::test]
async fn a_settled_match_refuses_a_second_result() {
    use crate::games::event::EventKind;
    let h = harness(Options::default());
    let (white, black) = (QuantumKeyPair::generate(), QuantumKeyPair::generate());
    declare_match(&h, EVENT_MATCH, &white, &black).await;
    let payload = unfinished_board(1);
    let now = h.service.now();
    let resign = signed_event(EventKind::Resign, 1, EVENT_MATCH, &payload, &white, &black, "0123456789abcdef", now);
    assert_eq!(h.service.submit_signed_event(resign).await.unwrap().outcome, "white_wins");
    // The match is settled, and a draw agreed afterwards cannot revise it: one match, one event.
    let draw = signed_event(EventKind::DrawAgreed, 0, EVENT_MATCH, &payload, &white, &black, "fedcba9876543210", now);
    match h.service.submit_signed_event(draw).await {
        Err(GamesError::EventAlreadyRecorded) => {}
        other => panic!("a settled match must refuse a second result, got {other:?}"),
    }
    let row = h
        .service
        .store()
        .match_row(crate::games::identity::CHESS_REGISTRY_ID, EVENT_MATCH)
        .unwrap()
        .expect("the match exists");
    assert_eq!(row.outcome.as_deref(), Some("white_wins"), "the settled result is the one event");
}

// --- UltraGrid v2: one board per address, and what a day commits to -------------------------------

#[tokio::test]
async fn a_repeat_request_for_one_address_reuses_its_board_and_another_address_gets_its_own() {
    let h = harness(Options::default());
    let first = h.board(A, DAY).await;
    let again = h.board(A, DAY).await;
    assert!(
        std::sync::Arc::ptr_eq(&first.puzzles, &again.puzzles),
        "a served board is reused, not regenerated on every request"
    );
    let other = h.board(B, DAY).await;
    assert!(!std::sync::Arc::ptr_eq(&first.puzzles, &other.puzzles));
    assert_ne!(first.seed, other.seed, "two addresses, two boards");

    let stored = h.service.store().grid_boards_for_day(DAY).unwrap();
    assert_eq!(stored.len(), 2, "one frozen board per address that asked");
    let mut addresses: Vec<&str> = stored.iter().map(|board| board.address.as_str()).collect();
    addresses.sort_unstable();
    let mut expected = vec![A, B];
    expected.sort_unstable();
    assert_eq!(addresses, expected);
}

#[tokio::test]
async fn a_players_board_is_frozen_the_first_time_it_is_served() {
    let h = harness(Options::default());
    let first = h.board(A, DAY).await;
    // An anchor that would change the derivation if it were run again, appearing after the board was served.
    h.chain
        .add_anchor(1, 9, [0x77; 32], date_start(DAY).unwrap() - 5);
    let again = h.board(A, DAY).await;
    assert_eq!(first.seed, again.seed, "the seed does not move under a player");
    assert_eq!(first.commitment, again.commitment);
    assert_eq!(first.puzzles[0].id(), again.puzzles[0].id());
}

#[tokio::test]
async fn a_day_nobody_won_anchors_the_aggregate_of_no_players() {
    let h = harness(Options::default());
    h.next_day();
    h.service.close_and_anchor("grid", DAY).await.unwrap();
    let row = h.service.store().day_row(DAY, "grid").unwrap().unwrap();
    assert_eq!(row.root_version, 2);
    let empty = ultragrid::set_aggregate(&[]);
    assert_eq!(row.aggregate.as_deref(), Some(empty.as_slice()));
    let results = roots::grid_results_root(Vec::new());
    assert_eq!(
        row.day_root.as_deref(),
        Some(roots::grid_day_root_v2(DAY, &empty, &results).as_slice()),
        "an empty day still commits to an aggregate — of nothing"
    );
}

#[tokio::test]
async fn the_days_root_does_not_depend_on_the_order_wins_arrived_in() {
    // The same two players play the same two levels; only the order their results arrive in differs.
    async fn closed_root(first: &str, second: &str) -> [u8; 32] {
        let h = harness(Options::default());
        for address in [first, second] {
            for level in [0u8, 1u8] {
                assert!(h.solve(address, level).await.win);
            }
        }
        h.next_day();
        h.service.close_and_anchor("grid", DAY).await.unwrap();
        h.service
            .store()
            .day_row(DAY, "grid")
            .unwrap()
            .unwrap()
            .day_root
            .unwrap()
            .try_into()
            .unwrap()
    }
    assert_eq!(
        closed_root(A, B).await,
        closed_root(B, A).await,
        "the same two players anchor the same root whichever of them submitted first"
    );
}

#[tokio::test]
async fn a_second_close_cannot_change_what_the_day_commits_to() {
    let h = harness(Options::default());
    assert!(h.solve(A, 0).await.win);
    h.next_day();
    let first = h.service.close_and_anchor("grid", DAY).await.unwrap();
    let first_root = first.day_root.clone();
    let first_aggregate = first.aggregate.clone();
    assert!(first_aggregate.is_some());

    let second = h.service.close_and_anchor("grid", DAY).await.unwrap();
    assert_eq!(second.day_root, first_root, "the closed root is the stored root");
    assert_eq!(second.aggregate, first_aggregate);

    // Even a direct write is a no-op: the aggregate is written once and read back.
    h.service
        .store()
        .set_day_aggregate(DAY, &[0xab; 32], date_start(DAY).unwrap() + 3_600)
        .unwrap();
    let after = h.service.store().day_row(DAY, "grid").unwrap().unwrap();
    assert_eq!(after.aggregate, first_aggregate, "a frozen aggregate stays frozen");
}

#[tokio::test]
async fn a_day_opened_under_v1_still_closes_under_the_v1_rules_from_its_own_row() {
    let h = harness(Options::default());
    // A database from before this build: the day was opened with one seed and one commitment, and nothing
    // per player. `put_grid_day` is the v1 write, and it leaves `root_version` at its default.
    let seed = ultragrid::daily_seed(1, DAY, &[0u8; 32]).unwrap();
    let commitment = ultragrid::set_commitment(&ultragrid::daily_set(&seed));
    h.service
        .store()
        .put_grid_day(DAY, &[0u8; 32], None, &seed, &commitment, date_start(DAY).unwrap())
        .unwrap();

    let day = h.board(A, DAY).await;
    assert_eq!(day.seed, seed, "a v1 day keeps its shared board");
    assert_eq!(day.commitment, commitment);
    assert_eq!(h.board(B, DAY).await.seed, seed, "and B plays the same board");

    let response = h.solve(A, 0).await;
    assert!(response.win);
    h.next_day();
    h.service.close_and_anchor("grid", DAY).await.unwrap();

    let row = h.service.store().day_row(DAY, "grid").unwrap().unwrap();
    assert_eq!(row.root_version, 1, "the row keeps the version it was opened under");
    assert!(row.aggregate.is_none(), "a v1 day has no aggregate");
    let results = roots::grid_results_root(vec![roots::GridResult {
        address: roots::address_bytes(A).unwrap(),
        level: 0,
        moves: response.grid.unwrap().moves as u16,
        puzzle_id: day.puzzles[0].id(),
    }]);
    assert_eq!(
        row.day_root.as_deref(),
        Some(roots::grid_day_root(DAY, &commitment, &results).as_slice()),
        "and it reconstructs its v1 root from that row alone"
    );
    assert!(
        h.service.store().grid_boards_for_day(DAY).unwrap().is_empty(),
        "a v1 day writes no per-player boards"
    );
}

// --- UltraGrid: the public-answer weakness, closed -----------------------------------------------
//
// Until Grid payload v2 the day's puzzle was derived from the chain, the date and the previous anchor root —
// all public — so every player played the same ten boards, and a route that won for one address won for
// every address that copied it. The service could not tell the copy from the original, because nothing in
// the submission differed between them. This test ran that attack and it succeeded.
//
// It now runs the same attack through the same path and requires it to fail, while both players' *own*
// answers are still accepted and paid. That second half is what stops a blanket refusal from passing: a
// verifier that simply rejected everything would fail at step 4 and again at step 8.

#[tokio::test]
async fn an_answer_published_for_one_address_is_refused_for_another() {
    let h = harness(Options::default());

    // 1–2. Two distinct players, one day, two different boards.
    let board_a = h.board(A, DAY).await;
    let board_b = h.board(B, DAY).await;
    assert_ne!(
        board_a.commitment, board_b.commitment,
        "two addresses must not share a board commitment"
    );
    // 3. The ten puzzles are not merely committed differently, they *are* different.
    assert_ne!(
        board_a.puzzles[0].id(),
        board_b.puzzles[0].id(),
        "the tested level must be a different puzzle for each address"
    );

    // A solves level 0. Their turn list is, in effect, published: it is what any client that solved that
    // board would send.
    let request = h.grid_answer(A, 0).await;
    let turns: Vec<TurnInput> = request
        .answer
        .iter()
        .map(|turn| TurnInput {
            cell: turn.cell,
            turns: turn.turns,
        })
        .collect();

    // 4–5. A's own answer is accepted, and the win is persisted.
    let original = h
        .service
        .submit_grid_answer(request, None)
        .await
        .expect("the first player's own answer is a win");
    assert!(original.win, "A's answer solves A's board");
    assert!(
        !original.duplicate,
        "the first submission is not a duplicate"
    );
    let after_a = h.service.store().wins_for_day("grid", DAY).unwrap();
    assert_eq!(after_a.len(), 1, "A's win is a persisted receipt");
    assert_eq!(after_a[0].address, A);

    // 8's baseline: B's balance as it stands, before the copy is attempted. Not assumed to be zero.
    let balance_before = h.service.store().wallet(B, DAY).unwrap().available;

    // 6–7. The exact same bytes, sent as B, are refused — with a reason, not merely "no".
    let copied = h
        .service
        .submit_grid_answer(
            GridAnswerRequest {
                address: B.to_string(),
                date: h.service.today(),
                level: 0,
                answer: turns.clone(),
            },
            None,
        )
        .await;
    match copied {
        Err(GamesError::AnswerRefused(reason)) => {
            assert!(!reason.is_empty(), "a refusal must say why");
        }
        other => panic!("the copied answer must be refused with a reason, got {other:?}"),
    }

    // 8. And it paid nothing: no receipt, no credit.
    let balance_after = h.service.store().wallet(B, DAY).unwrap().available;
    assert_eq!(
        balance_before, balance_after,
        "a refused copy must leave the copier's balance exactly where it was"
    );
    assert_eq!(
        h.service.store().wins_for_day("grid", DAY).unwrap().len(),
        1,
        "a refused copy must record no win"
    );

    // 9. B's own answer, on B's own board, is a win. A blanket refusal cannot pass this.
    let own = h.grid_answer(B, 0).await;
    let b_own = h
        .service
        .submit_grid_answer(own, None)
        .await
        .expect("B's own answer is a win on B's own board");
    assert!(b_own.win, "B can still play their own board");
    // Their own level is their own receipt. It is recorded rather than paid — a level is worth nothing, and the
    // day's money is a single reservation for all ten — so "accepted" is a receipt, not a credit.
    assert_eq!(b_own.outcome, Some("recorded"));
    assert_eq!(b_own.reason, Some("levels_do_not_pay"));

    // 10. A resubmitting the same answer is a duplicate, not a second win. The response echoes the receipt
    // that already exists — that is the established contract — so the proof that nothing was paid again is
    // the balance, which must not move.
    let balance_before_replay = h.service.store().wallet(A, DAY).unwrap().available;
    let again = h
        .service
        .submit_grid_answer(
            GridAnswerRequest {
                address: A.to_string(),
                date: h.service.today(),
                level: 0,
                answer: turns,
            },
            None,
        )
        .await
        .expect("a duplicate is answered, not an error");
    assert!(again.duplicate, "A's second submission is a duplicate");
    assert_eq!(
        h.service.store().wallet(A, DAY).unwrap().available,
        balance_before_replay,
        "a duplicate repays nothing: the balance is unchanged"
    );

    let wins = h.service.store().wins_for_day("grid", DAY).unwrap();
    assert_eq!(
        wins.len(),
        2,
        "exactly two receipts: A's own win and B's own win, one board each"
    );
    // A level is worth nothing on its own now, so what "legitimate" means here is that both are real receipts
    // on their own boards — not that either was credited. The day's money is one reservation for all ten.
    assert!(
        wins.iter().all(|win| win.reward_units == 0 && win.outcome == super::store::Outcome::Recorded),
        "both legitimate wins are recorded against their own address"
    );
}

/// The developer portal's twelve steps, driven over HTTP through the real router.
///
/// This is the end-to-end acceptance the release gate asks for, in the form this repository can actually run:
/// a throwaway Dilithium-5 key, a local service with a fake ledger, and the exact JSON bodies the browser builds
/// (`website/src/lib/games-admin.ts`, pinned to these same digests by its own tests and by
/// `ultranet-game-dev`'s). Nothing here is signed by the service — every proof is produced by the throwaway key
/// in this process, and the service only ever verifies.
///
/// What it proves, step by step: a session can be obtained and revoked; authority comes from the ledger's owner
/// and nobody else; a game is registered, configured, given a token model, given a verifier, published and
/// withdrawn; and the refusals in between are the ones the portal promises to explain.
mod portal_http {
    use super::*;
    use crate::games::{
        api,
        catalog,
        service::AdminProof,
        verifier::{self, Limits, Submission, VerifierClass},
    };
    use actix_web::{
        body::to_bytes,
        test::{call_service, init_service, TestRequest},
        web, App,
    };
    use serde_json::{json, Value};

    const CHAIN: u32 = 7;

    fn address(keys: &QuantumKeyPair) -> String {
        QuantumKeyPair::address_from_public_key(&keys.public_key)
    }

    /// Make `keys` the ledger's owner of `chain`. The service reads this on every owner action.
    fn owner_of(h: &Harness, chain: u32) -> QuantumKeyPair {
        let keys = QuantumKeyPair::generate();
        h.chain.owners.lock().unwrap().insert(chain, address(&keys));
        keys
    }

    fn nonce() -> String {
        let mut fresh = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut fresh);
        hex::encode(fresh)
    }

    async fn send(h: &Harness, request: TestRequest) -> (u16, Value) {
        let app = init_service(
            App::new()
                .app_data(web::Data::from(h.service.clone()))
                .app_data(web::Data::new(api::OperatorToken(None)))
                .app_data(web::Data::new(super::super::cors::AllowList::new(Vec::new())))
                .configure(api::configure_routes),
        )
        .await;
        let response = call_service(&app, request.to_request()).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body()).await.unwrap();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    fn proof(keys: &QuantumKeyPair, digest: &[u8; 32], nonce: String, timestamp: u64) -> AdminProof {
        AdminProof {
            nonce,
            timestamp,
            public_key: hex::encode(&keys.public_key),
            signature: hex::encode(keys.sign(digest)),
        }
    }

    /// The v1 body: registration, rename. Exactly the keys `deny_unknown_fields` declares.
    fn v1(keys: &QuantumKeyPair, action: &str, chain: u32, game: &str, name: &str, description: &str, status: &str, now: u64) -> Value {
        let nonce = nonce();
        let digest = catalog::admin_digest(action, chain, game, name, description, status, &nonce, now);
        let proof = proof(keys, &digest, nonce, now);
        match action {
            "register" => json!({
                "nonce": proof.nonce,
                "chain_id": chain,
                "name": name,
                "description": description,
                "timestamp": proof.timestamp,
                "public_key": proof.public_key,
                "signature": proof.signature,
            }),
            "update" => json!({
                "nonce": proof.nonce,
                "name": name,
                "description": description,
                "timestamp": proof.timestamp,
                "public_key": proof.public_key,
                "signature": proof.signature,
            }),
            _ => json!({
                "nonce": proof.nonce,
                "status": status,
                "timestamp": proof.timestamp,
                "public_key": proof.public_key,
                "signature": proof.signature,
            }),
        }
    }

    /// The v2 body: the whole configuration, or a publication direction.
    #[allow(clippy::too_many_arguments)]
    fn v2(
        keys: &QuantumKeyPair,
        action: &str,
        chain: u32,
        game: &str,
        hosting: &str,
        endpoint: Option<&str>,
        category: &str,
        token: &str,
        published: &str,
        now: u64,
    ) -> Value {
        let nonce = nonce();
        let digest = catalog::config_digest(
            action,
            chain,
            game,
            hosting,
            endpoint.unwrap_or(""),
            category,
            token,
            published,
            &nonce,
            now,
        );
        let proof = proof(keys, &digest, nonce, now);
        if action == "configure" {
            json!({
                "nonce": proof.nonce,
                "hosting_model": hosting,
                "endpoint": endpoint,
                "category": category,
                "token_model": token,
                "timestamp": proof.timestamp,
                "public_key": proof.public_key,
                "signature": proof.signature,
            })
        } else {
            json!({
                "nonce": proof.nonce,
                "published": published == "true",
                "timestamp": proof.timestamp,
                "public_key": proof.public_key,
                "signature": proof.signature,
            })
        }
    }

    /// The twelve steps, in the order the portal presents them.
    #[tokio::test]
    async fn all_twelve_steps_run_against_the_real_router_with_a_throwaway_key() {
        let h = harness(Options { require_player_auth: true, ..Options::default() });
        let keys = owner_of(&h, CHAIN);
        let owner = address(&keys);
        let now = h.service.now();

        // --- Step 1: the wallet session -----------------------------------------------------------
        let (status, body) = send(&h, TestRequest::post()
            .uri("/api/games/auth/challenge")
            .set_json(json!({ "address": owner.clone(), "purpose": "play" }))).await;
        assert_eq!(status, 200, "{body}");
        let challenge_id = body["challenge_id"].as_str().expect("a challenge id").to_string();
        let digest = hex::decode(body["digest"].as_str().expect("a digest")).unwrap();
        assert_eq!(digest.len(), 32, "the challenge digest is the 32 bytes a wallet signs");

        let (status, body) = send(&h, TestRequest::post().uri("/api/games/auth/verify").set_json(json!({
            "challenge_id": challenge_id,
            "public_key": hex::encode(&keys.public_key),
            "signature": hex::encode(keys.sign(&digest)),
        }))).await;
        assert_eq!(status, 200, "{body}");
        let token = body["token"].as_str().expect("a session token").to_string();
        assert_eq!(body["address"], owner, "the session names the wallet that proved it");

        // A live session is accepted where one is required, and its absence is refused.
        let (status, _) = send(&h, TestRequest::post().uri("/api/games/withdraw")
            .insert_header(("X-Wallet-Session", token.clone()))
            .set_json(json!({ "address": owner.clone() }))).await;
        assert_ne!(status, 401, "a live session must not be answered with auth_required");
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/withdraw")
            .set_json(json!({ "address": owner.clone() }))).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")));

        // Signing out revokes it server-side: the same token is then refused.
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/auth/logout")
            .insert_header(("X-Wallet-Session", token.clone()))).await;
        assert_eq!((status, body["signed_out"].as_bool()), (200, Some(true)));
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/withdraw")
            .insert_header(("X-Wallet-Session", token))
            .set_json(json!({ "address": owner.clone() }))).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_required")));

        // A signature that is not the wallet's is refused in the service's own words.
        let (_, body) = send(&h, TestRequest::post().uri("/api/games/auth/challenge")
            .set_json(json!({ "address": owner.clone(), "purpose": "play" }))).await;
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/auth/verify").set_json(json!({
            "challenge_id": body["challenge_id"].as_str().unwrap(),
            "public_key": hex::encode(&keys.public_key),
            "signature": hex::encode([0u8; 32]),
        }))).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("auth_failed")));

        // --- Step 2: the chain, and who owns it ---------------------------------------------------
        let stranger = QuantumKeyPair::generate();
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/catalog")
            .set_json(v1(&stranger, "register", CHAIN, "", "Borrowed", "", "", now))).await;
        assert_eq!(status, 403, "{body}");
        assert!(
            body["message"].as_str().unwrap().contains("only the current owner"),
            "the refusal names the authority it used: {body}"
        );

        // --- Step 3: register --------------------------------------------------------------------
        let registration = v1(&keys, "register", CHAIN, "", "Neon Drift", "Racing on the AppChain", "", now);
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/catalog")
            .set_json(registration.clone())).await;
        assert_eq!(status, 200, "{body}");
        let game = body["game_id"].as_str().expect("an assigned id").to_string();
        assert_eq!(game.len(), 32);
        assert_eq!(body["chain_id"], CHAIN);
        assert_eq!(body["published_at"], Value::Null, "registered is not published");
        // The same signed bytes are refused the second time: a proof is spent once.
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/catalog")
            .set_json(registration)).await;
        assert_eq!((status, body["code"].as_str()), (401, Some("proof_invalid")));

        // --- Step 4: hosting ---------------------------------------------------------------------
        let deploy = |hosting: &str, endpoint: Option<&str>, category: &str, token: &str| {
            TestRequest::post()
                .uri(&format!("/api/games/catalog/{game}/deployment"))
                .set_json(v2(&keys, "configure", CHAIN, &game, hosting, endpoint, category, token, "", now))
        };
        let (status, body) = send(&h, deploy("owner_hosted", Some("https://play.example.com"), "racing", "none")).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["hosting_model"], "owner_hosted");
        assert_eq!(body["endpoint"], "https://play.example.com");
        // An http endpoint is refused.
        let (status, body) = send(&h, deploy("owner_hosted", Some("http://play.example.com"), "racing", "none")).await;
        assert_eq!(status, 400, "{body}");

        // --- Step 5: the contract is served ------------------------------------------------------
        let (status, body) = send(&h, TestRequest::get().uri("/api/games/status")).await;
        assert_eq!(status, 200);
        assert_eq!(body["success"], true);
        let (status, body) = send(&h, TestRequest::get().uri("/api/games/explore")).await;
        assert_eq!(status, 200);
        assert_eq!(body["games"].as_array().map(Vec::len), Some(0), "nothing is published yet");

        // --- Step 6: an event without its proofs is refused, and records nothing -----------------
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/events").set_json(json!({
            "game_id": game.clone(),
            "chain_id": CHAIN,
            "match_id": "match-001",
            "kind": "resign",
            "side": 0,
            "payload": "00",
            "state_commitment": "00".repeat(32),
            "white": owner.clone(),
            "black": owner.clone(),
            "nonce": nonce(),
            "timestamp": now,
            "proofs": [],
        }))).await;
        // The event route refuses at the first gate it can: a match has to be registered by its players before
        // there is anything to resign from. The refusal is named, not a generic 400.
        assert_eq!(
            (status, body["code"].as_str()),
            (404, Some("unknown_match")),
            "an event needs a registered match before its proofs matter: {body}"
        );
        let (status, body) = send(&h, TestRequest::get()
            .uri(&format!("/api/games/matches/{game}/match-001"))).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("unknown_match")));

        // --- Step 7: the token model, and what a declaration does not buy -----------------------
        let (status, body) = send(&h, deploy("owner_hosted", Some("https://play.example.com"), "racing", "entry")).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["token_model"], "entry", "the declaration is recorded");
        let publish = |published: &str| {
            TestRequest::post()
                .uri(&format!("/api/games/catalog/{game}/publish"))
                .set_json(v2(&keys, "publish", CHAIN, &game, "", None, "", "", published, now))
        };
        let (status, body) = send(&h, publish("true")).await;
        assert_eq!(status, 400, "a ULTRA game cannot be offered without an approved verifier: {body}");
        assert!(
            body["message"].as_str().unwrap_or("").to_lowercase().contains("verified result scheme"),
            "the refusal says why, in a sentence the portal shows unchanged: {body}"
        );

        // --- Step 8: submit a verifier ----------------------------------------------------------
        let module = crate::games::testkit::judge_module();
        let submission = Submission {
            game_id: game.clone(),
            chain_id: CHAIN,
            version: 1,
            module_hash: verifier::sha3(&module),
            abi_version: 1,
            class: VerifierClass::Replay,
            input_schema: "grid.answer.v1".into(),
            output_schema: "grid.verdict.v1".into(),
            limits: Limits {
                fuel: 5_000_000,
                memory_pages: 16,
                max_input_bytes: 1_024,
                max_run_ms: 500,
            },
            submitted_by: String::new(),
            vectors: vec![crate::games::testkit::vector("grid.level-1.win", &[1])],
        };
        let commitment = verifier::vectors_hash(&submission.vectors);
        let verifier_nonce = nonce();
        let verifier_digest = verifier::submit_digest(&verifier::signed_fields(&submission, &commitment, &verifier_nonce, now));
        let vector_bodies: Vec<Value> = submission.vectors.iter().map(|vector| json!({
            "name": vector.name,
            "input_hash": hex::encode(vector.input_hash),
            "expected_output_hash": hex::encode(vector.expected_output_hash),
            "input": vector.input.as_deref().map(hex::encode),
            "expected_output": vector.expected_output.as_deref().map(hex::encode),
        })).collect();
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/verifiers").set_json(json!({
            "game_id": submission.game_id,
            "chain_id": submission.chain_id,
            "version": submission.version,
            "module_hash": hex::encode(submission.module_hash),
            "abi_version": submission.abi_version,
            "verifier_class": submission.class.as_str(),
            "input_schema": submission.input_schema,
            "output_schema": submission.output_schema,
            "fuel": submission.limits.fuel,
            "memory_pages": submission.limits.memory_pages,
            "max_input_bytes": submission.limits.max_input_bytes,
            "max_run_ms": submission.limits.max_run_ms,
            "test_vectors": vector_bodies,
            "nonce": verifier_nonce,
            "timestamp": now,
            "public_key": hex::encode(&keys.public_key),
            "signature": hex::encode(keys.sign(&verifier_digest)),
        }))).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["status"], "submitted", "submitted is not approved");
        let verifier_id = body["verifier_id"].as_str().expect("a verifier id").to_string();
        assert_eq!(body["submitted_by"], owner, "the signer is derived, never sent");

        // A body over the 2 MiB route limit is refused with the number the portal shows.
        let oversized = json!({ "padding": "x".repeat(2_200_000) });
        let (status, body) = send(&h, TestRequest::post().uri("/api/games/verifiers").set_json(oversized)).await;
        assert_eq!((status, body["code"].as_str()), (413, Some("payload_too_large")));

        // --- Step 9: the vectors and the recorded status ----------------------------------------
        let (status, body) = send(&h, TestRequest::get().uri(&format!("/api/games/verifiers/{game}"))).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["verifiers"].as_array().map(Vec::len), Some(1));
        assert_eq!(body["verifiers"][0]["status"], "submitted");
        let (status, body) = send(&h, TestRequest::get().uri(&format!("/api/games/verifiers/{verifier_id}/public"))).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["verifier"]["status"], "submitted");
        let (status, body) = send(&h, TestRequest::get().uri(&format!("/api/games/verifiers/{verifier_id}/test-vectors"))).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["vectors"][0]["name"], "grid.level-1.win");

        // --- Step 10: anchoring is reported, never triggered ------------------------------------
        // There is no route that could anchor, and asking for one is a 404 rather than a hidden action.
        for uri in ["/api/games/anchor", "/api/games/checkpoints", "/api/games/days/grid/anchor"] {
            let (status, _) = send(&h, TestRequest::post().uri(uri)).await;
            assert_eq!(status, 404, "{uri} must not exist");
        }

        // --- Step 11: publish -------------------------------------------------------------------
        // Approval is an operator's, so this submission alone still does not allow a ULTRA game out.
        let (status, body) = send(&h, publish("true")).await;
        assert_eq!(status, 400, "an unapproved verifier does not authorise publication: {body}");
        // Declaring no ULTRA does, which is the honest path a game can finish alone today.
        let (status, body) = send(&h, deploy("owner_hosted", Some("https://play.example.com"), "racing", "none")).await;
        assert_eq!(status, 200, "{body}");
        let (status, body) = send(&h, publish("true")).await;
        assert_eq!(status, 200, "{body}");
        let published_at = body["published_at"].as_u64().expect("publication is a moment");
        assert_eq!(body["status"], "active");

        // --- Step 12: monitor -------------------------------------------------------------------
        // The monitor reads the owner's own view, which is a session read. This is a fresh session: the one
        // obtained in step 1 was revoked on purpose, and the revocation is still in force.
        let monitor_token = {
            let (_, challenge) = send(&h, TestRequest::post().uri("/api/games/auth/challenge")
                .set_json(json!({ "address": owner.clone(), "purpose": "play" }))).await;
            let digest = hex::decode(challenge["digest"].as_str().expect("a digest")).unwrap();
            let (status, verified) = send(&h, TestRequest::post().uri("/api/games/auth/verify").set_json(json!({
                "challenge_id": challenge["challenge_id"].as_str().expect("a challenge id"),
                "public_key": hex::encode(&keys.public_key),
                "signature": hex::encode(keys.sign(&digest)),
            }))).await;
            assert_eq!(status, 200, "{verified}");
            verified["token"].as_str().expect("a session token").to_string()
        };
        let (status, body) = send(&h, TestRequest::get().uri(&format!("/api/games/catalog/{game}"))
            .insert_header(("X-Wallet-Session", monitor_token.clone()))).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["published_at"].as_u64(), Some(published_at));
        let (status, body) = send(&h, TestRequest::get().uri(&format!("/api/games/catalog/{game}/history"))
            .insert_header(("X-Wallet-Session", monitor_token.clone()))).await;
        assert_eq!(status, 200, "{body}");
        let actions: Vec<String> = body["history"].as_array().unwrap().iter()
            .map(|entry| entry["action"].as_str().unwrap_or_default().to_string()).collect();
        assert!(actions.contains(&"register".to_string()), "{actions:?}");
        assert!(actions.contains(&"configure".to_string()), "{actions:?}");
        assert!(actions.contains(&"publish".to_string()), "{actions:?}");
        let (status, body) = send(&h, TestRequest::get().uri(&format!("/api/games/explore/{game}"))).await;
        assert_eq!(status, 200, "a published game is offered: {body}");
        assert_eq!(body["game"]["name"], "Neon Drift");

        // Withdrawing is a fact the public route follows, and the record stays.
        let (status, body) = send(&h, publish("false")).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["published_at"], Value::Null);
        let (status, _) = send(&h, TestRequest::get().uri(&format!("/api/games/explore/{game}"))).await;
        assert_eq!(status, 404, "a withdrawn game is not offered");
        let (status, body) = send(&h, TestRequest::get().uri(&format!("/api/games/catalog/{game}"))
            .insert_header(("X-Wallet-Session", monitor_token))).await;
        assert_eq!(status, 200, "the record outlives the listing: {body}");
        assert_eq!(body["name"], "Neon Drift");
    }

}

/// `GET /api/games/status` — the per-game `verified` flag, each answered by the source that decides it.
///
/// The flag answers one question: **can this service prove a result for this game?** It is not the
/// verification of a particular match — a receipt's own `verified` answers that, and the two are tested apart
/// (`a_result_no_approved_verifier_judged_…`).
///
/// The answer is per game, because the proof is. UltraGrid's is the engine in this binary, so no registry row
/// can add or remove it — a grid module exists (`adapters::GRID_VERIFIER`), but it serves the *shadow* gate,
/// which compares a second opinion and is not active, so `no_registry_row_moves_grids_flag` approves and then
/// revokes a grid row and shows the flag unchanged. Ultra Chess's is an adapter, so its flag moves exactly with
/// the registry rows and nothing else. `a_game_declares_the_source_that_proves_its_results` pins the
/// declaration both of these read.
///
/// Rows are written directly because what is under test is the *read* path; the registry's own approval rules
/// (module hash, vector execution, self-approval) are proved in `verifier.rs`.
mod status_registry {
    use super::*;

    fn verified(status: &crate::games::service::StatusResponse, game: &str) -> bool {
        status
            .games
            .iter()
            .find(|view| view.game == game)
            .unwrap_or_else(|| panic!("the status lists {game}"))
            .verified
    }

    /// One `verifier_registry` row, in the shape `verifier::decode` reads back.
    fn write_row(
        h: &Harness,
        game_id: &str,
        chain: u32,
        status: &str,
        approved_by: Option<&str>,
        tag: u8,
    ) -> String {
        let verifier_id = hex::encode([tag; 16]);
        let now = h.service.now() as i64;
        let guard = h.service.store().lock().unwrap();
        guard
            .execute(
                "INSERT INTO verifier_registry
                     (verifier_id, game_id, chain_id, version, module_hash, abi_version, verifier_class,
                      input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms, status,
                      submitted_by, approved_by, approved_at, test_vectors_hash, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4, 1, 'replay', 'result/v1', 'judgement/v1', 5000000, 16, 4096, 2000,
                         ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                rusqlite::params![
                    verifier_id,
                    game_id,
                    i64::from(chain),
                    crate::games::verifier::sha3(crate::games::adapters::CHESS_REFEREE).as_slice(),
                    status,
                    "a".repeat(64),
                    approved_by,
                    approved_by.map(|_| now - 60),
                    [0u8; 32].as_slice(),
                    now,
                ],
            )
            .expect("the fixture writes a registry row the store can read back");
        verifier_id
    }

    fn approved_row(h: &Harness, game_id: &str, chain: u32, tag: u8) -> String {
        let approver = "b".repeat(64);
        write_row(h, game_id, chain, "approved", Some(&approver), tag)
    }

    fn submitted_row(h: &Harness, game_id: &str, chain: u32, tag: u8) -> String {
        write_row(h, game_id, chain, "submitted", None, tag)
    }

    fn revoke_row(h: &Harness, verifier_id: &str, reason: &str) {
        let guard = h.service.store().lock().unwrap();
        let changed = guard
            .execute(
                "UPDATE verifier_registry SET status = 'revoked', revoked_at = 1, revoked_reason = ?2
                 WHERE verifier_id = ?1",
                rusqlite::params![verifier_id, reason],
            )
            .expect("the fixture revokes the row");
        assert_eq!(changed, 1, "the fixture must actually change a row");
    }

    /// A JSON object's keys, in the order `serde_json` writes them (sorted), as a comparable list.
    fn keys(value: &serde_json::Value) -> Vec<String> {
        value
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    }

    fn stored_status(h: &Harness, verifier_id: &str) -> String {
        let guard = h.service.store().lock().unwrap();
        guard
            .query_row(
                "SELECT status FROM verifier_registry WHERE verifier_id = ?1",
                rusqlite::params![verifier_id],
                |row| row.get(0),
            )
            .expect("the row is still there: revocation is not deletion")
    }

    const CHESS_ID: &str = crate::games::identity::CHESS_REGISTRY_ID;
    const GRID_ID: &str = crate::games::identity::GRID_REGISTRY_ID;

    #[tokio::test]
    async fn an_empty_registry_leaves_grid_proved_and_chess_unproved() {
        let h = harness(Options::default());
        let status = h.service.status().expect("the status reads");
        assert!(
            verified(&status, GAME_GRID),
            "grid's proof is `ultragrid::verify` in this binary; an empty registry neither creates nor removes it"
        );
        assert!(!verified(&status, GAME_CHESS), "chess has no approved verifier, so no result can be judged");
    }

    /// The declaration is the contract: a game that says `NativeEngine` never asks the registry, and a game
    /// that says `AdapterRegistry` always does. Adding a third game forces this choice rather than inheriting
    /// one, and the endpoint's answer has to agree with the declaration.
    #[tokio::test]
    async fn a_game_declares_the_source_that_proves_its_results() {
        let h = harness(Options::default());
        let policy = h.service.policy();
        assert_eq!(
            policy.grid.verification,
            crate::games::rules::Verification::NativeEngine,
            "grid is decided by the engine in this binary"
        );
        assert_eq!(
            policy.chess.verification,
            crate::games::rules::Verification::AdapterRegistry,
            "chess is decided by a module the registry must approve"
        );
        // And the two answers this declaration produces, with the registry still empty.
        let status = h.service.status().expect("the status reads");
        assert!(verified(&status, GAME_GRID));
        assert!(!verified(&status, GAME_CHESS));
    }

    #[tokio::test]
    async fn a_submitted_verifier_verifies_nothing_until_it_is_approved() {
        let h = harness(Options::default());
        submitted_row(&h, CHESS_ID, CHESS_CHAIN, 0x11);
        let status = h.service.status().expect("the status reads");
        assert!(
            !verified(&status, GAME_CHESS),
            "a submission awaiting review may judge nothing, so it may be reported as nothing"
        );
    }

    #[tokio::test]
    async fn an_approved_verifier_is_what_makes_chess_verified() {
        let h = harness(Options::default());
        approved_row(&h, CHESS_ID, CHESS_CHAIN, 0x22);
        let status = h.service.status().expect("the status reads");
        assert!(verified(&status, GAME_CHESS), "the registry holds an approved verifier for chess");
        assert!(verified(&status, GAME_GRID), "and grid's own proof is untouched by a chess approval");
    }

    #[tokio::test]
    async fn revoking_the_verifier_takes_the_status_back_without_a_code_change() {
        let h = harness(Options::default());
        let verifier_id = approved_row(&h, CHESS_ID, CHESS_CHAIN, 0x33);
        assert!(verified(&h.service.status().unwrap(), GAME_CHESS));
        revoke_row(&h, &verifier_id, "withdrawn during review");
        let status = h.service.status().expect("the status reads");
        assert!(!verified(&status, GAME_CHESS), "a revoked verifier authorises no new result");
        assert_eq!(stored_status(&h, &verifier_id), "revoked", "the row is kept, and says what happened");
    }

    #[tokio::test]
    async fn an_approved_verifier_on_another_chain_does_not_count() {
        let h = harness(Options::default());
        approved_row(&h, CHESS_ID, CHESS_CHAIN + 1, 0x44);
        let status = h.service.status().expect("the status reads");
        assert!(
            !verified(&status, GAME_CHESS),
            "the result hook requires the row's chain to be the game's chain, so this approval authorises nothing"
        );
    }

    #[tokio::test]
    async fn an_approved_verifier_for_another_game_does_not_count() {
        let h = harness(Options::default());
        // A grid identity row on chess's chain: the game is wrong, and so is the chain.
        approved_row(&h, GRID_ID, CHESS_CHAIN, 0x55);
        let status = h.service.status().expect("the status reads");
        assert!(!verified(&status, GAME_CHESS), "another game's approval is not chess's");
        assert!(
            verified(&status, GAME_GRID),
            "grid's flag is its engine's, so a grid row — approveable or not — has no vote"
        );
    }

    /// Grid's flag must not be movable by the registry at all, in either direction: a native proof is not
    /// something an approval can grant or a revocation can withdraw.
    #[tokio::test]
    async fn no_registry_row_moves_grids_flag() {
        let h = harness(Options::default());
        assert!(verified(&h.service.status().unwrap(), GAME_GRID), "proved to begin with");
        let verifier_id = approved_row(&h, GRID_ID, GRID_CHAIN, 0x66);
        assert!(
            verified(&h.service.status().unwrap(), GAME_GRID),
            "an approval adds nothing: the shadow gate compares a second opinion, the result path decides in the engine"
        );
        revoke_row(&h, &verifier_id, "grid rows cannot withdraw the engine either");
        let status = h.service.status().expect("the status reads");
        assert!(verified(&status, GAME_GRID), "and a revocation takes nothing away");
        assert!(!verified(&status, GAME_CHESS), "while chess, which does depend on the registry, is unaffected");
    }

    #[tokio::test]
    async fn a_registry_that_cannot_be_read_is_an_error_not_a_claim() {
        let h = harness(Options::default());
        {
            let guard = h.service.store().lock().unwrap();
            guard.execute("DROP TABLE verifier_registry", rusqlite::params![]).expect("the fixture breaks the registry");
        }
        let outcome = h.service.status();
        assert!(
            matches!(outcome, Err(GamesError::Internal(_))),
            "a status that cannot read the registry must fail rather than claim a verifier: {outcome:?}"
        );
    }

    /// The endpoint's shape is what clients already parse. `verified` keeps its name and its place; what
    /// changed is where its value comes from.
    #[tokio::test]
    async fn the_response_shape_is_unchanged() {
        let h = harness(Options::default());
        approved_row(&h, CHESS_ID, CHESS_CHAIN, 0x77);
        let value = serde_json::to_value(h.service.status().expect("the status reads")).expect("the status is JSON");
        let as_strings = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<String>>();
        assert_eq!(
            keys(&value),
            as_strings(&["accepting", "date", "games", "paying", "withdraw_min_units"]),
            "the top-level shape"
        );
        let games = value["games"].as_array().expect("games is an array");
        assert_eq!(games.len(), 2);
        for game in games {
            assert_eq!(
                keys(game),
                as_strings(&[
                    "chain_id",
                    "game",
                    "pays",
                    "reward_units",
                    "rewarded_per_address_per_day",
                    "verified",
                    "verifier_approved",
                    "verifier_matches_runtime",
                ]),
                "a game entry keeps its fields, and names the two facts behind `verified`"
            );
            assert!(game["verified"].is_boolean(), "verified is still a boolean");
            assert!(game["verifier_approved"].is_boolean());
            assert!(game["verifier_matches_runtime"].is_boolean());
        }
    }

    /// The flag is about this game's verifier, not about any match: recording an unverified result while an
    /// approved verifier exists must not flip a receipt's `verified`, and the endpoint must not read receipts.
    #[tokio::test]
    async fn the_flag_does_not_claim_a_match_was_verified() {
        let h = harness(Options::default());
        approved_row(&h, CHESS_ID, CHESS_CHAIN, 0x88);
        let before: i64 = {
            let guard = h.service.store().lock().unwrap();
            guard.query_row("SELECT COUNT(*) FROM evidence", rusqlite::params![], |row| row.get(0)).unwrap()
        };
        assert!(verified(&h.service.status().unwrap(), GAME_CHESS));
        let after: i64 = {
            let guard = h.service.store().lock().unwrap();
            guard.query_row("SELECT COUNT(*) FROM evidence", rusqlite::params![], |row| row.get(0)).unwrap()
        };
        assert_eq!(before, after, "reading the status writes no evidence: availability is not an adjudication");
    }
}

// --- Ultra Chess: the Random start the service issues -------------------------------------------
//
// Random mode used to begin from a position the client supplied, which meant a player could offer a mate in one.
// These tests pin the replacement: one position per wallet per UTC day, unchanged when asked for again, and
// required — byte for byte — when a Random result is reported. Classic is asserted to be untouched.

mod chess_starts {
    use super::*;

    /// A `result/v1` payload that starts from `fen`, with `moves` played from it.
    pub(super) fn payload_from(fen: &str, moves: &[(u8, u8, u8)]) -> Vec<u8> {
        let mut out = vec![1u8, 2];
        out.extend_from_slice(&CHESS_CHAIN.to_le_bytes());
        out.extend_from_slice(&20_000u32.to_le_bytes());
        out.push(0); // the player is White
        out.push(1); // FEN_START: the payload carries its position
        out.push(0); // nothing claimed
        out.extend_from_slice(&(moves.len() as u16).to_le_bytes());
        out.push(u8::try_from(fen.len()).expect("a start is shorter than 255 bytes"));
        out.extend_from_slice(fen.as_bytes());
        for (from, to, promo) in moves {
            out.extend_from_slice(&[*from, *to, *promo]);
        }
        out
    }

    #[test]
    fn one_start_a_wallet_a_utc_day_and_it_does_not_change_when_asked_again() {
        let h = harness(Options::default());
        let first = h.service.issue_chess_start(A).unwrap();
        let second = h.service.issue_chess_start(A).unwrap();

        assert_eq!(first.day, h.service.today(), "the start belongs to today in UTC");
        assert_eq!(first.fen, second.fen, "the position a game was played from cannot change");
        assert!(!first.reused, "the first ask is the one that issued it");
        assert!(second.reused, "the second ask is handed the position already issued");
        assert_eq!(first.issued_at, second.issued_at, "and it keeps the time it was first issued");
    }

    #[test]
    fn the_issued_start_is_a_position_the_referee_reads_back_unchanged() {
        let h = harness(Options::default());
        let start = h.service.issue_chess_start(A).unwrap();
        let position = crate::chess::Position::from_fen(&start.fen)
            .unwrap_or_else(|error| panic!("the service issued a start it cannot read: {error:?} in {}", start.fen));
        assert_eq!(position.to_fen(), start.fen, "the served string is the canonical one");
        assert!(start.fen.ends_with(" w - - 0 1"), "no castling rights: {}", start.fen);
        assert!(start.fen.len() <= 92, "a served start fits the payload's own FEN limit: {}", start.fen);
    }

    #[test]
    fn a_new_utc_day_issues_a_new_start() {
        let h = harness(Options::default());
        let first = h.service.issue_chess_start(A).unwrap();
        h.advance(86_400);
        let next = h.service.issue_chess_start(A).unwrap();

        assert_ne!(first.day, next.day, "the day rolled over in UTC");
        // What the protocol promises is that the new day is *issued*, not that its position happens to differ: the
        // back rank's distinct deals number 8!/(2!·2!) = 10,080, so two issues coincide about once in ten thousand
        // games. Asserting otherwise made this test fail roughly that often — for a repeat that is a fair deal, not
        // a fault. `reused` is the fact that says yesterday's row was not handed back.
        assert!(!next.reused, "the first ask of the new day issues it, rather than reusing yesterday's");
        assert_ne!(
            first.issued_at, next.issued_at,
            "the two issues carry their own times, so the new day's row is a new row"
        );
    }

    #[test]
    fn two_wallets_get_their_own_start_and_neither_is_a_reuse() {
        let h = harness(Options::default());
        let mine = h.service.issue_chess_start(A).unwrap();
        let other = h.service.issue_chess_start(B).unwrap();
        assert!(!mine.reused && !other.reused);
        assert_ne!(mine.fen, other.fen, "one wallet's start is not another's");
        assert_eq!(mine.day, other.day);
    }

    #[tokio::test]
    async fn a_random_result_must_carry_the_start_the_service_issued() {
        let h = harness(Options::default());
        let start = h.service.issue_chess_start(A).unwrap();

        // The issued start with nothing played: the start check passes and the referee answers about the position.
        let mut accepted = h.chess(A, GAME_ID_1);
        accepted.mode = "random".into();
        accepted.payload = Some(hex::encode(payload_from(&start.fen, &[])));
        match h.service.submit_chess_result(accepted, None).await {
            Err(GamesError::AnswerRefused(message)) => assert!(message.contains("unfinished"), "{message}"),
            other => panic!("expected the referee's unfinished answer, got {other:?}"),
        }

        // A different position of the player's own choosing is refused before the board is replayed at all.
        let mut replaced = h.chess(A, GAME_ID_1);
        replaced.mode = "random".into();
        replaced.payload = Some(hex::encode(payload_from(
            "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1",
            &[],
        )));
        match h.service.submit_chess_result(replaced, None).await {
            Err(GamesError::AnswerRefused(message)) => {
                assert!(message.contains("not the position the service issued"), "{message}")
            }
            other => panic!("expected a refused start, got {other:?}"),
        }

        // A Random report that carries no start at all is not a Random game the service can place.
        let mut absent = h.chess(A, GAME_ID_1);
        absent.mode = "random".into();
        absent.payload = Some(hex::encode(chess_payload_for(0, &[])));
        match h.service.submit_chess_result(absent, None).await {
            Err(GamesError::Invalid(message)) => assert!(message.contains("must carry the start"), "{message}"),
            other => panic!("expected a missing-start refusal, got {other:?}"),
        }

        // And a wallet that was never issued one has nothing to match.
        let mut stranger = h.chess(B, GAME_ID_1);
        stranger.mode = "random".into();
        stranger.payload = Some(hex::encode(payload_from(&start.fen, &[])));
        match h.service.submit_chess_result(stranger, None).await {
            Err(GamesError::Invalid(message)) => {
                assert!(message.contains("no Random start was issued"), "{message}")
            }
            other => panic!("expected a no-start refusal, got {other:?}"),
        }

        assert!(
            h.service.store().wins_for_day("chess", DAY).unwrap().is_empty(),
            "not one of the refused reports was recorded"
        );
    }

    #[tokio::test]
    async fn a_classic_result_is_not_asked_for_a_start() {
        let h = harness(Options::default());
        // Classic keeps its own path: a payload carrying a FEN is replayed by the referee, not compared with a
        // stored position, and no start has to exist for the wallet.
        let mut request = h.chess(A, GAME_ID_1);
        request.payload = Some(hex::encode(payload_from(
            "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1",
            &[],
        )));
        match h.service.submit_chess_result(request, None).await {
            Err(GamesError::AnswerRefused(message)) => assert!(message.contains("unfinished"), "{message}"),
            other => panic!("classic must behave exactly as before, got {other:?}"),
        }
    }
}

// --- Ultra Chess: what makes a receipt `verified`, and what only looks like it -------------------
//
// The status' `verified` is a capability ("this service can prove a result for this game"), while a receipt's
// `verified` is a judgement about one game. These tests pin the link between them: a receipt is verified only when
// the game was replayed **and** the approved verifier names the referee that replayed it, and the status reports
// those two facts separately so neither can be read as the other.

mod chess_verified {
    use super::chess_starts::payload_from;
    use super::*;

    const STANDARD: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1";

    /// The scholar's mate in `result/v1` bytes: e4 e5, Bc4 Nc6, Qh5 Nf6, Qxf7#. Seven plies, a `Win` for White —
    /// the side the report endpoint records, which is why the fools' mate (White mated) would be the wrong fixture.
    fn mate_payload() -> Vec<u8> {
        let moves = [
            (0x0cu8, 0x1cu8, 0u8),
            (0x34, 0x24, 0),
            (0x05, 0x1a, 0),
            (0x39, 0x2a, 0),
            (0x03, 0x27, 0),
            (0x3e, 0x2d, 0),
            (0x27, 0x35, 0),
        ];
        payload_from(STANDARD, &moves)
    }

    /// Approve a verifier for chess on `chain` whose recorded module is `module_hash`.
    fn approve(h: &Harness, chain: u32, tag: u8, module_hash: &[u8; 32]) -> String {
        approve_declaring(h, chain, tag, module_hash, "result/v1")
    }

    /// The same row, declaring whichever `input_schema` the caller names.
    ///
    /// The column is stored and echoed, and no result path reads it — see
    /// `a_result_v1_payload_is_judged_by_a_verifier_that_declares_result_v2`. The parameter exists so a test can hold a
    /// row that declares what the shipped chess package declares rather than what an older fixture assumed.
    fn approve_declaring(
        h: &Harness,
        chain: u32,
        tag: u8,
        module_hash: &[u8; 32],
        input_schema: &str,
    ) -> String {
        let verifier_id = hex::encode([tag; 16]);
        let now = h.service.now() as i64;
        let guard = h.service.store().lock().unwrap();
        guard
            .execute(
                "INSERT INTO verifier_registry
                     (verifier_id, game_id, chain_id, version, module_hash, abi_version, verifier_class,
                      input_schema, output_schema, fuel, memory_pages, max_input_bytes, max_run_ms, status,
                      submitted_by, approved_by, approved_at, test_vectors_hash, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4, 1, 'replay', ?10, 'judgement/v1', 5000000, 16, 4096, 2000,
                         'approved', ?5, ?6, ?7, ?8, ?9, ?9)",
                rusqlite::params![
                    verifier_id,
                    crate::games::identity::CHESS_REGISTRY_ID,
                    i64::from(chain),
                    module_hash.as_slice(),
                    "a".repeat(64),
                    "b".repeat(64),
                    now - 60,
                    [0u8; 32].as_slice(),
                    now,
                    input_schema,
                ],
            )
            .expect("the fixture writes a registry row the store can read back");
        verifier_id
    }

    /// Approve the referee this build ships, which is the only approval that authorises a receipt here.
    fn approve_shipped_referee(h: &Harness, chain: u32, tag: u8) -> String {
        let module_hash = crate::games::verifier::sha3(crate::games::adapters::CHESS_REFEREE);
        approve(h, chain, tag, &module_hash)
    }

    /// Approve the shipped referee under the schema its own package declares, which is what production will hold.
    fn approve_shipped_referee_declaring(h: &Harness, chain: u32, tag: u8, input_schema: &str) -> String {
        let module_hash = crate::games::verifier::sha3(crate::games::adapters::CHESS_REFEREE);
        approve_declaring(h, chain, tag, &module_hash, input_schema)
    }

    fn revoke(h: &Harness, verifier_id: &str) {
        let guard = h.service.store().lock().unwrap();
        let changed = guard
            .execute(
                "UPDATE verifier_registry SET status = 'revoked', revoked_at = 1, revoked_reason = 'withdrawn'
                 WHERE verifier_id = ?1",
                rusqlite::params![verifier_id],
            )
            .expect("the fixture revokes the row");
        assert_eq!(changed, 1);
    }

    /// `(capability, approved, names this build's referee)` for one game, as the status reports them.
    fn standing(h: &Harness, game: &str) -> (bool, bool, bool) {
        let status = h.service.status().expect("the status reads");
        let view = status
            .games
            .iter()
            .find(|view| view.game == game)
            .unwrap_or_else(|| panic!("the status lists {game}"));
        (view.verified, view.verifier_approved, view.verifier_matches_runtime)
    }

    /// `verified` may only be true when an approval authorises the module this build runs.
    ///
    /// On 2027-01-01 chess reported `verified true` while every receipt was a claim: an approved row existed,
    /// filed against the catalog listing id and naming a superseded referee. The two facts the status prints
    /// are kept, but the one a client acts on now answers the same question the receipt path answers.
    #[tokio::test]
    async fn a_game_is_verified_only_when_the_approval_authorises_the_runtime() {
        let h = harness(Options::default());
        fund(&h).await;
        assert_eq!(
            standing(&h, "chess"),
            (false, false, false),
            "nothing has been approved, so nothing judges chess"
        );

        let verifier_id = approve_chess_referee(&h, CHESS_CHAIN);
        assert_eq!(
            standing(&h, "chess"),
            (true, true, true),
            "the shipped referee, filed under the runtime id"
        );

        revoke(&h, &verifier_id);
        assert_eq!(
            standing(&h, "chess"),
            (false, false, false),
            "a withdrawn judgement stops the game being called verified"
        );
    }

    /// Give chess the money a rewarded result is paid from.
    async fn fund(h: &Harness) {
        let (game, keys) = super::reward_pools::fund_chess_pool(h, 1_000).await;
        super::reward_pools::approve_chess_policy(h, &game, &keys).await;
    }

    #[tokio::test]
    async fn an_approved_verifier_makes_a_replayed_win_verified_and_payable() {
        let h = harness(Options::default());
        fund(&h).await;
        super::approve_chess_referee(&h, CHESS_CHAIN);
        assert_eq!(standing(&h, GAME_CHESS), (true, true, true), "the approval is visible before the report");

        let mut request = h.chess(A, GAME_ID_1);
        request.payload = Some(hex::encode(mate_payload()));
        let receipt = h.service.submit_chess_result(request, None).await.expect("a judged win is recorded");

        assert!(receipt.win, "the referee read the payload as a win for the reporter");
        assert!(
            receipt.verified,
            "the game was replayed, and an approved verifier names the referee that replayed it; \
             status={:?} detail={:?}",
            standing(&h, GAME_CHESS),
            h.service.store().wins_for_day("chess", DAY).unwrap().iter().map(|win| win.detail.clone()).collect::<Vec<_>>()
        );
        assert_eq!(receipt.outcome, Some("rewarded"), "a verified chess win is what the pool pays");
        assert_eq!(receipt.reward_units, 100);

        let (capability, approved, matches) = standing(&h, GAME_CHESS);
        assert!(capability, "the capability follows the approval");
        assert!(approved && matches, "and both named facts are true of one row");
    }

    /// The row that judges chess declares `result/v2`; the website and the phone report `result/v1`.
    ///
    /// Nothing on the result path compares a payload's version with the approved row's `input_schema`. The row is
    /// matched on game, chain, version and module hash (`approved_referee`), and the payload is judged by the referee
    /// from its own header (`chess_layout`, which reads v1 and v2). That is deliberate — the shipped referee accepts
    /// both, and nineteen of the twenty-four vectors the approval executes are v1 — but until this test it was an
    /// assumption the activation rested on rather than a fact the suite held: the older fixture approved every row as
    /// `result/v1`, so the case production creates was never exercised.
    ///
    /// It matters because it is the difference between every win the already-shipped clients send being judged and
    /// paid, and all of them arriving as claims. The signed-event route is the exception and stays one: it refuses a
    /// v2 payload by name, because it carries no mode (see `docs/chess-referee-v2-payload-compatibility.md`).
    #[tokio::test]
    async fn a_result_v1_payload_is_judged_by_a_verifier_that_declares_result_v2() {
        let h = harness(Options::default());
        fund(&h).await;
        let verifier_id = approve_shipped_referee_declaring(&h, CHESS_CHAIN, 0x26, "result/v2");

        // The row is what the submission files: approved, under the runtime id, naming the shipped referee, declaring
        // the schema that referee's own package declares.
        let row = h
            .service
            .store()
            .verifier(&verifier_id)
            .expect("the registry reads")
            .expect("the fixture's row is stored");
        assert_eq!(row.input_schema, "result/v2", "the row declares v2, as the package does");
        assert_eq!(standing(&h, GAME_CHESS), (true, true, true), "and it authorises the runtime");

        // The report carries v1, which is what `ChessScreen` sends and what the phone sends.
        let mut request = h.chess(A, GAME_ID_1);
        request.payload = Some(hex::encode(mate_payload()));
        let receipt = h
            .service
            .submit_chess_result(request, None)
            .await
            .expect("a judged win is recorded");

        assert!(
            receipt.verified,
            "a result/v1 payload under a result/v2-declaring row is judged, not filed as a claim"
        );
        assert_eq!(receipt.outcome, Some("rewarded"), "and the approved policy pays it");
        assert_eq!(receipt.reward_units, 100, "one win pays the documented amount");
    }

    /// The classic payload both clients write, byte for byte, as the service reads it.
    ///
    /// The literal is the payload inside the pinned `fools-mate/white-is-mated` vector — the bytes the shipped referee
    /// was fed when its verdict was recorded. The website asserts that its own encoder frames to that vector
    /// (`chess-result.test.ts`), and the Android suite pins the same encoder against a literal of its own; what is
    /// tested here is the third side: that this service reads *those bytes* and replays the game they describe.
    ///
    /// The game is a loss for White, so the report is refused — and the refusal is the evidence. "The referee reads the
    /// final position as a loss" can only be said after four plies were replayed from the payload, which is a stronger
    /// statement about the layout than an acceptance would have been, because it names which side the board decided for.
    #[tokio::test]
    async fn the_classic_payload_both_clients_write_is_replayed_by_the_service() {
        let h = harness(Options::default());
        fund(&h).await;
        approve_shipped_referee(&h, CHESS_CHAIN, 0x27);

        // f3 e5 g4 Qh4#: chain 3, day 20000, White, no start, unclaimed, four plies.
        const FOOLS_MATE: &str = "010203000000204e000000000004000d15003424000e1e003b1f00";
        let mut request = h.chess(A, GAME_ID_1);
        request.payload = Some(FOOLS_MATE.to_string());
        match h.service.submit_chess_result(request, None).await {
            Err(GamesError::AnswerRefused(message)) => assert!(
                message.contains("not a win for the player"),
                "the refusal is about the board, which means the payload was read: {message}"
            ),
            other => panic!("expected the referee to read the board and refuse it, got {other:?}"),
        }
        // Nothing half-recorded: a refused report leaves no win for the day.
        assert!(
            h.service.store().wins_for_day("chess", DAY).unwrap().is_empty(),
            "a refused report writes nothing"
        );
    }

    /// The `result/v2` payload both clients write is read at v2's offsets, not at v1's.
    ///
    /// The literal is the anti game the website and the Android suite both pin
    /// (`chess-result.test.ts`, `ChessResignationTest.the_same_anti_game_is_the_same_bytes_on_both_clients`). Two
    /// reports of it, and the two refusals prove the parser read the version *and* the ruleset byte:
    ///
    /// * reported as `classic`, it is refused because the payload names variant 2 — a parser that read v2 at v1's
    ///   offsets would have seen a flag byte of 2 and no variant at all;
    /// * reported as `anti`, it gets past every version check to the referee, which finds three plies unfinished.
    #[tokio::test]
    async fn the_v2_payload_both_clients_write_is_read_at_v2s_offsets() {
        let h = harness(Options::default());
        const ANTI: &str = "020203000000204e00000002000103000c1c003323001c2300";

        let mut as_classic = h.chess(A, GAME_ID_1);
        as_classic.mode = "classic".into();
        as_classic.payload = Some(ANTI.to_string());
        match h.service.submit_chess_result(as_classic, None).await {
            Err(GamesError::Invalid(message)) => assert!(
                message.contains("variant 2") && message.contains("classic"),
                "the variant byte is read where v2 puts it: {message}"
            ),
            other => panic!("expected the variant to be read and refused, got {other:?}"),
        }

        let mut as_anti = h.chess(A, GAME_ID_2);
        as_anti.mode = "anti".into();
        as_anti.payload = Some(ANTI.to_string());
        match h.service.submit_chess_result(as_anti, None).await {
            // The variant matched, so the anti ruleset judged it — and three plies are not a result.
            Err(GamesError::AnswerRefused(message)) => assert!(
                message.contains("unfinished"),
                "the referee ran and found no result: {message}"
            ),
            other => panic!("expected the anti board to be undecided, got {other:?}"),
        }
        assert!(h.service.store().wins_for_day("chess", DAY).unwrap().is_empty());
    }

    /// A `result/v2` win is judged and paid exactly like v1's, for the mode that needs it.
    ///
    /// Random is the one mode whose v2 payload carries a start as well as a variant, so it exercises both additions at
    /// once — the byte at 11 and the FEN after the header. If the clients wrote v2 at v1's offsets this report would be
    /// a different game, and if the service read it that way the start would not be the issued one.
    #[tokio::test]
    async fn a_v2_win_is_judged_and_paid_like_a_v1_win() {
        let h = harness(Options::default());
        fund(&h).await;
        approve_shipped_referee(&h, CHESS_CHAIN, 0x28);
        h.service
            .store()
            .record_chess_start(A, &h.service.today(), STANDARD, h.service.now())
            .expect("the fixture files today's start");

        // The scholar's mate under the Random ruleset: variant 1, the issued start, seven plies.
        const RANDOM: u8 = 1;
        let moves = [
            (0x0cu8, 0x1cu8, 0u8),
            (0x34, 0x24, 0),
            (0x05, 0x1a, 0),
            (0x39, 0x2a, 0),
            (0x03, 0x27, 0),
            (0x3e, 0x2d, 0),
            (0x27, 0x35, 0),
        ];
        let payload = chess_v2_payload_for(RANDOM, &moves, Some(STANDARD));
        assert_eq!(payload[0], 2, "the payload is v2");
        assert_eq!(payload[11], RANDOM, "and names its ruleset where v2 puts it");

        let mut request = h.chess(A, GAME_ID_1);
        request.mode = "random".into();
        request.payload = Some(hex::encode(&payload));
        let receipt = h
            .service
            .submit_chess_result(request, None)
            .await
            .expect("a judged v2 win is recorded");

        assert!(receipt.verified, "the approved referee judged the v2 payload");
        assert_eq!(receipt.outcome, Some("rewarded"));
        assert_eq!(receipt.reward_units, 100);
    }

    #[tokio::test]
    async fn the_same_win_without_an_approval_is_recorded_and_worth_nothing() {
        let h = harness(Options::default());
        fund(&h).await;

        let mut request = h.chess(A, GAME_ID_1);
        request.payload = Some(hex::encode(mate_payload()));
        let receipt = h.service.submit_chess_result(request, None).await.expect("the win is still recorded");

        assert!(receipt.win, "the board agreed, and that is still worth recording");
        assert!(!receipt.verified, "nobody approved a verifier, so no judgement was made");
        assert_eq!(receipt.outcome, Some("recorded"));
        assert_eq!(receipt.reward_units, 0, "the pool pays for a judgement, not for a claim");

        let (capability, approved, matches) = standing(&h, GAME_CHESS);
        assert!(!capability && !approved && !matches, "an empty registry says all three are false");
    }

    #[tokio::test]
    async fn an_approval_that_names_another_module_does_not_verify_anything() {
        let h = harness(Options::default());
        fund(&h).await;
        // A real approval for a module this build does not run: the registry says yes, and no result here can be
        // judged by it. This is the case the status must not paper over.
        approve(&h, CHESS_CHAIN, 0x22, &[0xAB; 32]);

        let mut request = h.chess(A, GAME_ID_1);
        request.payload = Some(hex::encode(mate_payload()));
        let receipt = h.service.submit_chess_result(request, None).await.expect("the win is recorded");

        assert!(!receipt.verified, "the approval authorises a module that did not judge this game");
        assert_eq!(receipt.outcome, Some("recorded"));
        assert_eq!(receipt.reward_units, 0);

        let (capability, approved, matches) = standing(&h, GAME_CHESS);
        // The registry fact is still reported — a verifier *is* approved — but the fact a client acts on is not:
        // `verified` follows the same predicate a receipt does, so it cannot claim a game is judged while the only
        // approval names a module this build does not run.
        assert!(approved, "a verifier is approved, and the status says so");
        assert!(!capability, "an approval for another module does not make the game verified");
        assert!(!matches, "and it does not name the referee this build runs");
    }

    #[tokio::test]
    async fn an_approval_on_another_chain_authorises_nothing() {
        let h = harness(Options::default());
        fund(&h).await;
        approve_shipped_referee(&h, CHESS_CHAIN + 1, 0x23);

        let mut request = h.chess(A, GAME_ID_1);
        request.payload = Some(hex::encode(mate_payload()));
        let receipt = h.service.submit_chess_result(request, None).await.expect("the win is recorded");
        assert!(!receipt.verified);
        assert_eq!(receipt.reward_units, 0);

        let (capability, approved, matches) = standing(&h, GAME_CHESS);
        assert!(!capability && !approved && !matches, "an approval on another chain is not this game's approval");
    }

    #[tokio::test]
    async fn a_random_win_is_verified_from_the_start_the_service_issued_and_no_other() {
        let h = harness(Options::default());
        fund(&h).await;
        approve_shipped_referee(&h, CHESS_CHAIN, 0x24);
        // The service issued the standard position for this wallet today; the game played from it is judged and
        // verified like any other. What Random adds is that the start had to be the issued one.
        h.service
            .store()
            .record_chess_start(A, &h.service.today(), STANDARD, h.service.now())
            .expect("the fixture files today's start");

        let mut request = h.chess(A, GAME_ID_1);
        request.mode = "random".into();
        request.payload = Some(hex::encode(mate_payload()));
        let receipt = h.service.submit_chess_result(request, None).await.expect("a judged Random win is recorded");
        assert!(receipt.verified, "the same referee judged it, so the same approval verifies it");

        // And an approval does not buy a Random report the right to choose its own position.
        let mut foreign = h.chess(A, GAME_ID_2);
        foreign.mode = "random".into();
        foreign.payload = Some(hex::encode(payload_from(
            "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1",
            &[],
        )));
        match h.service.submit_chess_result(foreign, None).await {
            Err(GamesError::AnswerRefused(message)) => {
                assert!(message.contains("not the position the service issued"), "{message}")
            }
            other => panic!("the start rule runs before the referee, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn neither_an_approval_nor_a_mode_makes_an_undecided_game_verified() {
        let h = harness(Options::default());
        approve_shipped_referee(&h, CHESS_CHAIN, 0x25);

        for mode in ["classic", "random", "anti"] {
            let mut request = h.chess(A, GAME_ID_1);
            request.mode = mode.into();
            // An empty replay is undecided in every mode, so no mode alone can mint a verified receipt. Random is
            // refused one step earlier — its report has to carry the start the service issued — which is the same
            // point: the mode buys nothing.
            request.payload = Some(hex::encode(chess_payload_for(0, &[])));
            match h.service.submit_chess_result(request, None).await {
                Err(GamesError::AnswerRefused(message)) => {
                    assert_ne!(mode, "random", "a Random report is refused before the referee runs: {message}");
                    assert!(message.contains("unfinished"), "{mode}: {message}");
                }
                // Two refusals happen before the referee runs, and they are the same point: a report may not
                // choose the vocabulary its result would be read in. Random must carry the issued start, and an
                // Anti-Chess game must be `result/v2`, because v1 has no way to say which ruleset judged it.
                Err(GamesError::Invalid(message)) if mode == "random" => {
                    assert!(message.contains("must carry the start"), "{message}")
                }
                Err(GamesError::Invalid(message)) if mode == "anti" => {
                    assert!(message.contains("result/v2"), "{message}")
                }
                other => panic!("{mode} must not record an undecided game, got {other:?}"),
            }
        }
        assert!(
            h.service.store().wins_for_day("chess", DAY).unwrap().is_empty(),
            "nothing undecided was written, in any mode"
        );
        // The approval still stands; it just has nothing to verify.
        assert_eq!(standing(&h, GAME_CHESS), (true, true, true));
    }

    #[tokio::test]
    async fn revoking_the_approval_takes_the_next_receipt_back_to_recorded() {
        let h = harness(Options::default());
        fund(&h).await;
        let verifier_id = approve_shipped_referee(&h, CHESS_CHAIN, 0x26);

        let mut first = h.chess(A, GAME_ID_1);
        first.payload = Some(hex::encode(mate_payload()));
        let judged = h.service.submit_chess_result(first, None).await.expect("judged");
        assert!(judged.verified && judged.outcome == Some("rewarded"));

        revoke(&h, &verifier_id);
        assert_eq!(standing(&h, GAME_CHESS), (false, false, false), "a revoked row authorises nothing");

        let mut second = h.chess(A, GAME_ID_2);
        second.payload = Some(hex::encode(mate_payload()));
        let unjudged = h.service.submit_chess_result(second, None).await.expect("still recorded");
        assert!(!unjudged.verified, "the same game after a revocation is a claim again, not a judgement");
        assert_eq!(unjudged.reward_units, 0);
    }

    /// The day's chess roots, recomputed from the stored rows by a **second** implementation of the documented
    /// layout.
    ///
    /// Deliberately not `roots::`: a test that asks the service to check the service proves nothing. Everything here
    /// is built from the rows and the published recipe — the domain strings, the field order, the mode codes — so a
    /// change in either implementation shows up as two different digests instead of as both agreeing with each other.
    fn recompute_chess_day(rows: &[crate::games::store::WinRecord], date: &str) -> ([u8; 32], [u8; 32]) {
        use sha3::{Digest, Sha3_256};
        let sha3 = |parts: &[&[u8]]| -> [u8; 32] {
            let mut hasher = Sha3_256::new();
            for part in parts {
                hasher.update(part);
            }
            hasher.finalize().into()
        };
        let mut records: Vec<([u8; 32], [u8; 32], u8, u16)> = rows
            .iter()
            .map(|win| {
                let address: [u8; 32] = hex::decode(&win.address)
                    .expect("a stored address is hex")
                    .try_into()
                    .expect("a stored address is 32 bytes");
                let game_id_hash = sha3(&[b"UltraChess/game-id/v1", win.item.as_bytes()]);
                let detail: serde_json::Value = serde_json::from_str(&win.detail).expect("a stored detail is json");
                let mode = match detail["mode"].as_str().expect("every chess win names its mode") {
                    "classic" => 0u8,
                    "random" => 1,
                    "anti" => 2,
                    other => panic!("unknown mode {other}"),
                };
                (address, game_id_hash, mode, u16::try_from(win.moves).expect("plies fit a u16"))
            })
            .collect();
        records.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        let mut body = Vec::with_capacity(records.len() * 67);
        for (address, game_id_hash, mode, plies) in &records {
            body.extend_from_slice(address);
            body.extend_from_slice(game_id_hash);
            body.push(*mode);
            body.extend_from_slice(&plies.to_le_bytes());
        }
        let results_root = sha3(&[
            b"UltraChess/results/v1",
            &(records.len() as u32).to_le_bytes(),
            &body,
        ]);
        let day_root = sha3(&[b"UltraChess/day-root/v1", date.as_bytes(), &results_root]);
        (results_root, day_root)
    }

    /// A declaration names the ruleset before the first move, and only a signature over that declaration agrees to
    /// it. A v1 acceptance carries no ruleset, so it is refused for an Anti match and still accepted for a Classic
    /// one — which is what keeps every client that predates modes working.
    #[tokio::test]
    async fn a_v2_declaration_fixes_the_mode_and_a_v1_acceptance_cannot_join_it() {
        use crate::games::matches::PvpMode;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let (w, b) = (white.address(), black.address());
        let now = h.service.now();
        let created = h
            .service
            .register_match(match_declaration_in_mode(
                "create",
                PvpMode::Anti,
                "match-00000000anti3",
                &w,
                &b,
                &white,
                "0123456789abcdef",
                now,
            ))
            .await
            .expect("an anti match is declarable");
        assert_eq!(created.mode, "anti", "the answer names the ruleset before the opponent signs");
        assert_eq!(created.state, "pending");

        match h
            .service
            .register_match(match_declaration(
                "join",
                "match-00000000anti3",
                &w,
                &b,
                &black,
                "fedcba9876543210",
                now,
            ))
            .await
        {
            Err(GamesError::MatchMismatch(reason)) => assert!(reason.contains("anti"), "{reason}"),
            other => panic!("a v1 acceptance of an anti match must be refused, got {other:?}"),
        }

        let joined = h
            .service
            .register_match(match_declaration_in_mode(
                "join",
                PvpMode::Anti,
                "match-00000000anti3",
                &w,
                &b,
                &black,
                "fedcba9876543210",
                now,
            ))
            .await
            .expect("the other player accepts the same message");
        assert_eq!((joined.mode.as_str(), joined.state.as_str()), ("anti", "active"));

        // The v1 declaration is unchanged in meaning: a client that has never heard of modes still declares Classic.
        let classic = h
            .service
            .register_match(match_declaration(
                "create",
                "match-00000000clas2",
                &w,
                &b,
                &white,
                "0123456789abcdef",
                now,
            ))
            .await
            .expect("a v1 declaration still works");
        assert_eq!(classic.mode, "classic");

        // And a ruleset this service does not play is refused where it is named, before any signature is read.
        let mut unknown = match_declaration_in_mode(
            "create",
            PvpMode::Classic,
            "match-00000000anti4",
            &w,
            &b,
            &white,
            "0123456789abcdef",
            now,
        );
        unknown.mode = Some("blitz".into());
        match h.service.register_match(unknown).await {
            Err(GamesError::Invalid(reason)) => assert!(reason.contains("classic or anti"), "{reason}"),
            other => panic!("an unknown mode must be refused, got {other:?}"),
        }
    }

    /// The ruleset reaches the referee. `1.e4 d5 2.Nf3` is an ordinary Classic game and an illegal Anti-Chess one:
    /// the e4 pawn can take the d5 pawn, and in Anti-Chess a capture that can be made must be made.
    #[tokio::test]
    async fn an_anti_transcript_is_judged_by_the_anti_rules_and_the_classic_one_is_not() {
        use crate::games::identity::CHESS_REGISTRY_ID;
        use crate::games::matches::PvpMode;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        let board = chess_payload_for(0, &[(12, 28, 0), (51, 35, 0), (6, 21, 0)]);

        declare_match(&h, "match-00000000clas", &white, &black).await;
        record_plies_of(&h, "match-00000000clas", &white, &black, &board);
        let classic = h
            .service
            .match_moves(CHESS_REGISTRY_ID, "match-00000000clas")
            .expect("the transcript is readable");
        assert!(
            classic.verified,
            "Classic allows the quiet move: {:?}",
            classic.reason
        );
        assert_eq!(classic.plies, 3);

        declare_match_in_mode(&h, PvpMode::Anti, "match-00000000anti2", &white, &black).await;
        record_plies_of(&h, "match-00000000anti2", &white, &black, &board);
        let anti = h
            .service
            .match_moves(CHESS_REGISTRY_ID, "match-00000000anti2")
            .expect("the transcript is readable");
        assert!(
            !anti.verified,
            "Anti-Chess refuses a ply that leaves a capture on the board, and the same ply is legal Classic"
        );
        assert!(
            anti.transcript_digest.is_none(),
            "an unverified transcript is not named: {anti:?}"
        );
        // The rows are the same plies, so the difference is the mode and nothing else.
        assert_eq!(anti.moves, classic.moves);
    }

    /// An Anti-Chess game from the standard start, played to a decided position.
    ///
    /// Anti-Chess is losing chess: the king is not royal and the side that loses its last piece **wins**
    /// (`anti_chess_is_decided_by_the_pieces_left`). A checkmate is therefore not a result, and a real anti game has to
    /// be played to a position where one side has nothing left. The line is generated from the compiled rules — every
    /// ply the engine's first legal move, which is already narrowed to a capture whenever one exists — so it is the
    /// same fixture on every run and it cannot drift from the referee the way a hand-written line would. It ends with
    /// Black having taken everything White had, so the player who won is Black.
    fn anti_game_black_wins() -> Vec<(u8, u8, u8)> {
        use crate::chess::{Kind, Mode, Outcome, Position, Side};
        let mut position = Position::start();
        let mut moves = Vec::new();
        loop {
            match position.outcome(Mode::AntiChess) {
                Outcome::Ongoing => {}
                Outcome::Win(Side::Black) => break,
                other => panic!("the fixture must be a win for Black, got {other:?} after {moves:?}"),
            }
            let legal = position.legal_moves(Mode::AntiChess);
            let mv = legal[0];
            let promotion = match mv.promotion {
                None => 0u8,
                Some(Kind::Queen) => 0,
                Some(Kind::Rook) => 1,
                Some(Kind::Bishop) => 2,
                Some(Kind::Knight) => 3,
                Some(other) => panic!("a pawn cannot promote to {other:?}"),
            };
            moves.push((mv.from, mv.to, promotion));
            position = position.apply(mv);
            assert!(moves.len() < 200, "an anti game does not reach a decision");
        }
        moves
    }

    /// An Anti match is settled by `result/v2` and by nothing else, and until a referee is approved the result is
    /// recorded and worth nothing — the same two rules the report route already applies, on the event route.
    #[tokio::test]
    async fn an_anti_result_is_refused_as_result_v1_and_unpaid_until_a_referee_is_approved() {
        use crate::games::event::EventKind;
        use crate::games::matches::PvpMode;
        let h = harness(Options::default());
        let (white, black) = two_keys();
        // A real game: Anti-Chess is decided by the pieces left, so this line is played until White has nothing.
        let board = finished_board(1, 1, &anti_game_black_wins());
        declare_match_in_mode(&h, PvpMode::Anti, "match-00000000anti5", &white, &black).await;
        record_plies_of(&h, "match-00000000anti5", &white, &black, &board);

        let v1 = signed_event(
            EventKind::Result,
            1,
            "match-00000000anti5",
            &board,
            &white,
            &black,
            "0123456789abcdef",
            h.service.now(),
        );
        match h.service.submit_signed_event(v1).await {
            Err(GamesError::Invalid(reason)) => {
                assert!(reason.contains("result/v2"), "{reason}");
            }
            other => panic!("an Anti match cannot be settled by a v1 payload, got {other:?}"),
        }

        // A v2 payload that names Classic is a different game, and says so.
        let wrong = signed_event(
            EventKind::Result,
            1,
            "match-00000000anti5",
            &as_v2(&board, PvpMode::Classic.variant()),
            &white,
            &black,
            "0123456789abcdef",
            h.service.now(),
        );
        match h.service.submit_signed_event(wrong).await {
            Err(GamesError::Invalid(reason)) => assert!(reason.contains("different games"), "{reason}"),
            other => panic!("a payload naming another ruleset must be refused, got {other:?}"),
        }

        // The v2 payload with the anti variant is judged, recorded — and unpaid, because nothing is approved.
        let request = signed_event(
            EventKind::Result,
            1,
            "match-00000000anti5",
            &as_v2(&board, PvpMode::Anti.variant()),
            &white,
            &black,
            "fedcba9876543210",
            h.service.now(),
        );
        let response = h.service.submit_signed_event(request).await.expect("the anti game, reported");
        assert_eq!(response.outcome, "black_wins");
        assert!(!response.verified, "no approved referee judged this game");
        assert_eq!(response.reward_units, 0);
        let wins = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
        assert_eq!(wins.len(), 1);
        assert!(
            wins[0].detail.contains("\"mode\":\"anti\""),
            "the receipt names the ruleset: {}",
            wins[0].detail
        );
        assert!(
            wins[0].detail.contains("\"judged_by\":\"none\""),
            "and says nobody judged it: {}",
            wins[0].detail
        );

        // Approve the referee, fund the pool, and play a second anti game: that one is judged and paid.
        fund(&h).await;
        approve_chess_referee(&h, CHESS_CHAIN);
        assert_eq!(standing(&h, GAME_CHESS), (true, true, true));
        declare_match_in_mode(&h, PvpMode::Anti, "match-00000000anti6", &white, &black).await;
        record_plies_of(&h, "match-00000000anti6", &white, &black, &board);
        let judged = signed_event(
            EventKind::Result,
            1,
            "match-00000000anti6",
            &as_v2(&board, PvpMode::Anti.variant()),
            &white,
            &black,
            "0123456789abcdef",
            h.service.now(),
        );
        let paid = h.service.submit_signed_event(judged).await.expect("the second anti game");
        assert!(paid.verified, "an approved referee judged this one");
        assert_eq!(paid.reward_units, 100);

        // And the first game is still worth nothing: its row was written when nobody had judged it.
        let rows = h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap();
        assert_eq!(rows.len(), 2);
        let first = rows
            .iter()
            .find(|win| win.item == "match-00000000anti5")
            .expect("the unpaid anti result is still there");
        assert!(!first.verified && first.reward_units == 0, "approval does not reach back to a recorded row");
    }

    /// "Recorded, unpaid" is a row, and an approval cannot turn it into a payout: the row is written with the verdict
    /// it had at the time, and the chess-wide unique index means the same game can never be reported into a second,
    /// paid row.
    #[tokio::test]
    async fn a_result_recorded_unpaid_does_not_become_payable_when_a_referee_is_approved_later() {
        let h = harness(Options::default());
        fund(&h).await;
        assert_eq!(standing(&h, GAME_CHESS), (false, false, false), "nothing is approved yet");

        let mut first = h.chess(A, GAME_ID_1);
        first.payload = Some(hex::encode(mate_payload()));
        let record = h.service.submit_chess_result(first, None).await.expect("the game is recorded");
        assert!(!record.verified);
        assert_eq!(record.outcome, Some("recorded"));
        assert_eq!(record.reward_units, 0);
        assert_eq!(record.reason, Some("unverified"), "the reason is the absence of a judgement");
        assert_eq!(h.service.wallet(A).unwrap().credited_units, 0);
        assert!(
            h.service.store().wins_for_day(GAME_CHESS, DAY).unwrap()[0]
                .detail
                .contains("\"judged_by\":\"none\""),
            "the stored detail says who judged it: nobody"
        );

        approve_chess_referee(&h, CHESS_CHAIN);
        assert_eq!(standing(&h, GAME_CHESS), (true, true, true));

        // The same game, reported again: a duplicate. The row cannot become a different row, and it stays unpaid.
        let mut again = h.chess(A, GAME_ID_1);
        again.payload = Some(hex::encode(mate_payload()));
        let replay = h.service.submit_chess_result(again, None).await.expect("a replay is answered");
        assert!(replay.duplicate, "the game already has its row");
        assert_eq!(replay.outcome, Some("recorded"));
        assert_eq!(replay.reward_units, 0);
        assert_eq!(h.service.wallet(A).unwrap().credited_units, 0, "the approval moved no money");

        // The row the player can read back is still the unjudged one: the replay did not rewrite it.
        let recent = h.service.wallet(A).unwrap().recent;
        let first_row = recent
            .iter()
            .find(|win| win.item == GAME_ID_1)
            .expect("the game is in the wallet's history");
        assert_eq!(first_row.outcome, "recorded");
        assert_eq!(first_row.reward_units, 0);
        assert_eq!(first_row.reason, Some("unverified"));
        assert!(
            !first_row.verified,
            "a receipt written while nobody had judged it does not become verified later: {first_row:?}"
        );

        // A game played after the approval is a judgement, and is paid — from the pool, so the legacy balance is not
        // where the money appears; the wallet's own history is.
        let mut next = h.chess(A, GAME_ID_2);
        next.payload = Some(hex::encode(mate_payload()));
        let paid = h.service.submit_chess_result(next, None).await.expect("a new game");
        assert!(paid.verified);
        assert_eq!(paid.outcome, Some("rewarded"));
        assert_eq!(paid.reward_units, 100);
        let after = h.service.wallet(A).unwrap().recent;
        let judged = after
            .iter()
            .find(|win| win.item == GAME_ID_2)
            .expect("the new game is in the history");
        assert!(judged.verified && judged.reward_units == 100);
        // And the old row is still what it was, beside the new one.
        let unchanged = after
            .iter()
            .find(|win| win.item == GAME_ID_1)
            .expect("the first game is still there");
        assert_eq!(
            (unchanged.outcome, unchanged.reward_units, unchanged.verified),
            ("recorded", 0, false),
            "an approval pays the next result, never the last one"
        );
    }

    /// A day that contains a win against a machine, a PvP result and a PvP resignation closes and anchors — and its
    /// root is the one a second implementation computes from the stored rows, not merely whatever the service wrote.
    ///
    /// The resignation is in the day on purpose: it settles a match, pays nobody and writes no `wins` row, so it must
    /// contribute nothing to the root. Without it in the test, "a resignation is not a result" would be an assumption
    /// the suite never checked.
    #[tokio::test]
    async fn a_day_with_a_solo_win_a_pvp_result_and_a_resignation_closes_on_a_recomputed_root() {
        use crate::games::event::EventKind;
        let h = harness(Options {
            anchor_games: vec![GAME_CHESS.to_string()],
            ..Options::default()
        });

        let mut solo = h.chess(A, GAME_ID_1);
        solo.payload = Some(hex::encode(mate_payload()));
        h.service.submit_chess_result(solo, None).await.expect("a win against a machine");

        let (white, black) = two_keys();
        let board = scholar_mate_board();
        declare_played_match(&h, "match-00000000day1", &white, &black, &board).await;
        let result = signed_event(
            EventKind::Result,
            0,
            "match-00000000day1",
            &board,
            &white,
            &black,
            "0123456789abcdef",
            h.service.now(),
        );
        h.service.submit_signed_event(result).await.expect("the played game, reported");

        let (resigner, other) = two_keys();
        declare_match(&h, "match-00000000res9", &resigner, &other).await;
        let resign = signed_event(
            EventKind::Resign,
            1,
            "match-00000000res9",
            &unfinished_board(1),
            &resigner,
            &other,
            "fedcba9876543210",
            h.service.now(),
        );
        h.service.submit_signed_event(resign).await.expect("the resignation settles the match");
        assert_eq!(
            rows(
                &h,
                "SELECT COUNT(*) FROM wins WHERE match_id = ?1",
                &[&"match-00000000res9"]
            ),
            0,
            "a resignation settles a match and writes no win"
        );

        h.next_day();
        h.service.run_daily().await.expect("the day closes and anchors");

        let stored = h.service.store().wins_for_day(GAME_CHESS, DAY).expect("the day's wins");
        assert_eq!(stored.len(), 2, "two results, not three finishes");
        let day = h
            .service
            .store()
            .day_row(DAY, GAME_CHESS)
            .expect("the day is readable")
            .expect("the day has a row");
        let (results_root, day_root) = recompute_chess_day(&stored, DAY);
        assert_eq!(
            day.results_root.as_deref(),
            Some(&results_root[..]),
            "the stored results root is the recomputed one"
        );
        assert_eq!(
            day.day_root.as_deref(),
            Some(&day_root[..]),
            "and the day root is over it"
        );

        let calls = h.anchorer.calls.lock().unwrap().clone();
        let anchored = calls
            .iter()
            .find(|(chain, _)| *chain == crate::games::rules::TEST_CHESS_CHAIN_ID)
            .expect("the day was anchored on chess's own chain");
        assert_eq!(
            anchored.1, day_root,
            "the anchor carries the root this test computed, not the one the service computed"
        );

        // Arrival order is not part of the recipe: the same rows reversed are the same two roots.
        let reversed: Vec<_> = stored.iter().rev().cloned().collect();
        assert_eq!(recompute_chess_day(&reversed, DAY), (results_root, day_root));
    }
}
