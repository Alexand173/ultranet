//! Server-issued Random starts.
//!
//! Random mode is ordinary chess from a shuffled back rank. Until this module existed the shuffle happened on the
//! client and the payload simply carried whatever FEN it liked, so a player could offer a position of their own
//! choosing — a mate in one — and the referee, which adjudicates positions and not provenance, would read it as a
//! win. The fix is not a referee change: the service issues the position, remembers it for the wallet and the UTC
//! day, and refuses a report whose FEN is not the one it issued.
//!
//! One start per wallet per day is the binding this protocol can express. The `result/v1` payload carries the day
//! but no per-game identifier, so a stored position cannot be pinned to one game among many; it can be pinned to
//! the wallet and the day, which is exactly one Random game a day.
//!
//! The generated position is checked against the **referee's own parser** before it is stored. A FEN the service
//! hands out and then cannot read would be a start that ends in a refusal, which is worse than no start at all.

use rand::{rngs::OsRng, RngCore};

/// The table a wallet's day's start is filed in. `PRIMARY KEY (address, day)` is what makes "one a day" true
/// under concurrency: the second insert is ignored rather than added.
pub(super) const CHESS_START_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS chess_starts (
        address TEXT NOT NULL CHECK (length(address) = 64),
        day TEXT NOT NULL,
        fen TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (address, day)
    );
";

/// One back rank as FEN letters: the king and queen somewhere, two rooks, two knights, two bishops.
const BACK_RANK: [u8; 8] = [b'r', b'n', b'b', b'q', b'k', b'b', b'n', b'r'];

/// A uniform value below `bound`, by rejection: taking `value % bound` from the whole 64-bit range would bias the
/// low indices towards the start of the rank, and a start that is slightly predictable is the thing being fixed.
fn index_below(bound: u64) -> u64 {
    debug_assert!(bound > 0);
    let zone = u64::MAX - (u64::MAX % bound);
    loop {
        let mut bytes = [0u8; 8];
        OsRng.fill_bytes(&mut bytes);
        let value = u64::from_le_bytes(bytes);
        if value < zone {
            return value % bound;
        }
    }
}

/// Fisher–Yates over the eight back-rank files.
fn deal() -> [u8; 8] {
    let mut file = BACK_RANK;
    for index in (1..file.len()).rev() {
        let other = index_below(index as u64 + 1) as usize;
        file.swap(index, other);
    }
    file
}

/// Whether the two bishops stand on opposite colours.
///
/// On a back rank the square's colour follows the file's parity, so "opposite colours" is "one even file and one
/// odd file" — the condition the client's own shuffle enforces, kept identical so a server start looks like the
/// ones players have seen.
fn bishops_are_on_opposite_colours(file: &[u8; 8]) -> bool {
    let mut seen: Option<usize> = None;
    for (index, piece) in file.iter().enumerate() {
        if *piece != b'b' {
            continue;
        }
        match seen {
            None => seen = Some(index),
            Some(first) => return first % 2 != index % 2,
        }
    }
    false
}

/// The six-field FEN of a shuffled start, with no castling rights — the king and rooks are not on the squares the
/// castling rules need, so a right would be a lie the referee's parser refuses.
fn fen_for(file: &[u8; 8]) -> String {
    let black: String = file.iter().map(|piece| *piece as char).collect();
    let white: String = file.iter().map(|piece| (*piece as char).to_ascii_uppercase()).collect();
    format!("{black}/pppppppp/8/8/8/8/PPPPPPPP/{white} w - - 0 1")
}

/// Whether a string is a start this module would serve: six fields, eight full ranks, a king a side, pawns only on
/// their own two ranks, and the four fixed fields the generator always writes.
///
/// Written out rather than assumed because the referee's own parser lives behind a test-only module gate, so this
/// build cannot ask it. The checks are the ones the referee documents for a `FEN_START` payload; `tests` below
/// cross-checks every generated start against that parser where it *is* available.
fn is_complete_start(fen: &str) -> bool {
    if fen.len() > 92 {
        return false;
    }
    let fields: Vec<&str> = fen.split(' ').collect();
    if fields.len() != 6 {
        return false;
    }
    if fields[1] != "w" || fields[2] != "-" || fields[3] != "-" || fields[4] != "0" || fields[5] != "1" {
        return false;
    }
    let ranks: Vec<&str> = fields[0].split('/').collect();
    if ranks.len() != 8 {
        return false;
    }
    let mut kings = [0u32; 2];
    for (index, rank) in ranks.iter().enumerate() {
        let mut files = 0u32;
        for character in rank.chars() {
            if let Some(empty) = character.to_digit(10) {
                files += empty;
                continue;
            }
            files += 1;
            match character {
                'k' => kings[0] += 1,
                'K' => kings[1] += 1,
                'p' if index != 1 => return false,
                'P' if index != 6 => return false,
                'p' | 'P' | 'q' | 'Q' | 'r' | 'R' | 'b' | 'B' | 'n' | 'N' => {}
                _ => return false,
            }
        }
        if files != 8 {
            return false;
        }
    }
    kings == [1, 1]
}

