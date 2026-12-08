//! Ultra Chess's referee, as a Games adapter module.
//!
//! The module speaks adapter ABI 1 exactly as `src/games/adapter.rs` defines it — the five exports, the
//! input region, the 38-byte verdict — and adjudicates `result/v1` payloads:
//! `docs/ULTRACHESS_REFEREE_SPEC_V1.md` is the format, `referee.rs` implements it, and `board.rs` holds
//! the rules.
//!
//! **What this module is.** A deterministic replay judge. Given a start position (the standard one, or a
//! FEN the rules accept) and every move played, it applies each move, refuses the request if any move is
//! illegal, and reads the result off the final position: checkmate, stalemate, insufficient material,
//! repetition, the fifty- and seventy-five-move rules, or a draw the protocol recorded by agreement. The
//! result it reports is the replay's, never the payload's claim.
//!
//! **What this module is not.** It does not verify that a human played, cannot tell a game produced by an
//! engine from one played at a board, and has no clock, no time control and no resignation. Those are the
//! reasons chess stays `record_only`: a referee makes a *reported* result checkable, and checkable is not
//! the same as trustworthy. See `docs/GAMES_RULES_AND_PAYOUTS.md` §2.2.
//!
//! **Refusal.** A request this module cannot read is answered with the ABI's `invalid` outcome (0), score
//! 0, and `sha3_256("UltraChess/refused/v1" || input)` — the same representation and the same domain the
//! refusing generation of this module used, so a refusal means one thing across versions. A verdict uses
//! `sha3_256("UltraChess/result/v1" || input || outcome || u32le(score))` instead, so a refusal and a
//! verdict cannot be confused.
//!
//! **Why not the negative return code for a refusal.** A negative return tells the host the module could
//! not read the request at all (`AdapterError::GuestRefused`), and then there is no verdict to record: the
//! approval runner would report `RunFailed` and no vector could ever be published for the module. A
//! refusal that is meant to be *judged* has to be a verdict, so it is one. The negative path is kept for
//! exactly what the ABI reserves it for — a frame that cannot be read, i.e. a negative length or one past
//! the input region.
//!
//! Deterministic and bounded: no imports, no clock, no randomness, no allocation, one bounded pass over
//! the move list, and every loop in the rules has a bound the source shows.

mod board;
mod referee;

use referee::judge;

