//! The chess referee proper: the payload, the replay, and the verdict.
//!
//! `board.rs` answers "is this move legal"; this file answers "what does this request mean, and what is
//! the result". The format is specified in `docs/ULTRACHESS_REFEREE_SPEC_V1.md`, and every rule here is
//! one of that document's sentences — if the two disagree, the document is wrong or this file is.
//!
//! The referee never trusts the claimed result. It replays the move list and reads the result off the
//! final position; the claim is committed by the digest and is not consulted for the verdict. That is the
//! whole point of having a referee at all, and it is why an illegal move refuses the request rather than
//! being skipped: a move list that is not a game is not a game with a different result.

use crate::board::{self, Move, Position, VARIANT_ANTI, VARIANT_CLASSIC};
use crate::ABI_BYTE;
use sha3::{Digest, Sha3_256};

/// The ABI's refusal outcome: the request is not a game this referee can read.
pub const OUTCOME_INVALID: u8 = 0;
/// The player's side delivered mate.
pub const OUTCOME_WIN: u8 = 1;
/// The player's side was mated.
pub const OUTCOME_LOSS: u8 = 2;
/// A draw by any rule the spec names.
pub const OUTCOME_TIE: u8 = 3;
/// The game has not finished.
pub const OUTCOME_CANCELLED: u8 = 4;

/// The refusal digest's domain. Unchanged from the module's first generation, so a refusal means the same
/// thing across versions of this referee.
pub const REFUSAL_DOMAIN: &[u8] = b"UltraChess/refused/v1";
/// The first verdict domain. A verdict and a refusal can never be confused: different tags.
pub const RESULT_DOMAIN_V1: &[u8] = b"UltraChess/result/v1";
/// The second verdict domain. A v1 verdict and a v2 verdict can never be confused either, which is why a new
/// payload version earns a new tag rather than a new field inside an old one.
pub const RESULT_DOMAIN_V2: &[u8] = b"UltraChess/result/v2";

/// `result/v1`: no variant byte; the rules it carries are the standard ones.
const V1: u8 = 1;
/// `result/v2`: the variant byte sits where v1 keeps `flags`.
const V2: u8 = 2;
const GAME_CHESS: u8 = 2;

/// Where a payload version keeps the fields this referee reads by offset.
///
/// v1 is 15/11/13; v2 inserts `variant` at 11 and shifts everything after it by one, so a v2 payload read with
/// v1's offsets would take `variant` for the agreed-draw flag and the claimed result for the ply count — and
/// would do it without complaint, which is the failure this struct exists to prevent.
struct Layout {
    header: usize,
    flags: usize,
    claimed: usize,
    plies: usize,
    /// The variant byte, for the versions that have one.
    variant: Option<usize>,
}

fn layout(version: u8) -> Option<Layout> {
    match version {
        V1 => Some(Layout { header: 15, flags: 11, claimed: 12, plies: 13, variant: None }),
        V2 => Some(Layout { header: 16, flags: 12, claimed: 13, plies: 14, variant: Some(11) }),
        _ => None,
    }
}

// The variant numbering lives in `board`, next to the rules it selects, so there is one definition rather than
// two that could drift.
/// The most moves a request may carry. Larger than any game these rules can produce within the format's
/// own size limit — see the spec's limit table.
const MAX_MOVES: usize = 1_300;
/// Keeps the calendar arithmetic finite, as `src/games/adapter.rs` does for Grid's payload.
const MAX_DAY: u32 = 3_650_000;

const FLAG_FEN_START: u8 = 1;
const FLAG_DRAW_AGREED: u8 = 2;

const CLAIM_UNFINISHED: u8 = 0;
const CLAIM_WIN: u8 = 1;
const CLAIM_LOSS: u8 = 2;
const CLAIM_DRAW: u8 = 3;

/// Plies since the last capture or pawn move at which the fifty-move rule draws.
const FIFTY_MOVE_PLIES: u16 = 100;
/// The seventy-five-move rule. Unreachable while the fifty-move rule ends the game first, and implemented
/// anyway so the referee says what happens rather than what is convenient.
const SEVENTY_FIVE_MOVE_PLIES: u16 = 150;

/// The repetition keys of one adjudication: the start position plus one per ply.
///
/// Held on the stack and passed down explicitly rather than kept in a `static`. In the guest a static would
/// be correct — the runtime builds a fresh instance per run — but the crate's own tests adjudicate several
/// games in one process, and a shared history would let one game's positions count towards another's
/// repetition. A referee that can be poisoned by a neighbour is not deterministic, so there is nothing to
/// share. Twenty kilobytes of stack against a 128 KiB stack, and every index used is written first.
struct History {
    keys: [[u64; 2]; MAX_MOVES + 1],
}

impl History {
    fn new() -> History {
        History { keys: [[0u64; 2]; MAX_MOVES + 1] }
    }

    fn set(&mut self, index: usize, key: [u64; 2]) {
        if index < self.keys.len() {
            self.keys[index] = key;
        }
    }

