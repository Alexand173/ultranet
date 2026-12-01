//! The developer's side of "add a game": prove you own an address, get a game id and an API key.
//!
//! ```text
//! ultranet-game-dev address     --key owner.json
//! ultranet-game-dev register    --key owner.json --id my-game --name "My Game" [--api <base url>]
//! ultranet-game-dev catalog-register --key owner.json --chain <id> --name "..." [--description "..."]
//! ultranet-game-dev rotate-key  --key owner.json --id my-game                    [--api <base url>]
//! ultranet-game-dev probe-key   --master <credential file> --id <game id>
//! ultranet-game-dev deploy      --key owner.json --chain <id> --id <32 hex> --category <genre>
//!                               [--hosting owner_hosted --endpoint https://…] [--token none]
//!                               [--api <base url>]
//! ultranet-game-dev publish     --key owner.json --chain <id> --id <32 hex> [--withdraw] [--api <base url>]
//! ```
//!
//! `catalog-register`, `deploy` and `publish` are the three steps that put a game in the catalog:
//! `catalog-register` creates the record and prints the id the service assigns, `deploy` says where the
//! game runs and what it costs, `publish` says whether players may see it. All three are signed with the v2
//! admin digest (`catalog::config_digest`) by the AppChain owner's own key, on this machine. The service
//! checks the signer against the ledger's current owner of that chain, so this tool cannot publish a game
//! on a chain whose owner key it does not hold — and it never sends a secret to do it.
//!
//! `owner.json` is the wallet key file (`{"public_key":"<hex>","secret_key":"<hex>"}`, as written by
//! `ultranet-faucet keygen --output owner.json`). The secret key never leaves this machine: it signs a
//! short message locally, and only the public key and the signature are sent. The address that owns the
//! game is the hash of the public key, so the game can only ever be owned by the key that signed.
//! The API key the server returns is printed once; save it, because only its hash is kept.
//!
//! `probe-key` prints the shared secret for one game's owner-hosted endpoint. It is derived from the games
//! service's master credential, not stored per game, so the platform never keeps a copy at rest. The owner
//! stores it as a server credential and uses it to verify the platform's health probes and to sign
//! availability reports; see `docs/GAMES_MARKETPLACE_CONTRACT.md`. It is a secret: it goes to stdout, never
//! to a log, and never into a repository.

use std::{env, fs, path::Path, time::Duration};
use zeroize::Zeroizing;
use UltraNet::games::{
    catalog,
    hosting,
    ownership::{proof_digest, ACTION_REGISTER, ACTION_ROTATE_KEY},
    peer,
};
use UltraNet::QuantumKeyPair;

