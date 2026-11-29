//! Ultra Chess's referee, as a Games adapter module.
//!
//! **This module refuses every request.** No chess rule is implemented: it does not read a move, does not
//! apply one, and cannot report a win, a loss or a draw. What it does do is speak adapter ABI 1
//! (`src/games/adapter.rs`) exactly as this platform defines it — the five exports, the input region, the
//! 38-byte verdict — so that "can a chess referee be built and executed here" is answered by bytes rather
//! than by intent, and so that the day the rules exist there is a module, a build and a harness to put them
//! in.
//!
//! The verdict for every request is the ABI's own `invalid` outcome: outcome byte 0, score 0, and a
//! SHA3-256 over a chess-specific domain tag and the exact input bytes that were refused. That is the same
//! representation UltraGrid's module already uses when it refuses a result it cannot read
//! (`adapters/grid-verifier/src/lib.rs`, `invalid`), not a new one — the ABI has five outcome codes and
//! `invalid` is the one that means "this result does not count". No refusal format was invented here.
//!
//! **Why not the negative return code.** A negative return tells the host the module could not read the
//! request at all (`AdapterError::GuestRefused`), and then there is no verdict to record: the approval
//! runner would report `RunFailed` and no vector could ever be published for the module. A refusal that is
//! meant to be *judged* has to be a verdict, so it is one. The negative path is kept for exactly what the
//! ABI reserves it for — a frame that cannot be read, i.e. a negative length or one longer than the input
//! region.
//!
//! The payload is **not defined**. A chess result's bytes will be specified here, beside the rules, when
//! those are written; until then nothing parses them. This module deliberately does not invent a layout,
//! because a documented format that is not implemented is a claim about behaviour that does not exist.
//!
//! Deterministic and bounded by construction: one pass over at most 4,200 input bytes, no allocation, no
//! imports, no clock, no globals that survive a run, and every request — legal, illegal or not a game at
//! all — taking the same branch.

mod referee;

use referee::refuse;

/// The adapter ABI this module speaks. A future ABI is a different number and a different export set, never
/// a reinterpretation of these bytes.
const ABI_VERSION: i32 = 1;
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
    let verdict = refuse(input);
    let out =
        unsafe { core::slice::from_raw_parts_mut(core::ptr::addr_of_mut!(OUTPUT) as *mut u8, OUTPUT_BYTES) };
    out[0] = ABI_VERSION as u8;
    out[1] = verdict.outcome;
    out[2..6].copy_from_slice(&verdict.score.to_le_bytes());
    out[6..38].copy_from_slice(&verdict.digest);
    OUTPUT_BYTES as i32
}

#[cfg(test)]
mod tests {
    use super::*;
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
        bytes.push(ABI_VERSION as u8);
        bytes.extend_from_slice(player);
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    /// A representative chess result: version, game, chain, then three moves and a trailing status byte.
    ///
    /// The layout is a stand-in for the format that will be specified with the rules, and it is implemented
    /// nowhere — no byte of it is read by this module, and no test mirrors a decision taken from it. It
    /// exists so the refusing tests offer something that looks like a game rather than zeros.
    fn chess_result() -> Vec<u8> {
        let mut payload = vec![1u8, 2u8];
        payload.extend_from_slice(&3u32.to_le_bytes()); // AppChain 3
        for (from, to, promotion) in [(12u8, 28u8, 0u8), (52u8, 36u8, 0u8), (11u8, 27u8, 0u8)] {
            payload.extend_from_slice(&[from, to, promotion]);
        }
        payload.push(0);
        payload
    }

    /// The refusal digest, computed from the documented recipe rather than from the module, so an
    /// expectation cannot be satisfied by measuring the thing it is supposed to check.
    fn refusal_digest(input: &[u8]) -> [u8; 32] {
        let mut hasher = Sha3_256::new();
        hasher.update(b"UltraChess/refused/v1");
        hasher.update(input);
        hasher.finalize().into()
    }

    #[test]
    fn the_exports_are_the_adapter_abi_and_the_verdict_does_not_overwrite_the_request() {
        assert_eq!(adapter_abi_version(), ABI_VERSION, "the module must declare the ABI it speaks");
        assert_eq!(input_capacity(), INPUT_BYTES as i32, "the host's 4,096-byte payload plus the header");
        // The two regions must be separate, or a verdict would destroy the request it is about. Checked by
        // behaviour rather than by comparing addresses: Rust promises nothing about where a `static` lands
        // relative to another, so an ordering assertion would hold on one build and fail on the next.
        let input = frame(&PLAYER, &chess_result());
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

    /// The whole purpose of this module, asserted over the shapes a request can arrive in.
    #[test]
    fn every_request_is_refused_with_the_abis_own_invalid_outcome() {
        let cases: [(&str, Vec<u8>); 5] = [
            ("no payload at all", frame(&PLAYER, &[])),
            ("a single byte", frame(&PLAYER, &[1])),
            ("a reported result", frame(&PLAYER, &chess_result())),
            ("a result from another player", frame(&[0x11u8; 32], &chess_result())),
            ("the largest payload the host may pass", frame(&PLAYER, &vec![0xaa; 4_096])),
        ];
        for (what, input) in cases {
            let (code, verdict) = judged(&input);
            assert_eq!(code, OUTPUT_BYTES as i32, "{what}: the module must return a verdict");
            assert_eq!(verdict[0], ABI_VERSION as u8, "{what}: the verdict's ABI byte");
            assert_eq!(verdict[1], 0, "{what}: the outcome must be `invalid`");
            assert_eq!(&verdict[2..6], &0u32.to_le_bytes(), "{what}: a refusal is worth nothing");
            // The five ABI codes are 0..=4; a refusal is 0 and must never be 1 (win), 2 (loss) or 3 (tie).
            assert!(!matches!(verdict[1], 1 | 2 | 3 | 4), "{what}: a refusal must not claim an outcome");
            assert_eq!(&verdict[6..38], &refusal_digest(&input), "{what}: the digest is over the refused bytes");
        }
    }

    #[test]
    fn two_executions_of_one_request_are_byte_identical() {
        let input = frame(&PLAYER, &chess_result());
        let first = judged(&input);
        let second = judged(&input);
        assert_eq!(first, second, "a refusal must be the same refusal every time");
        // And the request is what decides it: a different result is refused, but not identically.
        let mut other = chess_result();
        other.push(9);
        let third = judged(&frame(&PLAYER, &other));
        assert_eq!(third.1[..6], first.1[..6], "the verdict's fields are the same");
        assert_ne!(third.1[6..], first.1[6..], "the commitment is not");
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
    }

    #[test]
    fn the_refusal_commits_to_the_bytes_and_to_its_own_domain() {
        let first = frame(&PLAYER, &chess_result());
        let mut second = first.clone();
        let last = second.len() - 1;
        second[last] ^= 1; // one different byte in the status field
        let (_, one) = judged(&first);
        let (_, two) = judged(&second);
        assert_eq!(one[..6], two[..6], "the verdict is the same whatever was refused");
        assert_ne!(one[6..], two[6..], "but the commitment distinguishes the two requests");
        // Domain separation, not a bare hash: a refusal must not be mistakable for a plain digest of the
        // request, and it must not share a namespace with another game's refusals.
        let bare: [u8; 32] = Sha3_256::digest(&first).into();
        assert_ne!(&one[6..38], &bare, "the domain tag is part of what is hashed");
        assert_ne!(referee::REFUSAL_DOMAIN, &b"UltraGrid/refused/v1"[..], "each game tags its own refusals");
    }
}