    /// How many times `key` occurs up to and including `last`, counting the occurrence at `last` itself.
    fn count(&self, key: [u64; 2], last: usize) -> u32 {
        let mut occurrences = 0;
        for index in 0..=last.min(self.keys.len() - 1) {
            if self.keys[index] == key {
                occurrences += 1;
            }
        }
        occurrences
    }
}

/// The 38 bytes' fields, before `lib.rs` lays them out.
pub struct Verdict {
    pub outcome: u8,
    pub score: u32,
    pub digest: [u8; 32],
}

/// Adjudicate one ABI input frame, or refuse it.
pub fn judge(input: &[u8]) -> Verdict {
    match adjudicate(input) {
        Some(verdict) => verdict,
        None => refuse(input),
    }
}

/// The refusal: the ABI's `invalid` outcome, worth nothing, committing to the exact bytes refused.
pub fn refuse(input: &[u8]) -> Verdict {
    let mut hasher = Sha3_256::new();
    hasher.update(REFUSAL_DOMAIN);
    hasher.update(input);
    Verdict { outcome: OUTCOME_INVALID, score: 0, digest: hasher.finalize().into() }
}

fn verdict(input: &[u8], outcome: u8, score: u32, version: u8) -> Verdict {
    let mut hasher = Sha3_256::new();
    hasher.update(if version == V2 { RESULT_DOMAIN_V2 } else { RESULT_DOMAIN_V1 });
    hasher.update(input);
    hasher.update([outcome]);
    hasher.update(score.to_le_bytes());
    Verdict { outcome, score, digest: hasher.finalize().into() }
}

/// The payload's fields, once they are known to be well formed.
struct Game<'a> {
    start: Position,
    moves: &'a [u8],
    count: usize,
    player_side: u8,
    flags: u8,
    /// The payload version, which decides the digest domain.
    version: u8,
    /// The ruleset the payload claims. A v1 payload reads as [`VARIANT_CLASSIC`], because that is all the format
    /// ever carried.
    variant: u8,
}

fn adjudicate(input: &[u8]) -> Option<Verdict> {
    const PREFIX: usize = 1 + 32 + 4;
    if input.len() < PREFIX || input[0] != ABI_BYTE {
        return None;
    }
    let declared = u32::from_le_bytes([input[33], input[34], input[35], input[36]]) as usize;
    let payload = &input[PREFIX..];
    if declared != payload.len() {
        return None;
    }
    let game = parse_payload(payload)?;

    let mut pos = game.start;
    let mut history = History::new();
    history.set(0, board::key(&pos));
    for ply in 0..game.count {
        let entry = &game.moves[ply * 3..ply * 3 + 3];
        let requested = Move { from: entry[0], to: entry[1], promo: entry[2] };
        // The move must be one the pieces allow, and must not leave the mover's own king attacked. The
        // pair is the same rule the generator applies, and `board`'s tests prove the single-move check and
        // the generator agree on all 20,480 possible triples — so this is the generator's answer, asked
        // once instead of thirty times.
        if !board::pseudo_legal(&pos, requested) {
            return None;
        }
        // A capture, where one exists, must be played. This is a rule of the game rather than a legality test: the
        // move is legal chess, and the request is refused because the game it describes is not this one.
        if game.variant == VARIANT_ANTI && board::capture_was_missed(&pos, requested) {
            return None;
        }
        if board::mover_left_in_check(&pos, requested) {
            return None;
        }
        pos = board::apply(&pos, requested);
        history.set(ply + 1, board::key(&pos));
    }

    let score = game.count as u32;
    let in_check = board::in_check(&pos);
    let any_move = board::has_legal_move(&pos);
    let checkmate = in_check && !any_move;
    let stalemate = !in_check && !any_move;
    let repetitions = history.count(board::key(&pos), game.count);

    // The order is the specified one. Each rule below is a draw; the first that matches decides, and mate
    // is answered before any of them so a flag or a clock cannot overrule a mate. Anti-Chess has its own
    // read-off because its win conditions are the opposite of these.
    let outcome = if game.variant == VARIANT_ANTI {
        anti_outcome(&pos, game.player_side, repetitions, any_move)
    } else if checkmate {
        if game.player_side == pos.side {
            OUTCOME_LOSS
        } else {
            OUTCOME_WIN
        }
    } else if stalemate {
        OUTCOME_TIE
    } else if board::insufficient_material(&pos) {
        OUTCOME_TIE
    } else if repetitions >= 5 {
        OUTCOME_TIE
    } else if pos.halfmove >= SEVENTY_FIVE_MOVE_PLIES {
        OUTCOME_TIE
    } else if repetitions >= 3 {
        OUTCOME_TIE
    } else if pos.halfmove >= FIFTY_MOVE_PLIES {
        OUTCOME_TIE
    } else if game.flags & FLAG_DRAW_AGREED != 0 {
        OUTCOME_TIE
    } else {
        OUTCOME_CANCELLED
    };
    Some(verdict(input, outcome, score, game.version))
}