const DEFAULT_API: &str = "https://api.ultranetwork.cc";

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("address") => address(&args[1..]),
        Some("register") => register(&args[1..]).await,
        Some("rotate-key") => rotate(&args[1..]).await,
        Some("catalog-register") => catalog_register(&args[1..]).await,
        Some("deploy") => deploy(&args[1..]).await,
        Some("publish") => publish(&args[1..]).await,
        Some("probe-key") => probe_key(&args[1..]),
        _ => Err("use address, register, rotate-key, catalog-register, deploy, publish or probe-key (see the header of this file)".into()),
    };
    if let Err(error) = result {
        eprintln!("ultranet-game-dev: {error}");
        std::process::exit(1);
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn load_key(args: &[String]) -> Result<QuantumKeyPair, String> {
    let path = flag(args, "--key").ok_or("--key <owner.json> is required")?;
    let text = Zeroizing::new(
        fs::read_to_string(Path::new(&path)).map_err(|e| format!("cannot read {path}: {e}"))?,
    );
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{path} is not valid JSON: {e}"))?;
    let field = |name: &str| -> Result<Vec<u8>, String> {
        let hex_text = value[name]
            .as_str()
            .ok_or_else(|| format!("{path} has no \"{name}\""))?;
        hex::decode(hex_text).map_err(|_| format!("\"{name}\" in {path} is not hex"))
    };
    let pair = QuantumKeyPair {
        public_key: field("public_key")?,
        secret_key: field("secret_key")?,
        key_id: [0; 32],
        created_at: 0,
        version: 1,
    };
    // Prove the pair is whole before trusting it: a mismatched key would sign proofs nobody accepts.
    let probe = pair.sign(b"ultranet-game-dev self-check");
    if !QuantumKeyPair::verify(&pair.public_key, b"ultranet-game-dev self-check", &probe) {
        return Err(format!("the public and secret keys in {path} do not match"));
    }
    Ok(pair)
}

/// Print the per-game secret an owner-hosted game uses to verify UltraNet's probes and to sign its own
/// availability reports. Derived, so this prints the same value the service computes — and the same value
/// for nobody else's game.
fn probe_key(args: &[String]) -> Result<(), String> {
    let path = flag(args, "--master").ok_or("--master <master credential file> is required")?;
    let id = flag(args, "--id").ok_or("--id <game id> is required")?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err("--id must be the 32 lowercase hex characters of a game id".into());
    }
    let raw = Zeroizing::new(
        fs::read(Path::new(&path)).map_err(|e| format!("cannot read {path}: {e}"))?,
    );
    // The service strips a trailing newline from a credential file; do the same or the key would differ.
    let end = raw.iter().rposition(|byte| *byte != b'\n' && *byte != b'\r').map(|at| at + 1).unwrap_or(0);
    let secret = &raw[..end];
    if secret.len() < peer::MIN_SECRET_BYTES {
        return Err(format!(
            "{path} holds {} bytes; a probe master key must be at least {}",
            secret.len(),
            peer::MIN_SECRET_BYTES
        ));
    }
    println!("{}", hosting::probe_key_hex(secret, &id));
    eprintln!(
        "ultranet-game-dev: probe key for game {id}. This is a shared secret: store it as a credential on the game's own server, never in a repository or a log."
    );
    Ok(())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn address(args: &[String]) -> Result<(), String> {
    println!("{}", load_key(args)?.address());
    Ok(())
}

async fn post(url: &str, body: serde_json::Value) -> Result<serde_json::Value, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("cannot reach {url}: {e}"))?;
    let status = response.status();
    let reply: serde_json::Value = response.json().await.unwrap_or(serde_json::Value::Null);
    if !status.is_success() {
        let message = reply["error"]["message"]
            .as_str()
            .or_else(|| reply["message"].as_str())
            .unwrap_or("no message");
        let code = reply["error"]["code"]
            .as_str()
            .or_else(|| reply["code"].as_str())
            .unwrap_or("error");
        return Err(format!("the server refused it ({status}, {code}): {message}"));
    }
    Ok(reply)
}

fn print_result(reply: &serde_json::Value) {
    println!("game:    {}", reply["game"]["id"].as_str().unwrap_or("?"));
    println!("owner:   {}", reply["game"]["owner"].as_str().unwrap_or("?"));
    println!("status:  {}", reply["game"]["status"].as_str().unwrap_or("?"));
    println!();
    println!("API key (shown once; keep it on your server, never in an app or web page):");
    println!("{}", reply["api_key"].as_str().unwrap_or("?"));
}

/// The catalog answers with the game record itself (`game_id`, `status`, `hosting_model`, …), which is a
/// different shape from the Records registry's reply that `print_result` was written for. Printing the
/// fields a developer needs, rather than a placeholder, is the difference between a usable tool and one
/// that looks like it failed.
fn print_catalog_game(reply: &serde_json::Value) {
    let text = |key: &str| reply[key].as_str().unwrap_or("-").to_string();
    let published = reply["published_at"]
        .as_u64()
        .map(|at| format!("published (unix {at})"))
        .unwrap_or_else(|| "not published".to_string());
    println!("game:      {}", text("game_id"));
    println!("chain:     #{}", reply["chain_id"].as_u64().unwrap_or(0));
    println!("name:      {}", text("name"));
    println!("status:    {}", text("status"));
    println!("hosting:   {}{}", text("hosting_model"),
        reply["endpoint"].as_str().map(|url| format!(" at {url}")).unwrap_or_default());
    println!("genre:     {} · ULTRA {}", text("category"), text("token_model"));
    println!("catalog:   {published}");
}