/// The adapter ABI this module speaks. A future ABI is a different number and a different export set, never
/// a reinterpretation of these bytes.
pub(crate) const ABI_BYTE: u8 = 1;
const ABI_VERSION: i32 = ABI_BYTE as i32;
/// The input region: the ABI's `1 + 32 + 4` header plus the host's 4,096-byte payload ceiling.
const INPUT_BYTES: usize = 4_200;
/// The ABI's fixed verdict length.
const OUTPUT_BYTES: usize = 38;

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
///
/// Returns the verdict length (38) for every request it can read, and `-1` only for a frame it cannot.
#[no_mangle]
pub extern "C" fn adapter_run(length: i32) -> i32 {
    if length < 0 {
        return -1;
    }
    let length = length as usize;
    if length > INPUT_BYTES {
        return -1;
    }
    // SAFETY: the host wrote exactly `length` bytes at this address, and this module is single-run (the
    // runtime builds a fresh instance per run), so nothing else aliases the buffer.
    let input = unsafe { core::slice::from_raw_parts(core::ptr::addr_of!(INPUT) as *const u8, length) };
    let verdict = judge(input);
    let out =
        unsafe { core::slice::from_raw_parts_mut(core::ptr::addr_of_mut!(OUTPUT) as *mut u8, OUTPUT_BYTES) };
    out[0] = ABI_BYTE;
    out[1] = verdict.outcome;
    out[2..6].copy_from_slice(&verdict.score.to_le_bytes());
    out[6..38].copy_from_slice(&verdict.digest);
    OUTPUT_BYTES as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use referee::{OUTCOME_CANCELLED, OUTCOME_INVALID, OUTCOME_LOSS, OUTCOME_WIN};
    use sha3::{Digest, Sha3_256};
    use std::sync::{Mutex, MutexGuard};

    const PLAYER: [u8; 32] = [0x2bu8; 32];

    /// The module owns one input region and one output region, exactly as the guest does. Rust's test
    /// harness runs tests on several threads by default, and two of them writing the same `static mut`
    /// would be a data race, so every test that touches the regions takes this lock and keeps it until it
    /// has read the verdict back.
    static REGION: Mutex<()> = Mutex::new(());

    fn region() -> MutexGuard<'static, ()> {
        REGION.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write_input(bytes: &[u8]) {
        assert!(bytes.len() <= INPUT_BYTES, "the test would write past the module's input region");
        unsafe {
            core::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                core::ptr::addr_of_mut!(INPUT).cast::<u8>(),
                bytes.len(),
            );
        }
    }

    fn read_output() -> [u8; OUTPUT_BYTES] {
        let mut bytes = [0u8; OUTPUT_BYTES];
        unsafe {
            core::ptr::copy_nonoverlapping(
                core::ptr::addr_of!(OUTPUT).cast::<u8>(),
                bytes.as_mut_ptr(),
                OUTPUT_BYTES,
            );
        }
        bytes
    }

    /// Hand `bytes` to the module exactly as the host does and return both the return code and the verdict,
    /// read under one lock so the pair cannot be interleaved with another test's run.
    fn judged(bytes: &[u8]) -> (i32, [u8; OUTPUT_BYTES]) {
        let _guard = region();
        write_input(bytes);
        let code = adapter_run(bytes.len() as i32);
        (code, read_output())
    }

    /// The ABI's input frame, written the way the host writes it.
    fn frame(player: &[u8; 32], payload: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(37 + payload.len());
        bytes.push(ABI_BYTE);
        bytes.extend_from_slice(player);
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    /// A standard-start payload carrying `moves` as square triples.
    fn payload(moves: &[(u8, u8, u8)]) -> Vec<u8> {
        let mut out = vec![1u8, 2u8];
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&20_000u32.to_le_bytes());
        out.push(0); // player is white
        out.push(0); // standard start, no agreement
        out.push(0); // claimed: unfinished
        out.extend_from_slice(&(moves.len() as u16).to_le_bytes());
        for (from, to, promo) in moves {
            out.extend_from_slice(&[*from, *to, *promo]);
        }
        out
    }

    #[test]
    fn the_exports_are_the_adapter_abi_and_the_verdict_does_not_overwrite_the_request() {
        assert_eq!(adapter_abi_version(), ABI_VERSION, "the module must declare the ABI it speaks");
        assert_eq!(input_capacity(), INPUT_BYTES as i32, "the host's 4,096-byte payload plus the header");
        // The two regions must be separate, or a verdict would destroy the request it is about. Checked by
        // behaviour rather than by comparing addresses: Rust promises nothing about where a `static` lands
        // relative to another, so an ordering assertion would hold on one build and fail on the next.
        let input = frame(&PLAYER, &payload(&[(12, 28, 0)])); // 1. e4
        let _guard = region();
        write_input(&input);
        assert_eq!(adapter_run(input.len() as i32), OUTPUT_BYTES as i32);
        let mut still_there = vec![0u8; input.len()];
        unsafe {
            core::ptr::copy_nonoverlapping(
                core::ptr::addr_of!(INPUT).cast::<u8>(),
                still_there.as_mut_ptr(),
                input.len(),
            );
        }
        assert_eq!(still_there, input, "the verdict overwrote the request it was about");
        assert!(
            read_output().iter().any(|byte| *byte != 0),
            "and the verdict was written somewhere"
        );
    }

    /// The ABI boundary: whatever the payload is, the answer is 38 bytes of the documented shape.
    #[test]
    fn every_request_produces_a_verdict_of_the_abi_shape() {
        let cases: [(&str, Vec<u8>); 5] = [
            ("no payload at all", frame(&PLAYER, &[])),
            ("a single byte", frame(&PLAYER, &[1])),
            ("a game that is merely unfinished", frame(&PLAYER, &payload(&[(12, 28, 0)]))),
            ("a game white loses", frame(&PLAYER, &payload(&[
                (13, 21, 0), // f2f3
                (52, 36, 0), // e7e5
                (14, 30, 0), // g2g4
                (59, 31, 0), // d8h4
            ]))),
            ("the largest payload the host may pass", frame(&PLAYER, &vec![0xaa; 4_096])),
        ];
        let mut seen_loss = false;
        for (what, input) in cases {
            let (code, verdict) = judged(&input);
            assert_eq!(code, OUTPUT_BYTES as i32, "{what}: the module must return a verdict");
            assert_eq!(verdict[0], ABI_BYTE, "{what}: the verdict's ABI byte");
            assert!(verdict[1] <= 4, "{what}: an outcome code outside the ABI's five");
            assert_eq!(&verdict[6..38], &refusal_or_verdict(&input, verdict[1], &verdict[2..6]), "{what}: the digest");
            seen_loss |= verdict[1] == OUTCOME_LOSS;
        }
        assert!(seen_loss, "the fool's mate in the cases above must be a loss for white");
    }

    /// The digest of whatever just happened, rebuilt from the documented recipes rather than read back.
    fn refusal_or_verdict(input: &[u8], outcome: u8, score: &[u8]) -> [u8; 32] {
        let score = u32::from_le_bytes([score[0], score[1], score[2], score[3]]);
        let mut hasher = Sha3_256::new();
        if outcome == OUTCOME_INVALID {
            hasher.update(b"UltraChess/refused/v1");
            hasher.update(input);
        } else {
            hasher.update(b"UltraChess/result/v1");
            hasher.update(input);
            hasher.update([outcome]);
            hasher.update(score.to_le_bytes());
        }
        hasher.finalize().into()
    }

    #[test]
    fn the_same_request_gets_the_same_verdict_every_time() {
        let input = frame(&PLAYER, &payload(&[(12, 28, 0), (52, 36, 0)]));
        let first = judged(&input);
        let second = judged(&input);
        assert_eq!(first, second, "a referee that answers differently twice is not a referee");
        assert_eq!(first.1[1], OUTCOME_CANCELLED, "the game is unfinished, and says so");
        // And a different request is a different answer, so the first assertion is not trivially true.
        let other = judged(&frame(&PLAYER, &payload(&[(12, 28, 0)])));
        assert_ne!(other.1[6..], first.1[6..]);
    }

    #[test]
    fn a_game_black_wins_is_a_win_for_a_black_player() {
        let game = [(13u8, 21u8, 0u8), (52, 36, 0), (14, 30, 0), (59, 31, 0)]; // 1. f3 e5 2. g4 Qh4#
        let mut payload = payload(&game);
        payload[10] = 1; // the player is black
        let (code, verdict) = judged(&frame(&PLAYER, &payload));
        assert_eq!(code, OUTPUT_BYTES as i32);
        assert_eq!(verdict[1], OUTCOME_WIN, "the same game, from the other side");
    }

    #[test]
    fn a_frame_the_module_cannot_read_is_refused_by_code_not_by_a_verdict() {
        let _guard = region();
        // The ABI's negative return: the frame is unreadable, so there is nothing to judge and no verdict.
        assert_eq!(adapter_run(-1), -1);
        assert_eq!(adapter_run(i32::MIN), -1);
        assert_eq!(adapter_run(INPUT_BYTES as i32 + 1), -1, "one byte past the input region");
        // The largest readable frame is a verdict, so the code above is the bound and not the behaviour.
        unsafe {
            core::ptr::write_bytes(core::ptr::addr_of_mut!(INPUT).cast::<u8>(), 0, INPUT_BYTES);
        }
        assert_eq!(adapter_run(INPUT_BYTES as i32), OUTPUT_BYTES as i32);
        assert_eq!(read_output()[1], OUTCOME_INVALID, "a frame of zeros is not a game");
    }
}