/// The Anti-Chess read-off: a player wins by losing every piece, or by having no legal move at all.
///
/// The order is the rule. It is what keeps a piece-less position from being called a draw by a repetition count:
/// nothing about the clock can outrank somebody having lost everything.
///
/// `player_side` is 0 or 1 because `parse_payload` refuses anything else, so `1 - player_side` cannot underflow.
///
/// What is **not** here: the fivefold rule, the seventy-five-move rule and the standard insufficiency rules.
/// Losing Chess does not play them. Repetition and the fifty-move clock are read, never re-derived — the history
/// is its own question, and a provably dead position is another, added by the hunk that implements it.
fn anti_outcome(pos: &Position, player_side: u8, repetitions: u32, any_move: bool) -> u8 {
    if board::piece_count(pos, player_side) == 0 {
        return OUTCOME_WIN;
    }
    if board::piece_count(pos, 1 - player_side) == 0 {
        return OUTCOME_LOSS;
    }
    if !any_move {
        // Stalemate wins for the side that cannot move: the player or the opponent.
        return if pos.side == player_side { OUTCOME_WIN } else { OUTCOME_LOSS };
    }
    if repetitions >= 3 || pos.halfmove >= FIFTY_MOVE_PLIES {
        return OUTCOME_TIE;
    }
    // Last, and only what is proved: two opposite-coloured bishops and nothing else.
    if board::dead_anti(pos) {
        return OUTCOME_TIE;
    }
    OUTCOME_CANCELLED
}