async fn register(args: &[String]) -> Result<(), String> {
    let pair = load_key(args)?;
    let id = flag(args, "--id").ok_or("--id is required")?;
    let name = flag(args, "--name").ok_or("--name is required")?.trim().to_string();
    let api = flag(args, "--api").unwrap_or_else(|| DEFAULT_API.into());
    let timestamp = now();
    let signature = pair.sign(&proof_digest(ACTION_REGISTER, &id, &name, timestamp));
    let reply = post(
        &format!("{}/api/games/g", api.trim_end_matches('/')),
        serde_json::json!({
            "id": id, "name": name, "public_key": hex::encode(&pair.public_key),
            "timestamp": timestamp, "signature": hex::encode(signature),
        }),
    )
    .await?;
    print_result(&reply);
    println!("\nYour game starts in the sandbox: private, unanchored. The operator promotes it.");
    Ok(())
}

async fn rotate(args: &[String]) -> Result<(), String> {
    let pair = load_key(args)?;
    let id = flag(args, "--id").ok_or("--id is required")?;
    let api = flag(args, "--api").unwrap_or_else(|| DEFAULT_API.into());
    let timestamp = now();
    let signature = pair.sign(&proof_digest(ACTION_ROTATE_KEY, &id, "", timestamp));
    let reply = post(
        &format!("{}/api/games/g/{id}/rotate-key", api.trim_end_matches('/')),
        serde_json::json!({
            "public_key": hex::encode(&pair.public_key),
            "timestamp": timestamp, "signature": hex::encode(signature),
        }),
    )
    .await?;
    print_result(&reply);
    println!("\nThe old key no longer works.");
    Ok(())
}

// --- the catalog: where it runs, what it costs, whether it is offered ---------------------------------

/// The closed sets the service accepts. Repeated here so a developer is told before signing, rather than
/// after the server refuses a request whose signature was already spent.
const HOSTING_MODELS: &[&str] = &["ultranet_hosted", "owner_hosted"];
const CATEGORIES: &[&str] = &[
    "action", "puzzle", "board", "strategy", "sports", "racing", "card", "casual", "other",
];
const TOKEN_MODELS: &[&str] = &["none", "entry", "reward", "entry_and_reward"];

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

/// The catalog's id is 32 lowercase hex characters, and it is not a name: a name can change, an id cannot.
fn game_id_arg(args: &[String]) -> Result<String, String> {
    let id = flag(args, "--id").ok_or("--id <32 lowercase hex characters> is required")?;
    let well_formed = id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !well_formed {
        return Err(format!(
            "--id must be the 32 lowercase hex characters of a catalog game id, not a name: got {id:?}"
        ));
    }
    Ok(id)
}

/// The chain the game was registered on. The service recomputes the digest with the chain id it has on
/// record, so a wrong value here fails closed as an invalid proof rather than publishing to another chain.
fn chain_arg(args: &[String]) -> Result<u32, String> {
    let raw = flag(args, "--chain").ok_or(
        "--chain <AppChain id> is required: the proof is signed for the chain that owns the game",
    )?;
    let chain: u32 = raw
        .trim()
        .parse()
        .map_err(|_| "--chain must be an AppChain id (an unsigned integer)".to_string())?;
    if chain == 0 {
        return Err("--chain must be the AppChain the game was registered on, not 0".into());
    }
    Ok(chain)
}

fn fresh_nonce() -> String {
    let mut bytes = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
    hex::encode(bytes)
}

