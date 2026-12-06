//! UltraChess's universal verifier, as a Games adapter module.
//!
//! The engine below is **the same `src/chess/mod.rs` the service and the host intake already use** — included by
//! path, not copied — so there is one set of Chess rules in the world. This crate only adds the adapter ABI
//! (`src/games/adapter.rs`): a fixed input buffer, a 38-byte verdict, and no imports at all, because the runtime
//! refuses a module that can reach the clock, the network or a random number generator.
//!
//! The engine reads the same canonical bytes the host reads. `chess::verify_canonical` is the single entry point in
//! both places, so a divergence between host and module would have to be a divergence inside one function.
//!
//! # Payload
//!
//! Little-endian, at most `4 096` bytes — the host's `RuntimeLimits::max_payload_bytes` — which is enough for the
//! 600-ply ceiling plus its header:
//!
//! ```text
//!  0..1    u8     payload version = 1
//!  1..5    u32    expected chain id — the chain the submission is for
//!  5..6    u8     claimed result   (0 none, 1 player win, 2 opponent win, 3 draw)
//!  6..8    u16    claimed plies
//!  8..12   u32    envelope length
//! 12..     [..]   the canonical `chess/v1` envelope:
//!                 "chess/v1" ‖ u8 format ‖ u32 chain ‖ u8 mode ‖ player[32]
//!                 ‖ u16 fen_len ‖ start FEN ‖ u16 count ‖ count × { u8 from, u8 to, u8 promo }
//! ```
//!
//! # Verdict
//!
//! ```text
//! u8 abi_version (1) ‖ u8 outcome ‖ u32le score ‖ 32-byte digest
//! outcome  0 invalid — the evidence was refused, or the claim did not hold
//!          1 win, 2 loss, 3 tie — the replay's own finding, once the claim agrees with it
//! score    the plies actually replayed
//! digest   chess::state_digest over the final position, the outcome and the plies
//! ```
//!
//! A claim that the replay contradicts is reported as `invalid`, never as the outcome the referee found: the module
//! must not hand the host a win the phone did not earn. What it does report, it commits to with the digest, and the
//! host recomputes that digest itself before it believes anything.
//!
//! What this does not do: it does not decide whether a verified win is worth anything. That is the reward path, and
//! it is gated on this module's hash being approved for the game — not on the module's own opinion.

#[path = "../../../src/chess/mod.rs"]
mod chess;

const ABI_VERSION: i32 = 1;
/// `u8 abi_version ‖ player[32] ‖ u32le payload_len ‖ payload`, with the payload held to the host's own ceiling.
const INPUT_BYTES: usize = 1 + 32 + 4 + 4_096;
const OUTPUT_BYTES: usize = 38;

const OUTCOME_INVALID: u8 = 0;
const OUTCOME_WIN: u8 = 1;
const OUTCOME_LOSS: u8 = 2;
const OUTCOME_TIE: u8 = 3;

/// The host writes the request here. The address is exported, so the runtime never guesses it.
static mut INPUT: [u8; INPUT_BYTES] = [0; INPUT_BYTES];
/// The host reads the verdict from here.
static mut OUTPUT: [u8; OUTPUT_BYTES] = [0; OUTPUT_BYTES];

#[no_mangle]
pub extern "C" fn adapter_abi_version() -> i32 {
    ABI_VERSION
}

#[no_mangle]
pub extern "C" fn input_buffer() -> i32 {
    core::ptr::addr_of!(INPUT) as i32
}

#[no_mangle]
pub extern "C" fn input_capacity() -> i32 {
    INPUT_BYTES as i32
}

#[no_mangle]
pub extern "C" fn output_buffer() -> i32 {
    core::ptr::addr_of!(OUTPUT) as i32
}

/// The host passes the exact byte length it wrote: `1 + 32 + 4 + payload`.
#[no_mangle]
pub extern "C" fn adapter_run(length: i32) -> i32 {
    let length = length.max(0) as usize;
    if length > INPUT_BYTES {
        return -1;
    }
    // SAFETY: the host wrote exactly `length` bytes at this address, and this module is single-run
    // (the runtime builds a fresh instance per run), so nothing else aliases the buffer.
    let input =
        unsafe { core::slice::from_raw_parts(core::ptr::addr_of!(INPUT) as *const u8, length) };
    let (outcome, score, digest) = judge(input);
    let out = unsafe {
        core::slice::from_raw_parts_mut(core::ptr::addr_of_mut!(OUTPUT) as *mut u8, OUTPUT_BYTES)
    };
    out[0] = ABI_VERSION as u8;
    out[1] = outcome;
    out[2..6].copy_from_slice(&score.to_le_bytes());
    out[6..38].copy_from_slice(&digest);
    OUTPUT_BYTES as i32
}

/// `abi(1) ‖ player(32) ‖ payload_len u32le ‖ payload`.
fn judge(input: &[u8]) -> (u8, u32, [u8; 32]) {
    const PREFIX: usize = 1 + 32 + 4;
    if input.len() < PREFIX || input[0] != ABI_VERSION as u8 {
        return refused();
    }
    let mut player = [0u8; 32];
    player.copy_from_slice(&input[1..33]);
    let declared = u32::from_le_bytes([input[33], input[34], input[35], input[36]]) as usize;
    let payload = &input[PREFIX..];
    if declared != payload.len() {
        return refused();
    }
    match chess::verify_canonical(payload, &player) {
        // Only a replay the referee replayed, and a claim that replay agrees with, can be a win.
        Ok(game) if game.claim_matches => (
            outcome_code(game.outcome),
            game.plies as u32,
            game.state_digest,
        ),
        // The game was replayed and the phone told it wrong. The digest still witnesses what was found; the
        // outcome is `invalid`, because this module must not hand back a win the phone did not earn.
        Ok(game) => (OUTCOME_INVALID, game.plies as u32, game.state_digest),
        Err(_) => refused(),
    }
}

fn outcome_code(outcome: chess::Outcome) -> u8 {
    match outcome {
        chess::Outcome::Win(side) if side == chess::PLAYER_SIDE => OUTCOME_WIN,
        chess::Outcome::Win(_) => OUTCOME_LOSS,
        chess::Outcome::Draw => OUTCOME_TIE,
        chess::Outcome::Ongoing => OUTCOME_INVALID,
    }
}

fn refused() -> (u8, u32, [u8; 32]) {
    (OUTCOME_INVALID, 0, [0u8; 32])
}