/// Parse the payload, refusing anything the spec does not allow. Nothing is defaulted or repaired.
fn parse_payload(payload: &[u8]) -> Option<Game<'_>> {
    let version = *payload.first()?;
    let fields = layout(version)?;
    if payload.len() < fields.header || payload[1] != GAME_CHESS {
        return None;
    }
    if u32::from_le_bytes([payload[2], payload[3], payload[4], payload[5]]) == 0 {
        return None;
    }
    let day = u32::from_le_bytes([payload[6], payload[7], payload[8], payload[9]]);
    if day > MAX_DAY {
        return None;
    }
    let player_side = payload[10];
    if player_side > 1 {
        return None;
    }
    let variant = match fields.variant {
        Some(offset) => {
            let variant = payload[offset];
            if variant > VARIANT_ANTI {
                return None;
            }
            variant
        }
        // No variant byte: standard chess is the only ruleset this format ever carried.
        None => VARIANT_CLASSIC,
    };
    let flags = payload[fields.flags];
    // v2 names the start flag and nothing else: `DRAW_AGREED` was removed, and a bit nobody defined is refused
    // rather than guessed at. v1 keeps the two bits it always had.
    let allowed = if version == V2 { FLAG_FEN_START } else { FLAG_FEN_START | FLAG_DRAW_AGREED };
    if flags & !allowed != 0 {
        return None;
    }
    let claimed = payload[fields.claimed];
    if !matches!(claimed, CLAIM_UNFINISHED | CLAIM_WIN | CLAIM_LOSS | CLAIM_DRAW) {
        return None;
    }
    // An agreement can only record a draw; any other claim alongside the flag contradicts itself. v1's rule,
    // because v2 has no such flag.
    if version == V1 && flags & FLAG_DRAW_AGREED != 0 && claimed != CLAIM_DRAW {
        return None;
    }
    let count = usize::from(u16::from_le_bytes([
        payload[fields.plies],
        payload[fields.plies + 1],
    ]));
    if count > MAX_MOVES {
        return None;
    }

    let mut cursor = fields.header;
    let start = if flags & FLAG_FEN_START != 0 {
        // Anti-Chess starts from the standard position (spec §3), so a start in an anti payload is a game the
        // service never bound. The service refuses it too; this is the same rule on this side of the wire.
        if variant == VARIANT_ANTI {
            return None;
        }
        let length = usize::from(*payload.get(cursor)?);
        cursor += 1;
        if length == 0 || length > board::MAX_FEN_BYTES {
            return None;
        }
        let fen = payload.get(cursor..cursor + length)?;
        cursor += length;
        board::parse_fen(fen)?
    } else {
        board::standard()
    };
    // The start is built by the two constructors above, which know nothing of variants — a FEN is always standard
    // chess, and so is `board::standard()`. The ruleset, and its own invariants, are applied here once.
    let start = start.under_ruleset(variant);
    // Exactly the moves, and nothing after them: a trailing byte is a payload this referee did not read,
    // and guessing at it is how a format acquires two meanings.
    if payload.len() != cursor + count * 3 {
        return None;
    }
    Some(Game {
        start,
        moves: &payload[cursor..],
        count,
        player_side,
        flags,
        version,
        variant,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build the ABI frame the host would write for a payload.
    fn frame(player: &[u8; 32], payload: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(37 + payload.len());
        bytes.push(ABI_BYTE);
        bytes.extend_from_slice(player);
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    const PLAYER: [u8; 32] = [0x2b; 32];

    /// A payload of the documented shape: standard start, one move in UCI-like square numbers.
    fn payload(moves: &[(u8, u8, u8)]) -> Vec<u8> {
        payload_from(None, 0, CLAIM_UNFINISHED, moves)
    }

    fn payload_from(fen: Option<&str>, player_side: u8, claimed: u8, moves: &[(u8, u8, u8)]) -> Vec<u8> {
        let mut out = vec![V1, GAME_CHESS];
        out.extend_from_slice(&3u32.to_le_bytes()); // AppChain 3
        out.extend_from_slice(&20_000u32.to_le_bytes()); // a day
        out.push(player_side);
        out.push(if fen.is_some() { FLAG_FEN_START } else { 0 });
        out.push(claimed);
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

    fn play(moves: &[(u8, u8, u8)]) -> Verdict {
        judge(&frame(&PLAYER, &payload(moves)))
    }

    /// Square numbers, so the tests read as chess: a1 = 0, h1 = 7, a2 = 8, … h8 = 63.
    fn square(name: &str) -> u8 {
        let bytes = name.as_bytes();
        (bytes[1] - b'1') * 8 + (bytes[0] - b'a')
    }

    fn mv(from: &str, to: &str) -> (u8, u8, u8) {
        (square(from), square(to), 0)
    }

    #[test]
    fn fools_mate_is_a_loss_for_white_and_a_win_for_black() {
        // 1. f3 e5 2. g4 Qh4#
        let moves = [mv("f2", "f3"), mv("e7", "e5"), mv("g2", "g4"), mv("d8", "h4")];
        let white = play(&moves);
        assert_eq!(white.outcome, OUTCOME_LOSS);
        assert_eq!(white.score, 4, "four plies were replayed");
        let black = judge(&frame(&PLAYER, &payload_from(None, 1, CLAIM_WIN, &moves)));
        assert_eq!(black.outcome, OUTCOME_WIN, "the same game, the other side of the board");
        // Everything is committed, including which side the request claims the player was: the two
        // verdicts describe two different requests and must not share a digest.
        assert_ne!(black.digest, white.digest);
    }

    #[test]
    fn an_illegal_move_refuses_the_request_rather_than_ending_the_game() {
        // A move by the side that is not to move: black opens the game.
        assert_eq!(play(&[mv("e7", "e5")]).outcome, OUTCOME_INVALID, "black moved first");
        // A knight that cannot reach the square, and a pawn pushed through a piece.
        assert_eq!(play(&[mv("b1", "b5")]).outcome, OUTCOME_INVALID);
        assert_eq!(play(&[mv("e2", "e5")]).outcome, OUTCOME_INVALID);
        // A promotion code on an ordinary move, and a missing one onto the last rank.
        assert_eq!(play(&[(8, 16, 1)]).outcome, OUTCOME_INVALID);
        assert_eq!(
            judge(&frame(&PLAYER, &payload_from(Some("4k3/P7/8/8/8/8/8/4K3 w - - 0 1"), 0, 0, &[(48, 56, 0)])))
                .outcome,
            OUTCOME_INVALID,
            "a pawn that reaches the last rank must name a piece"
        );
        assert_eq!(
            judge(&frame(&PLAYER, &payload_from(Some("4k3/P7/8/8/8/8/8/4K3 w - - 0 1"), 0, 0, &[(48, 56, 1)])))
                .outcome,
            OUTCOME_CANCELLED,
            "and with one named, the game is simply unfinished"
        );
    }

    #[test]
    fn stalemate_and_insufficient_material_are_draws() {
        let stalemate = judge(&frame(
            &PLAYER,
            &payload_from(Some("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1"), 0, CLAIM_DRAW, &[]),
        ));
        assert_eq!(stalemate.outcome, OUTCOME_TIE);
        let dead = judge(&frame(&PLAYER, &payload_from(Some("4k3/8/8/8/8/8/8/4K3 w - - 0 1"), 1, 0, &[])));
        assert_eq!(dead.outcome, OUTCOME_TIE, "two bare kings");
    }

    /// After mate there are no legal moves, so a move list that continues past one is not a game — which
    /// is what makes "the game ends at the first terminal position" true without checking every ply.
    #[test]
    fn a_move_after_mate_is_refused_because_no_legal_move_exists() {
        let mated = [mv("f2", "f3"), mv("e7", "e5"), mv("g2", "g4"), mv("d8", "h4")];
        let mut continued = mated.to_vec();
        continued.push(mv("e1", "f2")); // white's king is mated and cannot move at all
        assert_eq!(play(&mated).outcome, OUTCOME_LOSS);
        assert_eq!(play(&continued).outcome, OUTCOME_INVALID, "the move list is not a game");
    }

    /// An agreement records a draw; it cannot overrule a mate. The flag is a fact about how the game
    /// ended, and a game that ended in mate did not end by agreement.
    #[test]
    fn a_draw_agreement_cannot_overrule_a_mate() {
        let mated = [mv("f2", "f3"), mv("e7", "e5"), mv("g2", "g4"), mv("d8", "h4")];
        let mut agreed = payload_from(None, 0, CLAIM_DRAW, &mated);
        agreed[11] |= FLAG_DRAW_AGREED;
        assert_eq!(judge(&frame(&PLAYER, &agreed)).outcome, OUTCOME_LOSS);
    }

    #[test]
    fn an_unfinished_game_is_cancelled_and_keeps_its_ply_count() {
        let verdict = play(&[mv("e2", "e4"), mv("e7", "e5")]);
        assert_eq!(verdict.outcome, OUTCOME_CANCELLED);
        assert_eq!(verdict.score, 2);
    }

    #[test]
    fn the_claimed_result_is_never_read_for_the_verdict() {
        // A claim of a win, on a game that is merely unfinished.
        let lied = judge(&frame(&PLAYER, &payload_from(None, 0, CLAIM_WIN, &[mv("e2", "e4"), mv("e7", "e5")])));
        assert_eq!(lied.outcome, OUTCOME_CANCELLED, "the replay decides");
        // A claim of a win on a game white lost: still a loss, and the digest still differs from the
        // honest one, because the claim is committed even though it is not believed.
        let moves = [mv("f2", "f3"), mv("e7", "e5"), mv("g2", "g4"), mv("d8", "h4")];
        let honest = judge(&frame(&PLAYER, &payload_from(None, 0, CLAIM_LOSS, &moves)));
        let liar = judge(&frame(&PLAYER, &payload_from(None, 0, CLAIM_WIN, &moves)));
        assert_eq!(honest.outcome, liar.outcome);
        assert_ne!(honest.digest, liar.digest);
    }

    #[test]
    fn a_draw_agreement_is_the_only_thing_that_authorises_one() {
        let moves = [mv("e2", "e4"), mv("e7", "e5")];
        let mut agreed = payload(&moves);
        agreed[11] |= FLAG_DRAW_AGREED; // flags
        agreed[12] = CLAIM_DRAW; // claimed
        assert_eq!(judge(&frame(&PLAYER, &agreed)).outcome, OUTCOME_TIE);
        // The flag without the draw claim contradicts itself.
        let mut contradictory = payload(&moves);
        contradictory[11] |= FLAG_DRAW_AGREED;
        assert_eq!(judge(&frame(&PLAYER, &contradictory)).outcome, OUTCOME_INVALID);
        // And a claimed draw with no flag is only a claim.
        let unagreed = judge(&frame(&PLAYER, &payload_from(None, 0, CLAIM_DRAW, &moves)));
        assert_eq!(unagreed.outcome, OUTCOME_CANCELLED);
    }

    #[test]
    fn the_fifty_move_rule_draws_but_a_mate_on_that_ply_still_wins() {
        // A FEN with the clock at 99 and one quiet move left: the hundredth quiet ply is a draw.
        let nearly = "4k3/8/8/8/8/8/8/R3K3 w - - 99 1";
        let drawn = judge(&frame(&PLAYER, &payload_from(Some(nearly), 0, 0, &[(0, 1, 0)])));
        assert_eq!(drawn.outcome, OUTCOME_TIE, "the hundredth quiet ply draws");
        // The same clock, but the move is mate: mate is answered before the clock, so it wins.
        let mating = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 99 1";
        let won = judge(&frame(&PLAYER, &payload_from(Some(mating), 0, 0, &[(0, 56, 0)])));
        assert_eq!(won.outcome, OUTCOME_WIN, "Ra8# on the hundredth ply is a win, not a draw");
        // And a clock well short of the rule is not a draw.
        let early = "4k3/8/8/8/8/8/8/R3K3 w - - 60 1";
        assert_eq!(
            judge(&frame(&PLAYER, &payload_from(Some(early), 0, 0, &[(0, 1, 0)]))).outcome,
            OUTCOME_CANCELLED
        );
    }

    #[test]
    fn repetition_is_counted_against_the_final_position() {
        // Knights out and back, twice: the standard position returns for the third time after 8 plies.
        let shuffle = [
            mv("g1", "f3"),
            mv("g8", "f6"),
            mv("f3", "g1"),
            mv("f6", "g8"),
            mv("g1", "f3"),
            mv("g8", "f6"),
            mv("f3", "g1"),
            mv("f6", "g8"),
        ];
        assert_eq!(play(&shuffle).outcome, OUTCOME_TIE, "the start position has occurred three times");
        // One shuffle fewer is not yet a draw.
        assert_eq!(play(&shuffle[..4]).outcome, OUTCOME_CANCELLED);
    }

    #[test]
    fn the_frame_and_payload_are_validated_before_anything_is_played() {
        let good = payload(&[mv("e2", "e4")]);
        assert!(adjudicate(&frame(&PLAYER, &good)).is_some());
        // A frame that declares a length other than the payload it carries.
        let mut wrong_length = frame(&PLAYER, &good);
        wrong_length[33] += 1;
        assert!(adjudicate(&wrong_length).is_none());
        // A frame that is not this ABI.
        let mut wrong_abi = frame(&PLAYER, &good);
        wrong_abi[0] = 9;
        assert!(adjudicate(&wrong_abi).is_none());
        // Trailing bytes, a bad version, the wrong game, a zero chain, an impossible day, a bad side,
        // unknown flag bits, an out-of-range claim, and a move count past the limit.
        let mut trailing = payload(&[]);
        trailing.push(0);
        assert!(adjudicate(&frame(&PLAYER, &trailing)).is_none());
        for (offset, value) in [(0usize, 2u8), (1, 1), (2, 0), (10, 2), (11, 0x80), (12, 4)] {
            let mut edited = payload(&[]);
            edited[offset] = value;
            assert!(adjudicate(&frame(&PLAYER, &edited)).is_none(), "byte {offset} = {value}");
        }
        let mut long_day = payload(&[]);
        long_day[6..10].copy_from_slice(&3_650_001u32.to_le_bytes());
        assert!(adjudicate(&frame(&PLAYER, &long_day)).is_none());
        let mut many_moves = payload(&[]);
        many_moves[13..15].copy_from_slice(&(MAX_MOVES as u16 + 1).to_le_bytes());
        assert!(adjudicate(&frame(&PLAYER, &many_moves)).is_none());
        // A FEN length that runs past the payload.
        let mut truncated_fen = payload_from(Some("4k3/8/8/8/8/8/8/4K3 w - - 0 1"), 0, 0, &[]);
        truncated_fen[15] = 60;
        assert!(adjudicate(&frame(&PLAYER, &truncated_fen)).is_none());
    }

    #[test]
    fn a_refusal_and_a_verdict_can_never_share_a_digest() {
        let refused = refuse(b"anything");
        assert_eq!(refused.outcome, OUTCOME_INVALID);
        assert_eq!(refused.score, 0);
        let mut hasher = Sha3_256::new();
        hasher.update(REFUSAL_DOMAIN);
        hasher.update(b"anything");
        assert_eq!(refused.digest, <[u8; 32]>::from(hasher.finalize()));
        assert_ne!(REFUSAL_DOMAIN, RESULT_DOMAIN_V1);
        assert_ne!(REFUSAL_DOMAIN, RESULT_DOMAIN_V2);
        assert_ne!(RESULT_DOMAIN_V1, RESULT_DOMAIN_V2);
        // The verdict's digest covers the outcome and the score as well as the request.
        let moves = [mv("e2", "e4")];
        let one = verdict(&frame(&PLAYER, &payload(&moves)), OUTCOME_CANCELLED, 1, V1);
        let two = verdict(&frame(&PLAYER, &payload(&moves)), OUTCOME_CANCELLED, 2, V1);
        assert_ne!(one.digest, two.digest);
    }

    // --- result/v2 ---------------------------------------------------------------------------------

    /// A `result/v2` payload: `variant` where v1 keeps `flags`, and everything after it one byte later.
    fn payload_v2(
        variant: u8,
        fen: Option<&str>,
        player_side: u8,
        claimed: u8,
        moves: &[(u8, u8, u8)],
    ) -> Vec<u8> {
        let mut out = vec![V2, GAME_CHESS];
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&20_000u32.to_le_bytes());
        out.push(player_side);
        out.push(variant);
        out.push(if fen.is_some() { FLAG_FEN_START } else { 0 });
        out.push(claimed);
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

    #[test]
    fn a_v2_payload_is_read_at_its_own_offsets() {
        let moves = [mv("e2", "e4"), mv("e7", "e5")];
        let verdict = judge(&frame(&PLAYER, &payload_v2(VARIANT_CLASSIC, None, 0, CLAIM_UNFINISHED, &moves)));
        assert_eq!(verdict.outcome, OUTCOME_CANCELLED, "two plies is not a finished game");
        assert_eq!(verdict.score, 2, "the ply count is read at 14, not at v1's 13");
    }

    /// The same game under both versions: one outcome, two digests. That is the whole point of a version byte —
    /// the rules did not change, the format did.
    #[test]
    fn the_same_game_under_v1_and_v2_has_one_outcome_and_two_digests() {
        let moves = [mv("f2", "f3"), mv("e7", "e5"), mv("g2", "g4"), mv("d8", "h4")];
        let v1 = judge(&frame(&PLAYER, &payload_from(None, 0, CLAIM_LOSS, &moves)));
        let v2 = judge(&frame(&PLAYER, &payload_v2(VARIANT_CLASSIC, None, 0, CLAIM_LOSS, &moves)));
        assert_eq!(v1.outcome, OUTCOME_LOSS);
        assert_eq!(v1.outcome, v2.outcome, "the same mate is the same result");
        assert_eq!(v1.score, v2.score);
        assert_ne!(v1.digest, v2.digest, "and the two verdicts are in different domains");
    }

    #[test]
    fn a_v2_random_payload_reads_its_start_at_the_shifted_offset() {
        let bare = payload_v2(
            crate::board::VARIANT_RANDOM,
            Some("4k3/8/8/8/8/8/8/4K3 w - - 0 1"),
            0,
            0,
            &[],
        );
        assert_eq!(
            judge(&frame(&PLAYER, &bare)).outcome,
            OUTCOME_TIE,
            "two bare kings, from the position the payload names"
        );
    }

    #[test]
    fn an_unknown_version_or_variant_is_refused() {
        let mut unknown_version = payload(&[]);
        unknown_version[0] = 3;
        assert_eq!(judge(&frame(&PLAYER, &unknown_version)).outcome, OUTCOME_INVALID);
        let unknown_variant = payload_v2(3, None, 0, CLAIM_UNFINISHED, &[]);
        assert_eq!(judge(&frame(&PLAYER, &unknown_variant)).outcome, OUTCOME_INVALID);
    }

    /// v2 has no agreed-draw flag, and a bit it does not define is refused rather than ignored.
    #[test]
    fn v2_refuses_every_flag_bit_except_the_start() {
        let mut agreement = payload_v2(VARIANT_CLASSIC, None, 0, CLAIM_DRAW, &[]);
        agreement[12] |= FLAG_DRAW_AGREED;
        assert_eq!(judge(&frame(&PLAYER, &agreement)).outcome, OUTCOME_INVALID);
        let mut high_bit = payload_v2(VARIANT_CLASSIC, None, 0, CLAIM_UNFINISHED, &[]);
        high_bit[12] = 0x80;
        assert_eq!(judge(&frame(&PLAYER, &high_bit)).outcome, OUTCOME_INVALID);
    }

    /// The gate is gone: an anti payload is now replayed and judged. This replaces the test that pinned the
    /// refusal, so no test in the crate still claims an anti request is refused for being anti.
    #[test]
    fn an_anti_v2_payload_is_judged_instead_of_refused() {
        let moves = [mv("e2", "e4")];
        let anti = payload_v2(VARIANT_ANTI, None, 0, CLAIM_UNFINISHED, &moves);
        let verdict = judge(&frame(&PLAYER, &anti));
        assert_eq!(verdict.outcome, OUTCOME_CANCELLED, "one legal ply is an unfinished game, not a refusal");
        assert_eq!(verdict.score, 1, "and it was replayed");
    }

    /// F3 is refused because a capture exists: the end-to-end proof that the compulsory-capture rule is wired into
    /// the replay, not only into `board`.
    #[test]
    fn an_anti_v2_payload_that_ignores_a_capture_is_refused() {
        let moves = [mv("e2", "e4"), mv("d7", "d5"), mv("g1", "f3")];
        let anti = payload_v2(VARIANT_ANTI, None, 0, CLAIM_UNFINISHED, &moves);
        assert_eq!(
            judge(&frame(&PLAYER, &anti)).outcome,
            OUTCOME_INVALID,
            "after 1.e4 d5 the pawn on e4 must take on d5"
        );
    }

    /// And the same position with the capture taken is simply a game.
    #[test]
    fn an_anti_v2_payload_that_takes_the_capture_is_judged() {
        let moves = [mv("e2", "e4"), mv("d7", "d5"), mv("e4", "d5")];
        let anti = payload_v2(VARIANT_ANTI, None, 0, CLAIM_UNFINISHED, &moves);
        let verdict = judge(&frame(&PLAYER, &anti));
        assert_eq!(verdict.outcome, OUTCOME_CANCELLED);
        assert_eq!(verdict.score, 3);
    }

    // --- the Anti-Chess read-off, on positions the test builds --------------------------------------

    /// A position with everything of `colour` removed — the state a Losing Chess win is made of.
    fn without_side(mut pos: Position, colour: u8) -> Position {
        for square in 0..64usize {
            let p = pos.squares[square];
            if p != 0 && board::colour_of(p) == colour {
                pos.squares[square] = 0;
            }
        }
        pos
    }

    #[test]
    fn an_anti_player_who_lost_every_piece_has_won() {
        let empty = without_side(board::standard(), 0);
        assert_eq!(anti_outcome(&empty, 0, 0, true), OUTCOME_WIN, "White lost everything, so White has won");
        assert_eq!(anti_outcome(&empty, 1, 0, true), OUTCOME_LOSS, "the same position from the other seat");
    }

    #[test]
    fn an_anti_player_whose_opponent_lost_everything_has_lost() {
        let empty = without_side(board::standard(), 1);
        assert_eq!(anti_outcome(&empty, 0, 0, true), OUTCOME_LOSS);
    }

    #[test]
    fn a_stalemated_anti_player_has_won_and_a_stalemated_opponent_has_lost() {
        let mut pos = board::standard();
        pos.side = 0; // White to move and unable to
        assert_eq!(anti_outcome(&pos, 0, 0, false), OUTCOME_WIN);
        pos.side = 1; // Black to move and unable to
        assert_eq!(anti_outcome(&pos, 0, 0, false), OUTCOME_LOSS);
    }

    #[test]
    fn anti_draws_on_threefold_and_on_fifty_plies() {
        let mut pos = board::standard();
        assert_eq!(anti_outcome(&pos, 0, 3, true), OUTCOME_TIE);
        pos.halfmove = 100;
        assert_eq!(anti_outcome(&pos, 0, 0, true), OUTCOME_TIE);
    }

    /// The anti ladder is not v1's ladder, and the interesting part is *why it cannot be told apart* by a result.
    ///
    /// v1 has fivefold and seventy-five-move rules; anti does not. Neither could change a single outcome, because
    /// threefold and fifty plies fire first and are also draws — so what is worth pinning is that the earlier rule
    /// answers, and that no later count relabels it.
    #[test]
    fn the_earlier_draw_rule_answers_and_no_later_one_can_change_it() {
        let pos = board::standard();
        assert_eq!(anti_outcome(&pos, 0, 3, true), OUTCOME_TIE, "threefold draws");
        assert_eq!(anti_outcome(&pos, 0, 4, true), OUTCOME_TIE, "and a fifth repetition could only relabel it");
        let mut clocked = pos;
        clocked.halfmove = 150;
        assert_eq!(anti_outcome(&clocked, 0, 0, true), OUTCOME_TIE, "seventy-five plies is the fifty-move rule");
    }

    /// The order of the rules, made visible: an empty board outranks any clock.
    #[test]
    fn a_piece_less_player_wins_even_when_the_clock_would_draw() {
        let mut empty = without_side(board::standard(), 0);
        empty.halfmove = 120;
        assert_eq!(anti_outcome(&empty, 0, 3, true), OUTCOME_WIN);
    }

    // --- repetition and the clock: proved, not added ------------------------------------------------
    //
    // The counter and the history already existed; what these tests hold down is that they mean what the anti
    // ruleset needs them to mean.

    /// Eight plies of knight shuffling return the start position for the third time. No capture is ever available
    /// during the shuffle, so the compulsory-capture rule has nothing to object to and the draw is the only rule
    /// that can answer.
    #[test]
    fn threefold_ends_an_anti_game() {
        let shuffle = [
            mv("b1", "c3"),
            mv("b8", "c6"),
            mv("c3", "b1"),
            mv("c6", "b8"),
            mv("b1", "c3"),
            mv("b8", "c6"),
            mv("c3", "b1"),
            mv("c6", "b8"),
        ];
        let anti = payload_v2(VARIANT_ANTI, None, 0, CLAIM_UNFINISHED, &shuffle);
        assert_eq!(judge(&frame(&PLAYER, &anti)).outcome, OUTCOME_TIE, "the start position has occurred three times");
    }

    #[test]
    fn a_repetition_that_is_not_the_third_one_is_just_a_game() {
        let half = [mv("b1", "c3"), mv("b8", "c6"), mv("c3", "b1"), mv("c6", "b8")];
        let anti = payload_v2(VARIANT_ANTI, None, 0, CLAIM_UNFINISHED, &half);
        assert_eq!(judge(&frame(&PLAYER, &anti)).outcome, OUTCOME_CANCELLED, "twice is not three times");
    }

    /// The dead position, wired into the read-off: two opposite-coloured bishops and nothing else is a draw.
    #[test]
    fn a_dead_position_is_a_draw() {
        let mut pos = board::standard();
        for square in 0..64usize {
            pos.squares[square] = 0;
        }
        pos.squares[7] = board::piece(board::WHITE, board::BISHOP); // h1, light
        pos.squares[0] = board::piece(board::BLACK, board::BISHOP); // a1, dark
        assert_eq!(anti_outcome(&pos, 0, 0, true), OUTCOME_TIE);
        // And it is reachable only as the last rule: with pieces still fighting, the game goes on.
        assert_eq!(anti_outcome(&board::standard(), 0, 0, true), OUTCOME_CANCELLED);
    }

    /// The v2 verdict digest, pinned: the domain is `UltraChess/result/v2`, and these 32 bytes are what the module
    /// produced for the `anti/legal-move` vector (`e2e4` from the standard position). A change to the domain, the
    /// encoding or the read-off moves this literal, which is the point — v1's digests are pinned by the 19
    /// canonical vectors, and v2 needs its own.
    #[test]
    fn a_v2_verdict_is_pinned_to_its_bytes() {
        const PINNED: &str = "18c12805be943bf96b15f321afa9af2a0ad4c107dc3278088c32ae1365443287";
        let mut expected = [0u8; 32];
        for (index, byte) in expected.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&PINNED[index * 2..index * 2 + 2], 16).expect("two hex digits");
        }
        let anti = payload_v2(VARIANT_ANTI, None, 0, CLAIM_UNFINISHED, &[mv("e2", "e4")]);
        let verdict = judge(&frame(&PLAYER, &anti));
        assert_eq!(verdict.outcome, OUTCOME_CANCELLED);
        assert_eq!(verdict.score, 1);
        assert_eq!(verdict.digest, expected, "the v2 domain and encoding are pinned here");
    }

    #[test]
    fn the_fifty_move_boundary_is_exactly_one_hundred() {
        let mut pos = board::standard();
        pos.halfmove = 99;
        assert_eq!(anti_outcome(&pos, 0, 0, true), OUTCOME_CANCELLED, "ninety-nine plies is not the rule");
        pos.halfmove = 100;
        assert_eq!(anti_outcome(&pos, 0, 0, true), OUTCOME_TIE, "one hundred is");
    }

    /// A refusal carries no reason in the ABI, so the two anti refusals below are distinguished by what they are
    /// testing, not by their bytes: one is caught by the start rule in the parser, the other by the gate.
    #[test]
    fn an_anti_v2_payload_may_not_carry_a_start() {
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let with_start = payload_v2(VARIANT_ANTI, Some(fen), 0, 0, &[]);
        assert_eq!(judge(&frame(&PLAYER, &with_start)).outcome, OUTCOME_INVALID);
        // The same payload without a start is judged, not refused: the start is the only thing this rule is about.
        let without_start = payload_v2(VARIANT_ANTI, None, 0, CLAIM_WIN, &[]);
        assert_eq!(judge(&frame(&PLAYER, &without_start)).outcome, OUTCOME_CANCELLED);
    }
}