/// The body `POST /api/games/catalog/{id}/deployment` expects, signed over the v2 digest.
///
/// Pure, so the test below can prove the bytes this CLI signs are the bytes the service verifies. The
/// owner-hosted rules are checked here as well as on the server: an `http` endpoint is refused before it is
/// signed, because the page would send a player to it from a browser.
fn deployment_body(
    pair: &QuantumKeyPair,
    chain: u32,
    game_id: &str,
    hosting: &str,
    endpoint: Option<&str>,
    category: &str,
    token: &str,
    timestamp: u64,
) -> Result<serde_json::Value, String> {
    if !HOSTING_MODELS.contains(&hosting) {
        return Err(format!(
            "--hosting must be one of {} (got {hosting:?})",
            HOSTING_MODELS.join(", ")
        ));
    }
    if !CATEGORIES.contains(&category) {
        return Err(format!(
            "--category must be one of {} (got {category:?})",
            CATEGORIES.join(", ")
        ));
    }
    if !TOKEN_MODELS.contains(&token) {
        return Err(format!(
            "--token must be one of {} (got {token:?})",
            TOKEN_MODELS.join(", ")
        ));
    }
    let endpoint = endpoint.map(str::trim).filter(|value| !value.is_empty());
    match (hosting, endpoint) {
        ("owner_hosted", None) => {
            return Err("--endpoint https://… is required for an owner-hosted game".into())
        }
        ("owner_hosted", Some(url)) if !url.starts_with("https://") => {
            return Err("--endpoint must be an https:// URL: a player is sent there from a browser".into())
        }
        ("owner_hosted", Some(url)) if url.len() > 300 => {
            return Err("--endpoint is longer than the 300 characters the service accepts".into())
        }
        ("ultranet_hosted", Some(_)) => {
            return Err("an UltraNet-hosted game has no endpoint: drop --endpoint".into())
        }
        _ => {}
    }
    let nonce = fresh_nonce();
    let digest = catalog::config_digest(
        "configure",
        chain,
        game_id,
        hosting,
        endpoint.unwrap_or(""),
        category,
        token,
        "",
        &nonce,
        timestamp,
    );
    Ok(serde_json::json!({
        "nonce": nonce,
        "hosting_model": hosting,
        "endpoint": endpoint,
        "category": category,
        "token_model": token,
        "timestamp": timestamp,
        "public_key": hex::encode(&pair.public_key),
        "signature": hex::encode(pair.sign(&digest)),
    }))
}

/// The body `POST /api/games/catalog/{id}/publish` expects. The deployment fields are signed as empty
/// strings, because the service reads them from the record it already holds rather than from this request.
fn publish_body(
    pair: &QuantumKeyPair,
    chain: u32,
    game_id: &str,
    published: bool,
    timestamp: u64,
) -> serde_json::Value {
    let nonce = fresh_nonce();
    let digest = catalog::config_digest(
        "publish",
        chain,
        game_id,
        "",
        "",
        "",
        "",
        if published { "true" } else { "false" },
        &nonce,
        timestamp,
    );
    serde_json::json!({
        "nonce": nonce,
        "published": published,
        "timestamp": timestamp,
        "public_key": hex::encode(&pair.public_key),
        "signature": hex::encode(pair.sign(&digest)),
    })
}

/// The v1 digest body `POST /api/games/catalog` expects: this is the *catalog*, not the Records registry,
/// and the game id does not exist yet — the service derives it and returns it.
fn catalog_register_body(
    pair: &QuantumKeyPair,
    chain: u32,
    name: &str,
    description: &str,
    timestamp: u64,
) -> Result<serde_json::Value, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("--name must not be empty: a catalog listing is identified by it".into());
    }
    if name.chars().count() > catalog::NAME_MAX_CHARS {
        return Err(format!(
            "--name is longer than the {} characters a listing allows",
            catalog::NAME_MAX_CHARS
        ));
    }
    if description.chars().count() > catalog::DESCRIPTION_MAX_CHARS {
        return Err(format!(
            "--description is longer than the {} characters a listing allows",
            catalog::DESCRIPTION_MAX_CHARS
        ));
    }
    let nonce = fresh_nonce();
    let digest = catalog::admin_digest(
        catalog::ACTION_REGISTER,
        chain,
        "",
        name,
        description,
        "",
        &nonce,
        timestamp,
    );
    Ok(serde_json::json!({
        "nonce": nonce,
        "chain_id": chain,
        "name": name,
        "description": description,
        "timestamp": timestamp,
        "public_key": hex::encode(&pair.public_key),
        "signature": hex::encode(pair.sign(&digest)),
    }))
}