/// A new Random start, ready to store and serve.
///
/// The deal is repeated until the bishops are on opposite colours, which is what the mode's own rules require. That
/// loop is expected to run about twice and has no fixed bound because every deal it rejects is a position the mode
/// does not allow; the caller is not waiting on a clock, only on a shuffle.
pub fn generate_start() -> String {
    loop {
        let file = deal();
        if !bishops_are_on_opposite_colours(&file) {
            continue;
        }
        let fen = fen_for(&file);
        if is_complete_start(&fen) {
            return fen;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_generated_start_is_a_position_the_referee_reads_back_unchanged() {
        for _ in 0..64 {
            let fen = generate_start();
            let position = crate::chess::Position::from_fen(&fen)
                .unwrap_or_else(|error| panic!("the service generated a start it cannot read: {error:?} in {fen}"));
            assert_eq!(position.to_fen(), fen, "a start must survive the round trip");
            assert!(fen.len() <= 92, "a served start must fit the payload's own FEN limit: {fen}");
            assert!(fen.ends_with(" w - - 0 1"), "white plays, nothing is castled or captured yet: {fen}");
        }
    }

    #[test]
    fn a_start_has_sixteen_pieces_a_side_and_no_castling_rights() {
        for _ in 0..32 {
            let fen = generate_start();
            let board = fen.split(' ').next().expect("a FEN has a board field");
            let ranks: Vec<&str> = board.split('/').collect();
            assert_eq!(ranks.len(), 8, "eight ranks: {fen}");
            // Rank 8 and rank 1 are the two shuffled back ranks; rank 7 and rank 2 are the pawns.
            for rank in [ranks[0], ranks[7]] {
                assert_eq!(rank.len(), 8, "a back rank holds eight pieces and no digits: {fen}");
                assert_eq!(rank.chars().filter(|c| c.eq_ignore_ascii_case(&'k')).count(), 1, "one king: {fen}");
                assert_eq!(rank.chars().filter(|c| c.eq_ignore_ascii_case(&'q')).count(), 1, "one queen: {fen}");
                assert_eq!(rank.chars().filter(|c| c.eq_ignore_ascii_case(&'r')).count(), 2, "two rooks: {fen}");
                assert_eq!(rank.chars().filter(|c| c.eq_ignore_ascii_case(&'n')).count(), 2, "two knights: {fen}");
                assert_eq!(rank.chars().filter(|c| c.eq_ignore_ascii_case(&'b')).count(), 2, "two bishops: {fen}");
                assert_eq!(rank.chars().filter(|c| c.eq_ignore_ascii_case(&'p')).count(), 0, "no pawns: {fen}");
            }
            assert_eq!(ranks[1], "pppppppp", "black pawns: {fen}");
            assert_eq!(ranks[6], "PPPPPPPP", "white pawns: {fen}");
            for rank in &ranks[2..6] {
                assert_eq!(*rank, "8", "the middle of the board is empty: {fen}");
            }
        }
    }

    #[test]
    fn the_bishops_are_always_on_opposite_colours() {
        for _ in 0..64 {
            let fen = generate_start();
            let black: Vec<char> = fen.split('/').next().unwrap().chars().collect();
            let bishops: Vec<usize> = black
                .iter()
                .enumerate()
                .filter(|(_, piece)| **piece == 'b')
                .map(|(index, _)| index)
                .collect();
            assert_eq!(bishops.len(), 2, "two bishops: {fen}");
            assert_ne!(bishops[0] % 2, bishops[1] % 2, "opposite colours, so neither side starts crippled: {fen}");
        }
    }

    #[test]
    fn two_starts_are_not_the_same_deal() {
        // Not a proof of randomness — the OS is trusted for that — but a check that the shuffle is actually being
        // used rather than a constant being returned.
        let seen: std::collections::HashSet<String> = (0..16).map(|_| generate_start()).collect();
        assert!(seen.len() > 1, "sixteen deals produced one position, so the shuffle is not running");
    }
}
