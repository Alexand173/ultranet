//! Register an AppChain from a raw owner keypair — the harness counterpart of `appchain-cli register`.
//!
//! `appchain-cli` reads an encrypted key file, which is the right shape for a server that keeps an owner key at
//! rest. A *browser* owner has no such file: its key is derived from a recovery phrase inside the page and never
//! exists on disk in a format that tool understands. This example therefore takes the two hex halves of the pair,
//! signs exactly the transaction `appchain-cli` would sign (same `appchain_request_to_transaction`, same
//! `UltraBlockchain::create_transaction_message_for`, same version-5 preimage), and posts it to
//! `/api/appchain/tx`. The node verifies it like any other registration; nothing here is privileged.
//!
//! It exists so a local end-to-end rehearsal can have an AppChain whose owner is the browser wallet's key — the
//! only way to observe the games service checking a *real* signature against a *real* ledger entry. It is not a
//! production tool, it is not installed, and it never writes a key anywhere.
//!
//! ```text
//! cargo run --example appchain-register-raw -- \
//!     --wallet /tmp/portal-e2e/wallet.json --name "Portal Rehearsal" --node http://127.0.0.1:18081
//! ```

use serde_json::{json, Value};
use std::env;
use std::time::{SystemTime, UNIX_EPOCH};

use UltraNet::api::{appchain_request_to_transaction, AppChainOperation, AppChainTxRequest};
use UltraNet::appchain::ledger::{APPCHAIN_REGISTER_FEE, APPCHAIN_TX_VERSION};
use UltraNet::{QuantumKeyPair, UltraBlockchain};

fn flag(name: &str) -> Option<String> {
    let args: Vec<String> = env::args().skip(1).collect();
    args.iter()
        .position(|argument| argument == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

async fn get_json(client: &reqwest::Client, url: &str) -> Result<Value, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("cannot reach {url}: {error}"))?;
    response
        .json::<Value>()
        .await
        .map_err(|error| format!("{url} did not answer with JSON: {error}"))
}

async fn post_json(client: &reqwest::Client, url: &str, body: &Value) -> Result<Value, String> {
    let response = client
        .post(url)
        .json(body)
        .send()
        .await
        .map_err(|error| format!("cannot reach {url}: {error}"))?;
    response
        .json::<Value>()
        .await
        .map_err(|error| format!("{url} did not answer with JSON: {error}"))
}

fn main() {
    if let Err(error) = run() {
        eprintln!("appchain-register-raw: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let wallet_path = flag("--wallet").ok_or("--wallet <json with publicKey and secretKey> is required")?;
    let name = flag("--name").ok_or("--name <chain name> is required")?;
    let node = flag("--node")
        .unwrap_or_else(|| "http://127.0.0.1:18081".to_string())
        .trim_end_matches('/')
        .to_string();

    let text = std::fs::read_to_string(&wallet_path)
        .map_err(|error| format!("cannot read {wallet_path}: {error}"))?;
    let wallet: Value = serde_json::from_str(&text).map_err(|error| format!("{wallet_path}: {error}"))?;
    let field = |key: &str| -> Result<Vec<u8>, String> {
        let hex_text = wallet[key]
            .as_str()
            .ok_or_else(|| format!("{wallet_path} has no \"{key}\""))?;
        hex::decode(hex_text).map_err(|_| format!("\"{key}\" in {wallet_path} is not hex"))
    };
    let pair = QuantumKeyPair {
        public_key: field("publicKey")?,
        secret_key: field("secretKey")?,
        key_id: [0; 32],
        created_at: 0,
        version: 1,
    };
    let address = QuantumKeyPair::address_from_public_key(&pair.public_key);

    let runtime = tokio::runtime::Runtime::new().map_err(|error| error.to_string())?;
    let client = reqwest::Client::new();

    let terms = runtime.block_on(get_json(&client, &format!("{node}/api/appchain/ledger")))?;
    let fee = terms["terms"]["register_fee_base_units"]
        .as_u64()
        .unwrap_or(APPCHAIN_REGISTER_FEE);

    let account = runtime.block_on(get_json(&client, &format!("{node}/api/account/{address}")))?;
    let nonce = account["data"]["nonce"].as_u64().unwrap_or(0);

    let mut nullifier = vec![0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut nullifier);
    let mut request = AppChainTxRequest {
        sender: address.clone(),
        sender_public_key: pair.public_key.clone(),
        nonce,
        timestamp: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0),
        nullifier,
        fee,
        signature: vec![],
        version: APPCHAIN_TX_VERSION,
        operation: AppChainOperation::Register { name: name.clone() },
    };

    // The same two functions the node verifies with, so this cannot drift from the wire format.
    let transaction =
        appchain_request_to_transaction(&request).map_err(|error| format!("request rejected: {error}"))?;
    let message = UltraBlockchain::create_transaction_message_for(&transaction);
    request.signature = pair.sign(&message);

    let body = serde_json::to_value(&request).map_err(|error| error.to_string())?;
    let response = runtime.block_on(post_json(&client, &format!("{node}/api/appchain/tx"), &body))?;

    if response["success"] != json!(true) {
        return Err(response["message"]
            .as_str()
            .unwrap_or("the node rejected the transaction")
            .to_string());
    }
    println!(
        "registered {name:?} for {address} — pending a block, hash {}",
        response["data"]["hash"].as_str().unwrap_or("")
    );
    Ok(())
}