async fn catalog_register(args: &[String]) -> Result<(), String> {
    let pair = load_key(args)?;
    let chain = chain_arg(args)?;
    let name = flag(args, "--name").ok_or("--name \"…\" is required")?;
    let description = flag(args, "--description").unwrap_or_default();
    let api = flag(args, "--api")
        .unwrap_or_else(|| DEFAULT_API.into())
        .trim_end_matches('/')
        .to_string();
    let body = catalog_register_body(&pair, chain, &name, &description, now())?;
    println!("registering {name:?} on AppChain #{chain}");
    println!("  POST {api}/api/games/catalog (signed here; the secret key never leaves this machine)");
    let reply = post(&format!("{api}/api/games/catalog"), body).await?;
    print_catalog_game(&reply);
    let id = reply["game_id"].as_str().unwrap_or("<the id above>");
    println!(
        "\nRegistered, not published: the catalog does not list it yet. Next:\n  \
ultranet-game-dev deploy  --key <owner.json> --chain {chain} --id {id} --category <genre>\n  \
ultranet-game-dev publish --key <owner.json> --chain {chain} --id {id}"
    );
    Ok(())
}

async fn deploy(args: &[String]) -> Result<(), String> {
    let pair = load_key(args)?;
    let id = game_id_arg(args)?;
    let chain = chain_arg(args)?;
    let hosting = flag(args, "--hosting").unwrap_or_else(|| "ultranet_hosted".into());
    let endpoint = flag(args, "--endpoint");
    let category = flag(args, "--category")
        .ok_or("--category is required: a catalog page files every game by genre")?;
    let token = flag(args, "--token").unwrap_or_else(|| "none".into());
    let api = flag(args, "--api")
        .unwrap_or_else(|| DEFAULT_API.into())
        .trim_end_matches('/')
        .to_string();
    let body = deployment_body(&pair, chain, &id, &hosting, endpoint.as_deref(), &category, &token, now())?;
    println!("configuring {id} on AppChain #{chain}");
    println!("  hosting {hosting}{} · {category} · ULTRA {token}",
        endpoint.as_deref().map(|url| format!(" at {url}")).unwrap_or_default());
    println!("  POST {api}/api/games/catalog/{id}/deployment (signed here; the secret key never leaves this machine)");
    let reply = post(&format!("{api}/api/games/catalog/{id}/deployment"), body).await?;
    print_catalog_game(&reply);
    println!(
        "\nNext: `ultranet-game-dev publish --key <owner.json> --chain {chain} --id {id}`.\n\
A game that declares any ULTRA usage is refused at publication until an approved verifier judges its\n\
results, so `--token none` is the only model that can go live today."
    );
    Ok(())
}

async fn publish(args: &[String]) -> Result<(), String> {
    let pair = load_key(args)?;
    let id = game_id_arg(args)?;
    let chain = chain_arg(args)?;
    let withdraw = has(args, "--withdraw");
    let api = flag(args, "--api")
        .unwrap_or_else(|| DEFAULT_API.into())
        .trim_end_matches('/')
        .to_string();
    let published = !withdraw;
    let body = publish_body(&pair, chain, &id, published, now());
    println!(
        "{} {id} (AppChain #{chain})",
        if published { "publishing" } else { "withdrawing" }
    );
    println!("  POST {api}/api/games/catalog/{id}/publish");
    let reply = post(&format!("{api}/api/games/catalog/{id}/publish"), body).await?;
    print_catalog_game(&reply);
    if published {
        println!(
            "\nIt is now in the public catalog: GET {api}/api/games/explore. Withdrawing it again is the\n\
same command with --withdraw."
        );
    } else {
        println!("\nIt is no longer offered. The record is kept, so it can be published again.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    // Imported here rather than at the top of the file: the binary itself never submits a verifier, so this is a
    // test-only dependency on the registry's own digest functions.
    use UltraNet::games::verifier;

    const GAME: &str = "0123456789abcdef0123456789abcdef";
    const WHEN: u64 = 1_764_000_000;

    /// The point of the whole file: what this tool signs is what the service verifies. Recomputing the
    /// digest independently and checking the signature with `catalog`'s own verifier is the only way to
    /// know the two halves will not drift apart.
    #[test]
    fn a_deployment_the_cli_signs_verifies_against_the_services_own_rule() {
        let pair = QuantumKeyPair::generate();
        let body = deployment_body(
            &pair,
            7,
            GAME,
            "owner_hosted",
            Some("https://play.example.com"),
            "racing",
            "none",
            WHEN,
        )
        .expect("a valid deployment");
        let digest = catalog::config_digest(
            "configure",
            7,
            GAME,
            "owner_hosted",
            "https://play.example.com",
            "racing",
            "none",
            "",
            body["nonce"].as_str().unwrap(),
            WHEN,
        );
        let signer = catalog::verify_admin_signature(
            &digest,
            body["public_key"].as_str().unwrap(),
            body["signature"].as_str().unwrap(),
        )
        .expect("the service must accept this signature");
        assert_eq!(signer, pair.address(), "the signature must be the owner's");
        // The body must carry exactly the fields the handler's `deny_unknown_fields` struct declares.
        let mut keys = body.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        keys.sort();
        assert_eq!(
            keys,
            vec!["category", "endpoint", "hosting_model", "nonce", "public_key", "signature", "timestamp", "token_model"]
        );
    }

    #[test]
    fn a_publication_the_cli_signs_verifies_and_signs_the_deployment_fields_empty() {
        let pair = QuantumKeyPair::generate();
        for published in [true, false] {
            let body = publish_body(&pair, 3, GAME, published, WHEN);
            let digest = catalog::config_digest(
                "publish",
                3,
                GAME,
                "",
                "",
                "",
                "",
                if published { "true" } else { "false" },
                body["nonce"].as_str().unwrap(),
                WHEN,
            );
            assert_eq!(
                catalog::verify_admin_signature(
                    &digest,
                    body["public_key"].as_str().unwrap(),
                    body["signature"].as_str().unwrap()
                )
                .unwrap(),
                pair.address()
            );
            // A signature for one direction must not verify the other.
            let other = catalog::config_digest(
                "publish",
                3,
                GAME,
                "",
                "",
                "",
                "",
                if published { "false" } else { "true" },
                body["nonce"].as_str().unwrap(),
                WHEN,
            );
            assert!(
                catalog::verify_admin_signature(
                    &other,
                    body["public_key"].as_str().unwrap(),
                    body["signature"].as_str().unwrap()
                )
                .is_err(),
                "publishing and withdrawing must not share a signature"
            );
        }
    }

    /// Registration is the v1 digest and the deployment is v2: two domains on purpose, so a signature for
    /// one shape can never verify against the other. This pins both directions of that separation.
    #[test]
    fn a_catalog_registration_signs_the_v1_digest_and_not_the_v2_one() {
        let pair = QuantumKeyPair::generate();
        let body = catalog_register_body(&pair, 2, "  Skyline  ", "Race a paper plane.", WHEN).unwrap();
        assert_eq!(body["name"], "Skyline", "the name is trimmed before it is signed");
        assert_eq!(body["chain_id"], 2);
        let digest = catalog::admin_digest(
            catalog::ACTION_REGISTER,
            2,
            "",
            "Skyline",
            "Race a paper plane.",
            "",
            body["nonce"].as_str().unwrap(),
            WHEN,
        );
        assert_eq!(
            catalog::verify_admin_signature(
                &digest,
                body["public_key"].as_str().unwrap(),
                body["signature"].as_str().unwrap()
            )
            .unwrap(),
            pair.address()
        );
        // The same nonce and time under the v2 domain must not verify.
        let wrong_domain = catalog::config_digest(
            catalog::ACTION_REGISTER,
            2,
            "",
            "",
            "",
            "",
            "",
            "",
            body["nonce"].as_str().unwrap(),
            WHEN,
        );
        assert!(catalog::verify_admin_signature(
            &wrong_domain,
            body["public_key"].as_str().unwrap(),
            body["signature"].as_str().unwrap()
        )
        .is_err());
        // A name is required and bounded.
        assert!(catalog_register_body(&pair, 2, "   ", "", WHEN).is_err());
        assert!(catalog_register_body(&pair, 2, &"n".repeat(catalog::NAME_MAX_CHARS + 1), "", WHEN).is_err());
    }

    #[test]
    fn every_value_a_deployment_could_get_wrong_is_refused_before_it_is_signed() {
        let pair = QuantumKeyPair::generate();
        let call = |hosting: &str, endpoint: Option<&str>, category: &str, token: &str| {
            deployment_body(&pair, 1, GAME, hosting, endpoint, category, token, WHEN)
        };
        assert!(call("owner_hosted", Some("https://ok.example"), "racing", "none").is_ok());
        assert!(call("ultranet_hosted", None, "puzzle", "none").is_ok());
        // An owner-hosted game without a public https endpoint cannot be offered.
        assert!(call("owner_hosted", None, "racing", "none").unwrap_err().contains("--endpoint"));
        assert!(call("owner_hosted", Some("http://plain.example"), "racing", "none").unwrap_err().contains("https"));
        assert!(call("owner_hosted", Some("   "), "racing", "none").unwrap_err().contains("--endpoint"));
        // And a game we host has no endpoint at all.
        assert!(call("ultranet_hosted", Some("https://ok.example"), "racing", "none")
            .unwrap_err()
            .contains("drop --endpoint"));
        // Values outside the closed sets are named back to the caller.
        assert!(call("cloud_hosted", None, "racing", "none").unwrap_err().contains("--hosting"));
        assert!(call("ultranet_hosted", None, "shooter", "none").unwrap_err().contains("--category"));
        assert!(call("ultranet_hosted", None, "racing", "cash").unwrap_err().contains("--token"));
    }

    #[test]
    fn the_arguments_that_identify_a_game_are_checked_not_guessed() {
        let args = |value: &[&str]| value.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(game_id_arg(&args(&["--id", GAME])).is_ok());
        for bad in ["--id my-game", &format!("--id {}", "A".repeat(32)), &format!("--id {}", "0".repeat(31))] {
            assert!(game_id_arg(&args(&bad.split(' ').collect::<Vec<_>>())).is_err(), "{bad}");
        }
        assert!(chain_arg(&args(&["--chain", "3"])).unwrap() == 3);
        assert!(chain_arg(&args(&["--chain", "0"])).unwrap_err().contains("not 0"));
        assert!(chain_arg(&args(&["--chain", "one"])).is_err());
        assert!(chain_arg(&args(&[])).unwrap_err().contains("--chain"));
    }

    /// The digests a **browser** signs, pinned to the service's own functions.
    ///
    /// `website/src/lib/games-admin.ts` builds the same bytes from a TypeScript transcription, and its tests pin
    /// these exact constants; they were produced by a third, independent Python transcription of `catalog.rs`
    /// and `verifier.rs`. Three implementations agreeing on one byte string is the property that matters: the
    /// portal signs with the browser's key, and the service verifies with these functions, so a drift anywhere in
    /// the chain shows up here rather than as a `proof_invalid` a developer cannot diagnose.
    #[test]
    fn the_digests_the_developer_portal_signs_are_the_ones_the_service_verifies() {
        const PORTAL_NONCE: &str = "0123456789abcdef0123456789abcdef";
        const PORTAL_TS: u64 = 1_764_000_000;

        assert_eq!(
            hex::encode(catalog::admin_digest(
                catalog::ACTION_REGISTER,
                7,
                "",
                "Neon Drift",
                "Racing on the AppChain",
                "",
                PORTAL_NONCE,
                PORTAL_TS
            )),
            "490adbb294683715894da041358e8f4296a09ae51015922095485667466db65b"
        );
        assert_eq!(
            hex::encode(catalog::admin_digest(
                catalog::ACTION_UPDATE,
                7,
                GAME,
                "Neon Drift",
                "Racing on the AppChain",
                "",
                PORTAL_NONCE,
                PORTAL_TS
            )),
            "5e786d87e945897248b43b77e8990b1e6349fa3d1ed21cef6e7b5c0763179798"
        );
        assert_eq!(
            hex::encode(catalog::config_digest(
                "configure",
                7,
                GAME,
                "owner_hosted",
                "https://play.example.com",
                "racing",
                "none",
                "",
                PORTAL_NONCE,
                PORTAL_TS
            )),
            "2e70dd2ea5f139e0322fbfed0b8d169ccf72a0d0109c18e4b5f694b8978d96ae"
        );
        assert_eq!(
            hex::encode(catalog::config_digest(
                "publish", 7, GAME, "", "", "", "", "true", PORTAL_NONCE, PORTAL_TS
            )),
            "4c00e1b075ccfee40e3d7203cd6e5f6d36e5c77578f15cc53d637c9a33b70875"
        );

        // The verifier submission: two vectors whose hashes are SHA3 over the bytes they commit to.
        let alpha_input: Vec<u8> = (0u8..32).collect();
        let alpha_output: Vec<u8> = (0u8..38).collect();
        let beta_input: Vec<u8> = (1u8..33).collect();
        let beta_output: Vec<u8> = (38u8..76).collect();
        let vectors = vec![
            verifier::TestVector {
                name: "alpha".into(),
                input_hash: UltraNet::games::verifier::sha3(&alpha_input),
                expected_output_hash: UltraNet::games::verifier::sha3(&alpha_output),
                input: Some(alpha_input.clone()),
                expected_output: Some(alpha_output),
            },
            verifier::TestVector {
                name: "beta".into(),
                input_hash: UltraNet::games::verifier::sha3(&beta_input),
                expected_output_hash: UltraNet::games::verifier::sha3(&beta_output),
                input: Some(beta_input.clone()),
                expected_output: Some(beta_output),
            },
        ];
        let commitment = verifier::vectors_hash(&vectors);
        assert_eq!(
            hex::encode(commitment),
            "1fb5d18adf260e9e615ef06e78a5c0652da44a5930e2d2dcdffb44edd0614a94"
        );
        let module_hash = UltraNet::games::verifier::sha3(&alpha_input);
        let digest = verifier::submit_digest(&verifier::SignedSubmission {
            action: verifier::ACTION_SUBMIT,
            game_id: GAME,
            chain_id: 7,
            version: 1,
            module_hash: &module_hash,
            abi_version: 1,
            class: verifier::VerifierClass::Replay,
            input_schema: "result/v1",
            output_schema: "outcome/v1",
            limits: verifier::Limits {
                fuel: 10_000_000,
                memory_pages: 16,
                max_input_bytes: 4096,
                max_run_ms: 2000,
            },
            test_vectors_hash: &commitment,
            nonce: PORTAL_NONCE,
            timestamp: PORTAL_TS,
        });
        assert_eq!(
            hex::encode(digest),
            "60a67d35d70a4203e5f28509fd120edd07fc911ec59983685601ed26d2b94ab5"
        );
    }
}
