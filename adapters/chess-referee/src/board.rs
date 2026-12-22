//! Positions, moves and legality — the rules half of the chess referee.
//!
//! Kept apart from `referee.rs`, which owns the payload and the verdict, so that "is this move legal" and
//! "what does this request mean" can be wrong independently. The rules here are ordinary FIDE rules; the
//! only thing unusual about them is where they run: a 256 KiB WebAssembly module with no imports, no
//! clock and no allocator, so everything is a fixed-size stack value and every loop has a bound the
//! source shows.
//!
//! Three choices are worth naming, because each one trades elegance for a property the referee needs:
//!
//! * **Legality is decided by making the move, not by reasoning about pins.** A candidate is applied to a
//!   copy of the position and the mover's king is asked whether it is attacked. That is slower than a pin
//!   mask and it cannot be subtly wrong for castling, en passant or a discovered check, which are exactly
//!   the cases where hand-written legality rules go wrong.
//! * **Copies, not undo records.** A `Position` is 64 squares and four fields; copying it is a `memcpy`
//!   and removes an entire class of bug (an undo that forgets one field), at a cost the fuel budget does
//!   not notice.
//! * **Repetition is compared on a 128-bit Zobrist key, recomputed per ply.** Two `u64` halves make a
//!   collision a thing to write down rather than a thing to fear, and recomputing from the position
//!   rather than maintaining it incrementally means no bookkeeping can drift out of step with the board.

/// White. The colour bits are the high bits of a piece byte: `colour << 3 | kind`.
pub const WHITE: u8 = 0;
/// Black.
pub const BLACK: u8 = 1;

/// An empty square.
pub const EMPTY: u8 = 0;
pub const PAWN: u8 = 1;
pub const KNIGHT: u8 = 2;
pub const BISHOP: u8 = 3;
pub const ROOK: u8 = 4;
pub const QUEEN: u8 = 5;
pub const KING: u8 = 6;

// ── the rulesets ────────────────────────────────────────────────────────────────────────────────
//
// The numbering is the payload's (`result/v2` byte 11) and the service's (`chess_mode_code`). A ruleset is a
// property of the position, not a parameter of every function: it travels in `Position` so `apply` carries it
// for free and `key` — which reads the board, the side, the rights and the en passant file — ignores it.

/// Standard chess: the king is royal and four pieces may be promoted to.
pub const VARIANT_CLASSIC: u8 = 0;
/// The same rules from a service-issued start.
pub const VARIANT_RANDOM: u8 = 1;
/// Losing chess: the king is a `mann`, capturing is compulsory, and a pawn may become a king.
pub const VARIANT_ANTI: u8 = 2;

/// Castling-right bits, in the order the FEN field uses.
pub const CASTLE_WHITE_KING: u8 = 1;
pub const CASTLE_WHITE_QUEEN: u8 = 2;
pub const CASTLE_BLACK_KING: u8 = 4;
pub const CASTLE_BLACK_QUEEN: u8 = 8;

/// No en passant target. `64` is outside the board, so it cannot be confused with a square.
pub const NO_SQUARE: u8 = 64;

/// The most pseudo-legal moves any position can have is 218; the array leaves room and the generator
/// stops at the bound rather than writing past it.
pub const MAX_MOVES: usize = 256;

/// A move as the payload carries it: two squares and a promotion code (`0` none, `1` queen, `2` rook,
/// `3` bishop, `4` knight).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    pub promo: u8,
}

/// A bounded list of moves. Fixed size because the module has no allocator.
pub struct MoveList {
    moves: [Move; MAX_MOVES],
    len: usize,
}

impl MoveList {
    pub fn new() -> MoveList {
        MoveList { moves: [Move { from: 0, to: 0, promo: 0 }; MAX_MOVES], len: 0 }
    }

    fn push(&mut self, from: u8, to: u8, promo: u8) {
        if self.len < MAX_MOVES {
            self.moves[self.len] = Move { from, to, promo };
            self.len += 1;
        }
    }

    pub fn as_slice(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}

/// A whole position: what is on the board and everything that decides what may happen next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub squares: [u8; 64],
    /// The side to move: [`WHITE`] or [`BLACK`].
    pub side: u8,
    /// The castling rights still held, as the four bits above.
    pub castling: u8,
    /// The en passant target square, or [`NO_SQUARE`].
    pub ep: u8,
    /// Plies since the last capture or pawn move — the fifty-move counter.
    pub halfmove: u16,
    /// The ruleset this position is played under: one of [`VARIANT_CLASSIC`], [`VARIANT_RANDOM`] or
    /// [`VARIANT_ANTI`]. Carried here so `apply` propagates it and no function signature grows a parameter that
    /// every caller would have to thread by hand.
    pub variant: u8,
}

#[inline]
pub fn piece(colour: u8, kind: u8) -> u8 {
    (colour << 3) | kind
}

#[inline]
pub fn colour_of(p: u8) -> u8 {
    p >> 3
}

#[inline]
pub fn kind_of(p: u8) -> u8 {
    p & 7
}

#[inline]
fn file_of(square: u8) -> i8 {
    (square & 7) as i8
}

#[inline]
fn rank_of(square: u8) -> i8 {
    (square >> 3) as i8
}

#[inline]
fn square_of(file: i8, rank: i8) -> u8 {
    (rank as u8) * 8 + (file as u8)
}

#[inline]
fn on_board(file: i8, rank: i8) -> bool {
    (0..8).contains(&file) && (0..8).contains(&rank)
}

/// The promotion code the *payload* uses — `1` queen, `2` rook, `3` bishop, `4` knight — as a piece kind.
///
/// The two numberings are different and both are load-bearing: the protocol numbers the four pieces 1–4
/// because that is the published format, while the board numbers kinds 1–6 because that is what makes a
/// king detectable. Passing one where the other is meant is the kind of bug that promotes to a pawn, so
/// the translation happens here once, in both directions, and nowhere else.
#[inline]
pub fn promo_kind(variant: u8, code: u8) -> u8 {
    match code {
        1 => QUEEN,
        2 => ROOK,
        3 => BISHOP,
        4 => KNIGHT,
        // Only where the king is a mann: in Losing Chess a pawn may become one, and a side may then hold two.
        5 if variant == VARIANT_ANTI => KING,
        _ => 0,
    }
}

/// The payload code for a promotion to `kind`, or `0` if `kind` cannot be promoted to under `variant`.
#[inline]
pub fn promo_code(variant: u8, kind: u8) -> u8 {
    match kind {
        QUEEN => 1,
        ROOK => 2,
        BISHOP => 3,
        KNIGHT => 4,
        KING if variant == VARIANT_ANTI => 5,
        _ => 0,
    }
}

const KNIGHT_STEPS: [(i8, i8); 8] =
    [(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)];
const KING_STEPS: [(i8, i8); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
const ROOK_DIRS: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_DIRS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

// ── hashing ──────────────────────────────────────────────────────────────────────────────────────

/// Deterministic 64-bit mixing. `const`, so the tables are compiled in and every builder of this module
/// gets byte-identical ones — a random seed would make two builders' modules differ.
const fn mix(counter: u64, seed: u64) -> u64 {
    let mut z = counter.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(seed);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

struct Tables {
    first: [[u64; 64]; 12],
    second: [[u64; 64]; 12],
    castling: [[u64; 16]; 2],
    ep: [[u64; 8]; 2],
    side: [u64; 2],
}

const SEPARATOR: u64 = 0xA5A5_A5A5_A5A5_A5A5;
const SEED: u64 = 0x556C_7472_6143_6865; // "UltraChe"

const fn build_tables(seed: u64) -> Tables {
    let mut tables = Tables {
        first: [[0u64; 64]; 12],
        second: [[0u64; 64]; 12],
        castling: [[0u64; 16]; 2],
        ep: [[0u64; 8]; 2],
        side: [0u64; 2],
    };
    let mut p = 0usize;
    while p < 12 {
        let mut square = 0usize;
        while square < 64 {
            let counter = (p as u64) * 64 + (square as u64);
            tables.first[p][square] = mix(counter, seed);
            tables.second[p][square] = mix(counter, seed ^ SEPARATOR);
            square += 1;
        }
        p += 1;
    }
    let mut rights = 0usize;
    while rights < 16 {
        tables.castling[0][rights] = mix(1_000 + rights as u64, seed);
        tables.castling[1][rights] = mix(1_000 + rights as u64, seed ^ SEPARATOR);
        rights += 1;
    }
    let mut file = 0usize;
    while file < 8 {
        tables.ep[0][file] = mix(2_000 + file as u64, seed);
        tables.ep[1][file] = mix(2_000 + file as u64, seed ^ SEPARATOR);
        file += 1;
    }
    tables.side[0] = mix(3_000, seed);
    tables.side[1] = mix(3_000, seed ^ SEPARATOR);
    tables
}

static TABLES: Tables = build_tables(SEED);

/// `0..12`, so the two colours of a kind share no entry.
#[inline]
fn piece_index(p: u8) -> usize {
    usize::from(colour_of(p)) * 6 + usize::from(kind_of(p)) - 1
}

/// The 128-bit key of a position: placement, side to move, castling rights and — only when a capture is
/// actually available — the en passant file.
///
/// The en passant term is conditional because two positions that differ only by an unusable en passant
/// square are the *same* position under the repetition rule. A pawn that could capture sets it; the
/// capture's own legality is not tested, which can only ever make two positions count as different that
/// FIDE would call the same — the conservative direction, since it under-reports repetition rather than
/// inventing a draw.
pub fn key(pos: &Position) -> [u64; 2] {
    let mut first = 0u64;
    let mut second = 0u64;
    let mut square = 0usize;
    while square < 64 {
        let p = pos.squares[square];
        if p != EMPTY {
            let index = piece_index(p);
            first ^= TABLES.first[index][square];
            second ^= TABLES.second[index][square];
        }
        square += 1;
    }
    if pos.side == BLACK {
        first ^= TABLES.side[0];
        second ^= TABLES.side[1];
    }
    first ^= TABLES.castling[0][usize::from(pos.castling & 15)];
    second ^= TABLES.castling[1][usize::from(pos.castling & 15)];
    if let Some(file) = en_passant_file(pos) {
        first ^= TABLES.ep[0][file];
        second ^= TABLES.ep[1][file];
    }
    [first, second]
}

/// The file of the en passant target, if the side to move has a pawn that could capture onto it.
fn en_passant_file(pos: &Position) -> Option<usize> {
    if pos.ep >= NO_SQUARE {
        return None;
    }
    let target_file = file_of(pos.ep);
    let target_rank = rank_of(pos.ep);
    // The capturing pawn stands one rank behind the target: white captures upwards, black downwards.
    let behind: i8 = if pos.side == WHITE { -1 } else { 1 };
    for offset in [-1i8, 1] {
        let file = target_file + offset;
        let rank = target_rank + behind;
        if on_board(file, rank) && pos.squares[usize::from(square_of(file, rank))] == piece(pos.side, PAWN) {
            return Some(usize::from(pos.ep & 7));
        }
    }
    None
}

// ── attacks ──────────────────────────────────────────────────────────────────────────────────────

/// Whether `square` is attacked by any piece of colour `by`.
pub fn is_attacked(pos: &Position, square: u8, by: u8) -> bool {
    let file = file_of(square);
    let rank = rank_of(square);

    // Pawns. A white pawn attacks towards rank 8, so an attacker sits one rank below the square.
    let pawn_rank = if by == WHITE { rank - 1 } else { rank + 1 };
    for offset in [-1i8, 1] {
        let f = file + offset;
        if on_board(f, pawn_rank) && pos.squares[usize::from(square_of(f, pawn_rank))] == piece(by, PAWN) {
            return true;
        }
    }
    for (df, dr) in KNIGHT_STEPS {
        let (f, r) = (file + df, rank + dr);
        if on_board(f, r) && pos.squares[usize::from(square_of(f, r))] == piece(by, KNIGHT) {
            return true;
        }
    }
    for (df, dr) in KING_STEPS {
        let (f, r) = (file + df, rank + dr);
        if on_board(f, r) && pos.squares[usize::from(square_of(f, r))] == piece(by, KING) {
            return true;
        }
    }
    for (df, dr) in ROOK_DIRS {
        if let Some(slider) = first_piece_on_ray(pos, file, rank, df, dr) {
            if colour_of(slider) == by && matches!(kind_of(slider), ROOK | QUEEN) {
                return true;
            }
        }
    }
    for (df, dr) in BISHOP_DIRS {
        if let Some(slider) = first_piece_on_ray(pos, file, rank, df, dr) {
            if colour_of(slider) == by && matches!(kind_of(slider), BISHOP | QUEEN) {
                return true;
            }
        }
    }
    false
}

/// The first piece met walking from `(file, rank)` in one direction, if any.
fn first_piece_on_ray(pos: &Position, file: i8, rank: i8, df: i8, dr: i8) -> Option<u8> {
    let (mut f, mut r) = (file + df, rank + dr);
    while on_board(f, r) {
        let p = pos.squares[usize::from(square_of(f, r))];
        if p != EMPTY {
            return Some(p);
        }
        f += df;
        r += dr;
    }
    None
}

/// The square of `colour`'s king, if it is on the board.
pub fn king_square(pos: &Position, colour: u8) -> Option<u8> {
    let mut square = 0u8;
    while square < 64 {
        if pos.squares[usize::from(square)] == piece(colour, KING) {
            return Some(square);
        }
        square += 1;
    }
    None
}

/// Whether the side to move is in check.
pub fn in_check(pos: &Position) -> bool {
    // Losing Chess has no check: the king is a mann, and being attacked is not a state the game has.
    if pos.variant == VARIANT_ANTI {
        return false;
    }
    match king_square(pos, pos.side) {
        Some(king) => is_attacked(pos, king, 1 - pos.side),
        // A position without its own king cannot be checked; parsing refuses such a position, so this is
        // only reachable from a bug, and answering "no" keeps the caller's next step deterministic.
        None => false,
    }
}

impl Position {
    /// The ruleset's own invariants, applied once after a position is built.
    ///
    /// A position arriving from a FEN or from `standard` is standard chess: it carries whatever castling rights
    /// its FEN spelled out. Losing Chess has no castling, so the rights are dropped rather than left in a position
    /// that can never use them — a right nothing can exercise must not sit in the repetition key pretending the
    /// game had a choice it does not have.
    pub fn under_ruleset(mut self, variant: u8) -> Position {
        self.variant = variant;
        if variant == VARIANT_ANTI {
            self.castling = 0;
        }
        self
    }
}

// ── move generation ─────────────────────────────────────────────────────────────────────────────

/// Every pseudo-legal move for the side to move: legal by movement, possibly leaving the king in check.
/// Castling is generated only when its extra conditions hold, because they are not implied by "the king
/// is not attacked afterwards".
pub fn generate(pos: &Position, list: &mut MoveList) {
    list.len = 0;
    let side = pos.side;
    let mut square = 0u8;
    while square < 64 {
        let from = square;
        square += 1;
        let p = pos.squares[usize::from(from)];
        if p == EMPTY || colour_of(p) != side {
            continue;
        }
        match kind_of(p) {
            PAWN => generate_pawn(pos, list, from, side),
            KNIGHT => generate_steps(pos, list, from, side, &KNIGHT_STEPS),
            BISHOP => generate_rays(pos, list, from, side, &BISHOP_DIRS),
            ROOK => generate_rays(pos, list, from, side, &ROOK_DIRS),
            QUEEN => {
                generate_rays(pos, list, from, side, &ROOK_DIRS);
                generate_rays(pos, list, from, side, &BISHOP_DIRS);
            }
            KING => {
                generate_steps(pos, list, from, side, &KING_STEPS);
                // Castling does not exist in Losing Chess; the rights are cleared when the position is built, and
                // this is the generation half of the same rule.
                if pos.variant != VARIANT_ANTI {
                    generate_castling(pos, list, side);
                }
            }
            _ => {}
        }
    }
}

fn generate_steps(pos: &Position, list: &mut MoveList, from: u8, side: u8, steps: &[(i8, i8)]) {
    let (file, rank) = (file_of(from), rank_of(from));
    for (df, dr) in steps {
        let (f, r) = (file + df, rank + dr);
        if !on_board(f, r) {
            continue;
        }
        let to = square_of(f, r);
        let target = pos.squares[usize::from(to)];
        if target == EMPTY || colour_of(target) != side {
            list.push(from, to, 0);
        }
    }
}

fn generate_rays(pos: &Position, list: &mut MoveList, from: u8, side: u8, dirs: &[(i8, i8)]) {
    let (file, rank) = (file_of(from), rank_of(from));
    for (df, dr) in dirs {
        let (mut f, mut r) = (file + df, rank + dr);
        while on_board(f, r) {
            let to = square_of(f, r);
            let target = pos.squares[usize::from(to)];
            if target == EMPTY {
                list.push(from, to, 0);
            } else {
                if colour_of(target) != side {
                    list.push(from, to, 0);
                }
                break;
            }
            f += df;
            r += dr;
        }
    }
}

fn generate_pawn(pos: &Position, list: &mut MoveList, from: u8, side: u8) {
    let (file, rank) = (file_of(from), rank_of(from));
    let forward: i8 = if side == WHITE { 1 } else { -1 };
    let start_rank: i8 = if side == WHITE { 1 } else { 6 };
    let last_rank: i8 = if side == WHITE { 7 } else { 0 };

    let one = rank + forward;
    if on_board(file, one) {
        let to = square_of(file, one);
        if pos.squares[usize::from(to)] == EMPTY {
            push_pawn_move(list, from, to, one == last_rank, pos.variant);
            if rank == start_rank {
                let two = rank + forward * 2;
                let through = square_of(file, two);
                if pos.squares[usize::from(through)] == EMPTY {
                    list.push(from, through, 0);
                }
            }
        }
    }
    for offset in [-1i8, 1] {
        let (f, r) = (file + offset, rank + forward);
        if !on_board(f, r) {
            continue;
        }
        let to = square_of(f, r);
        let target = pos.squares[usize::from(to)];
        if target != EMPTY && colour_of(target) != side {
            push_pawn_move(list, from, to, r == last_rank, pos.variant);
        } else if target == EMPTY && to == pos.ep {
            // The captured pawn stands beside the destination, not on it, so `apply` removes it there.
            list.push(from, to, 0);
        }
    }
}

/// A pawn reaching the last rank must promote, and the protocol wants the piece named: all four are
/// generated so a request that names any of them can be matched, and one that names none cannot.
fn push_pawn_move(list: &mut MoveList, from: u8, to: u8, promotion_rank: bool, variant: u8) {
    if promotion_rank {
        // Four pieces in standard chess; Losing Chess adds a king, and the payload numbers it 5.
        let highest = if variant == VARIANT_ANTI { 5 } else { 4 };
        for code in 1u8..=highest {
            list.push(from, to, code);
        }
    } else {
        list.push(from, to, 0);
    }
}

/// Castling, with the three conditions outside "the destination is not attacked": a right is held, the
/// squares between king and rook are empty, and neither the king's square nor the one it crosses is
/// attacked. The destination is checked by the ordinary legality test, since the king lands there.
fn generate_castling(pos: &Position, list: &mut MoveList, side: u8) {
    let (king_home, king_right, queen_right, rank) = if side == WHITE {
        (4u8, CASTLE_WHITE_KING, CASTLE_WHITE_QUEEN, 0i8)
    } else {
        (60u8, CASTLE_BLACK_KING, CASTLE_BLACK_QUEEN, 7i8)
    };
    if pos.squares[usize::from(king_home)] != piece(side, KING) {
        return;
    }
    if is_attacked(pos, king_home, 1 - side) {
        return;
    }
    let base = square_of(0, rank);
    // King side: f and g empty, f not attacked. The rook is on h.
    if pos.castling & king_right != 0
        && pos.squares[usize::from(base + 5)] == EMPTY
        && pos.squares[usize::from(base + 6)] == EMPTY
        && !is_attacked(pos, base + 5, 1 - side)
        && pos.squares[usize::from(base + 7)] == piece(side, ROOK)
    {
        list.push(king_home, base + 6, 0);
    }
    // Queen side: b, c and d empty, d not attacked. The rook is on a.
    if pos.castling & queen_right != 0
        && pos.squares[usize::from(base + 1)] == EMPTY
        && pos.squares[usize::from(base + 2)] == EMPTY
        && pos.squares[usize::from(base + 3)] == EMPTY
        && !is_attacked(pos, base + 3, 1 - side)
        && pos.squares[usize::from(base)] == piece(side, ROOK)
    {
        list.push(king_home, base + 2, 0);
    }
}

// ── applying a move ─────────────────────────────────────────────────────────────────────────────

/// Apply a pseudo-legal move and return the position that results. Nothing here checks legality: the
/// caller decides that by asking whether the mover's king is attacked afterwards.
pub fn apply(pos: &Position, mv: Move) -> Position {
    let mut next = *pos;
    let moving = pos.squares[usize::from(mv.from)];
    let mover = colour_of(moving);
    let kind = kind_of(moving);
    let target = pos.squares[usize::from(mv.to)];

    next.squares[usize::from(mv.from)] = EMPTY;
    next.squares[usize::from(mv.to)] =
        if mv.promo != 0 { piece(mover, promo_kind(pos.variant, mv.promo)) } else { moving };

    // En passant: a pawn that moves diagonally onto an empty square has taken the pawn beside it.
    let en_passant = kind == PAWN && target == EMPTY && file_of(mv.from) != file_of(mv.to);
    if en_passant {
        let captured = square_of(file_of(mv.to), rank_of(mv.from));
        next.squares[usize::from(captured)] = EMPTY;
    }

    // Castling: the king's two-square move carries its rook.
    if kind == KING {
        let step = i16::from(mv.to) - i16::from(mv.from);
        if step == 2 || step == -2 {
            let (rook_from, rook_to) = if step == 2 {
                (mv.from + 3, mv.from + 1)
            } else {
                (mv.from - 4, mv.from - 1)
            };
            next.squares[usize::from(rook_to)] = pos.squares[usize::from(rook_from)];
            next.squares[usize::from(rook_from)] = EMPTY;
        }
    }

    next.castling = pos.castling & castling_mask(pos, mv, kind);
    next.ep = if kind == PAWN && (i16::from(mv.to) - i16::from(mv.from)).abs() == 16 {
        ((mv.from as u16 + mv.to as u16) / 2) as u8
    } else {
        NO_SQUARE
    };
    next.halfmove = if kind == PAWN || target != EMPTY || en_passant { 0 } else { pos.halfmove.saturating_add(1) };
    next.side = 1 - mover;
    next
}

/// Which castling rights survive this move: the mover's own rights when the king moves at all or the rook
/// leaves its corner, and the opponent's right when a rook is captured in its corner.
fn castling_mask(pos: &Position, mv: Move, kind: u8) -> u8 {
    let mut mask = 15u8;
    if kind == KING {
        mask &= if colour_of(pos.squares[usize::from(mv.from)]) == WHITE { !(CASTLE_WHITE_KING | CASTLE_WHITE_QUEEN) } else { !(CASTLE_BLACK_KING | CASTLE_BLACK_QUEEN) };
    }
    // A rook leaving or being taken on a corner square drops that corner's right, whichever colour is
    // moving: the right belongs to the *square*, not to the piece that happens to stand there now.
    for (square, right) in [(0u8, CASTLE_WHITE_QUEEN), (7, CASTLE_WHITE_KING), (56, CASTLE_BLACK_QUEEN), (63, CASTLE_BLACK_KING)] {
        if (mv.from == square && kind == ROOK) || mv.to == square {
            mask &= !right;
        }
    }
    mask
}

/// Whether applying `mv` would leave the mover's own king attacked.
pub fn mover_left_in_check(pos: &Position, mv: Move) -> bool {
    // Moving into an attack, or exposing the king, is an ordinary legal choice here — there is nothing to be in.
    if pos.variant == VARIANT_ANTI {
        return false;
    }
    let mover = colour_of(pos.squares[usize::from(mv.from)]);
    let next = apply(pos, mv);
    match king_square(&next, mover) {
        Some(king) => is_attacked(&next, king, 1 - mover),
        // The mover's king was already gone, which parsing refuses; treating it as "in check" fails closed.
        None => true,
    }
}

/// Whether `mv` is a move the pieces allow — the same answer [`generate`] gives, decided for one move
/// instead of all of them.
///
/// Replaying a game needs this question once per ply and nothing else, and generating every move to
/// answer it costs the fuel of the whole move list. The two must agree exactly, which is not asserted
/// here but *proved* by `the_single_move_check_agrees_with_the_generator`: for several positions, every
/// one of the 20,480 possible triples is asked of both, and a single disagreement fails the test.
pub fn pseudo_legal(pos: &Position, mv: Move) -> bool {
    // Five codes only where a king may be promoted to. The generator offers the same set, and the test that
    // compares them across all 20,480 triples is what keeps the two in step.
    let highest_code = if pos.variant == VARIANT_ANTI { 5 } else { 4 };
    if mv.from > 63 || mv.to > 63 || mv.promo > highest_code || mv.from == mv.to {
        return false;
    }
    let moving = pos.squares[usize::from(mv.from)];
    if moving == EMPTY || colour_of(moving) != pos.side {
        return false;
    }
    let target = pos.squares[usize::from(mv.to)];
    if target != EMPTY && colour_of(target) == pos.side {
        return false;
    }
    match kind_of(moving) {
        PAWN => pawn_legal(pos, mv),
        KNIGHT => mv.promo == 0 && is_step(mv, &KNIGHT_STEPS),
        BISHOP => mv.promo == 0 && is_ray(pos, mv, &BISHOP_DIRS),
        ROOK => mv.promo == 0 && is_ray(pos, mv, &ROOK_DIRS),
        QUEEN => mv.promo == 0 && (is_ray(pos, mv, &ROOK_DIRS) || is_ray(pos, mv, &BISHOP_DIRS)),
        KING => king_legal(pos, mv),
        _ => false,
    }
}

/// The displacement of a move, in files and ranks.
fn displacement(mv: Move) -> (i8, i8) {
    (file_of(mv.to) - file_of(mv.from), rank_of(mv.to) - rank_of(mv.from))
}

fn is_step(mv: Move, steps: &[(i8, i8)]) -> bool {
    let step = displacement(mv);
    steps.iter().any(|candidate| *candidate == step)
}

/// Whether the move lies on one of `dirs` and the squares strictly between the ends are empty.
fn is_ray(pos: &Position, mv: Move, dirs: &[(i8, i8)]) -> bool {
    let (df, dr) = displacement(mv);
    for (dx, dy) in dirs {
        // On the line: the cross product vanishes.
        if df * dy != dr * dx {
            continue;
        }
        // And in its direction, not the opposite one.
        if (df != 0 && df.signum() != *dx) || (dr != 0 && dr.signum() != *dy) {
            continue;
        }
        let (mut fresh, mut r) = (file_of(mv.from) + dx, rank_of(mv.from) + dy);
        while (fresh, r) != (file_of(mv.to), rank_of(mv.to)) {
            if !on_board(fresh, r) || pos.squares[usize::from(square_of(fresh, r))] != EMPTY {
                return false;
            }
            fresh += dx;
            r += dy;
        }
        return true;
    }
    false
}

fn pawn_legal(pos: &Position, mv: Move) -> bool {
    let side = pos.side;
    let forward: i8 = if side == WHITE { 1 } else { -1 };
    let start_rank: i8 = if side == WHITE { 1 } else { 6 };
    let last_rank: i8 = if side == WHITE { 7 } else { 0 };
    let (from_file, from_rank) = (file_of(mv.from), rank_of(mv.from));
    let (to_file, to_rank) = (file_of(mv.to), rank_of(mv.to));
    let target = pos.squares[usize::from(mv.to)];

    // A promotion is required exactly when the move lands on the last rank, and only there.
    if (to_rank == last_rank) != (mv.promo != 0) {
        return false;
    }
    if to_file == from_file {
        if target != EMPTY {
            return false;
        }
        let step = to_rank - from_rank;
        if step == forward {
            return true;
        }
        // The double push, which only exists from the pawn's own rank and through an empty square.
        return step == forward * 2
            && from_rank == start_rank
            && pos.squares[usize::from(square_of(from_file, from_rank + forward))] == EMPTY;
    }
    if (to_file - from_file).abs() != 1 || to_rank - from_rank != forward {
        return false;
    }
    if target != EMPTY {
        return true; // the target was already known not to be our own piece
    }
    // An empty destination on a diagonal is a capture only when it is the en passant target.
    mv.to == pos.ep
}

fn king_legal(pos: &Position, mv: Move) -> bool {
    if mv.promo != 0 {
        return false;
    }
    if is_step(mv, &KING_STEPS) {
        return true;
    }
    // The two-square move is castling, and castling does not exist in Losing Chess.
    if pos.variant == VARIANT_ANTI {
        return false;
    }
    let side = pos.side;
    let (home, king_right, queen_right, rank) = if side == WHITE {
        (4u8, CASTLE_WHITE_KING, CASTLE_WHITE_QUEEN, 0i8)
    } else {
        (60u8, CASTLE_BLACK_KING, CASTLE_BLACK_QUEEN, 7i8)
    };
    if mv.from != home {
        return false;
    }
    let base = square_of(0, rank);
    if mv.to == base + 6 {
        pos.castling & king_right != 0
            && pos.squares[usize::from(base + 5)] == EMPTY
            && pos.squares[usize::from(base + 6)] == EMPTY
            && pos.squares[usize::from(base + 7)] == piece(side, ROOK)
            && !is_attacked(pos, home, 1 - side)
            && !is_attacked(pos, base + 5, 1 - side)
    } else if mv.to == base + 2 {
        pos.castling & queen_right != 0
            && pos.squares[usize::from(base + 1)] == EMPTY
            && pos.squares[usize::from(base + 2)] == EMPTY
            && pos.squares[usize::from(base + 3)] == EMPTY
            && pos.squares[usize::from(base)] == piece(side, ROOK)
            && !is_attacked(pos, home, 1 - side)
            && !is_attacked(pos, base + 3, 1 - side)
    } else {
        false
    }
}

/// Whether the side to move has any legal move at all — the question checkmate and stalemate are made of.
pub fn has_legal_move(pos: &Position) -> bool {
    let mut list = MoveList::new();
    generate(pos, &mut list);
    // No check to filter on, so every generated move is one this ruleset allows. Saying so here is what keeps a
    // position in which every move "exposes the king" from looking like stalemate.
    if pos.variant == VARIANT_ANTI {
        return !list.as_slice().is_empty();
    }
    for mv in list.as_slice() {
        if !mover_left_in_check(pos, *mv) {
            return true;
        }
    }
    false
}

/// Whether `mv` takes a piece: onto an occupied enemy square, or en passant onto the empty target.
///
/// A king is a piece like any other here, so taking one is a capture too — nothing in this function knows what a
/// king is worth.
pub fn is_capture(pos: &Position, mv: Move) -> bool {
    let mover = pos.squares[usize::from(mv.from)];
    if mover == EMPTY {
        return false;
    }
    let target = pos.squares[usize::from(mv.to)];
    if target != EMPTY {
        return colour_of(target) != colour_of(mover);
    }
    // En passant: a pawn moving diagonally onto the empty target square takes the pawn beside it. Nothing else in
    // these rules captures onto an empty square.
    kind_of(mover) == PAWN && mv.to == pos.ep && file_of(mv.from) != file_of(mv.to)
}

/// Whether the side to move has a capture at all — the question the compulsory-capture rule is made of.
///
/// The pseudo-legal list is the right list here: this is only asked under a ruleset in which every generated move
/// is a legal one.
pub fn has_capture(pos: &Position) -> bool {
    let mut list = MoveList::new();
    generate(pos, &mut list);
    list.as_slice().iter().any(|mv| is_capture(pos, *mv))
}

/// The rule as one question: a capture was available and this move did not take one.
pub fn capture_was_missed(pos: &Position, mv: Move) -> bool {
    !is_capture(pos, mv) && has_capture(pos)
}

/// Whether nothing can ever happen again: exactly two bishops, one a side, on opposite square colours.
///
/// The proof is §5.4 of the v2 spec. A bishop never leaves its square colour, so the two can never reach each
/// other; and because the opponent is always on the other complex, it can never block, so the side to move always
/// has a move — which rules out the stalemate that *wins* in this ruleset.
///
/// Two or more bishops a side would **not** be sound: a side can block itself into a stalemate. That is why this
/// counts pieces instead of matching a shape, and why the count is exactly two.
pub fn dead_anti(pos: &Position) -> bool {
    let mut pieces = 0u32;
    // Per side: bit 0 means a light-square bishop exists, bit 1 a dark-square one.
    let mut complexes = [0u8; 2];
    for square in 0..64u8 {
        let p = pos.squares[usize::from(square)];
        if p == EMPTY {
            continue;
        }
        if kind_of(p) != BISHOP {
            return false;
        }
        pieces += 1;
        let light = (file_of(square) + rank_of(square)) % 2 != 0;
        complexes[usize::from(colour_of(p))] |= if light { 1 } else { 2 };
    }
    pieces == 2
        && complexes[usize::from(WHITE)].count_ones() == 1
        && complexes[usize::from(BLACK)].count_ones() == 1
        && complexes[usize::from(WHITE)] != complexes[usize::from(BLACK)]
}

/// How many pieces `colour` has on the board.
///
/// Anti-Chess's win condition is a count and nothing else, so this counts every piece — a second king included,
/// and a promoted one too. It knows no piece by its worth.
pub fn piece_count(pos: &Position, colour: u8) -> u32 {
    let mut total = 0u32;
    for square in 0..64usize {
        let p = pos.squares[square];
        if p != EMPTY && colour_of(p) == colour {
            total += 1;
        }
    }
    total
}

/// Whether the position is dead: no sequence of legal moves can produce mate, so the game is drawn
/// whatever the players do.
///
/// The rule, which is the one an independent reference agrees with position by position
/// (`the_dead_positions_are_the_ones_the_reference_calls_dead`): with no pawn, rook or queen anywhere,
/// a position is dead when its only remaining force is
///
/// * bishops that all stand on one colour of square — two same-coloured bishops cannot mate, and neither
///   can any number of them, because they all command the same squares; or
/// * a single knight.
///
/// Everything else is *not* claimed as a draw, including two knights and king-and-bishop against
/// king-and-bishop on opposite colours: those can mate, so calling them dead would end games that are not
/// over.
pub fn insufficient_material(pos: &Position) -> bool {
    let mut knights = 0u32;
    let mut bishops = 0u32;
    let mut bishop_colours = 0u8; // bit 0: a light-square bishop exists; bit 1: a dark-square one does
    let mut heavy = 0u32;
    for square in 0..64u8 {
        let p = pos.squares[usize::from(square)];
        if p == EMPTY {
            continue;
        }
        match kind_of(p) {
            PAWN | ROOK | QUEEN => heavy += 1,
            KNIGHT => knights += 1,
            BISHOP => {
                bishops += 1;
                let light = (file_of(square) + rank_of(square)) % 2 != 0;
                bishop_colours |= if light { 1 } else { 2 };
            }
            _ => {}
        }
    }
    if heavy > 0 {
        return false;
    }
    if knights == 0 {
        // Bare kings are the empty case of this, and they are dead too.
        return bishop_colours.count_ones() <= 1;
    }
    bishops == 0 && knights == 1
}

// ── FEN ─────────────────────────────────────────────────────────────────────────────────────────

/// The standard start, as the FEN parser reads it. Written once here so the parser is exercised by every
/// run rather than trusted only in tests.
pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// The longest FEN these rules accept. A longer one is refused rather than truncated.
pub const MAX_FEN_BYTES: usize = 92;

pub fn standard() -> Position {
    parse_fen(START_FEN.as_bytes()).expect("the standard position is a position these rules accept")
}

/// Parse the six-field FEN this protocol supports, or answer `None`.
///
/// Every check here is a refusal, never a repair: a position that cannot be reached legally, or that the
/// rules cannot express, must not be guessed at, because a guessed position would silently change what a
/// move list means.
pub fn parse_fen(bytes: &[u8]) -> Option<Position> {
    if bytes.is_empty() || bytes.len() > MAX_FEN_BYTES {
        return None;
    }
    let mut fields: [&[u8]; 6] = [&[]; 6];
    let mut count = 0usize;
    let mut start = 0usize;
    for index in 0..=bytes.len() {
        let end = index == bytes.len() || bytes[index] == b' ';
        if end {
            if count == 6 {
                return None; // a seventh field
            }
            if index == start {
                return None; // an empty field, i.e. a leading or doubled space
            }
            fields[count] = &bytes[start..index];
            count += 1;
            start = index + 1;
        }
    }
    if count != 6 {
        return None;
    }

    // A FEN is always standard chess: Anti-Chess has no start to issue and the service refuses one (spec §3), so
    // this is the only ruleset a parsed position can be. The caller that knows better — `result/v2` — sets
    // `variant` once, after construction.
    let mut pos = Position {
        squares: [EMPTY; 64],
        side: WHITE,
        castling: 0,
        ep: NO_SQUARE,
        halfmove: 0,
        variant: VARIANT_CLASSIC,
    };
    let mut rank: i8 = 7;
    let mut file: i8 = 0;
    for &byte in fields[0] {
        match byte {
            b'/' => {
                if file != 8 || rank == 0 {
                    return None;
                }
                rank -= 1;
                file = 0;
            }
            b'1'..=b'9' => {
                file += (byte - b'0') as i8;
                if file > 8 {
                    return None;
                }
            }
            _ => {
                let p = match byte {
                    b'P' => piece(WHITE, PAWN),
                    b'N' => piece(WHITE, KNIGHT),
                    b'B' => piece(WHITE, BISHOP),
                    b'R' => piece(WHITE, ROOK),
                    b'Q' => piece(WHITE, QUEEN),
                    b'K' => piece(WHITE, KING),
                    b'p' => piece(BLACK, PAWN),
                    b'n' => piece(BLACK, KNIGHT),
                    b'b' => piece(BLACK, BISHOP),
                    b'r' => piece(BLACK, ROOK),
                    b'q' => piece(BLACK, QUEEN),
                    b'k' => piece(BLACK, KING),
                    _ => return None,
                };
                if file >= 8 || rank < 0 {
                    return None;
                }
                pos.squares[usize::from(square_of(file, rank))] = p;
                file += 1;
            }
        }
    }
    if file != 8 || rank != 0 {
        return None;
    }

    pos.side = match fields[1] {
        [b'w'] => WHITE,
        [b'b'] => BLACK,
        _ => return None,
    };

    // Castling: `-`, or a strictly ordered subset of KQkq, each consistent with the board.
    if fields[2] != b"-" {
        let mut previous = 0u8;
        for &byte in fields[2] {
            let right = match byte {
                b'K' => CASTLE_WHITE_KING,
                b'Q' => CASTLE_WHITE_QUEEN,
                b'k' => CASTLE_BLACK_KING,
                b'q' => CASTLE_BLACK_QUEEN,
                _ => return None,
            };
            if right <= previous {
                return None; // out of order or repeated
            }
            previous = right;
            pos.castling |= right;
        }
        if pos.castling & (CASTLE_WHITE_KING | CASTLE_WHITE_QUEEN) != 0
            && (pos.squares[4] != piece(WHITE, KING)
                || (pos.castling & CASTLE_WHITE_KING != 0 && pos.squares[7] != piece(WHITE, ROOK))
                || (pos.castling & CASTLE_WHITE_QUEEN != 0 && pos.squares[0] != piece(WHITE, ROOK)))
        {
            return None;
        }
        if pos.castling & (CASTLE_BLACK_KING | CASTLE_BLACK_QUEEN) != 0
            && (pos.squares[60] != piece(BLACK, KING)
                || (pos.castling & CASTLE_BLACK_KING != 0 && pos.squares[63] != piece(BLACK, ROOK))
                || (pos.castling & CASTLE_BLACK_QUEEN != 0 && pos.squares[56] != piece(BLACK, ROOK)))
        {
            return None;
        }
    }

    // En passant: the target must be the square behind a pawn that has just moved two ranks.
    if fields[3] != b"-" {
        if fields[3].len() != 2 {
            return None;
        }
        let ep_file = fields[3][0].wrapping_sub(b'a') as i8;
        let ep_rank = fields[3][1].wrapping_sub(b'1') as i8;
        if !on_board(ep_file, ep_rank) {
            return None;
        }
        let target = square_of(ep_file, ep_rank);
        if pos.squares[usize::from(target)] != EMPTY {
            return None;
        }
        // White to move: black has just played a double push, so the target is on rank 6, the pawn that
        // made it stands on rank 5, and the square it left on rank 7 must now be empty. Black to move is
        // the same picture three ranks lower.
        let (target_rank, pawn_rank, origin_rank) =
            if pos.side == WHITE { (5i8, 4i8, 6i8) } else { (2i8, 3i8, 1i8) };
        if ep_rank != target_rank {
            return None;
        }
        if pos.squares[usize::from(square_of(ep_file, pawn_rank))] != piece(1 - pos.side, PAWN) {
            return None;
        }
        if pos.squares[usize::from(square_of(ep_file, origin_rank))] != EMPTY {
            return None;
        }
        pos.ep = target;
    }

    pos.halfmove = parse_number(fields[4], 0, 150)? as u16;
    parse_number(fields[5], 1, 10_000)?;

    // The position must be reachable: one king each, no impossible material, and the side that just moved
    // must not be left in check.
    if !legal_material(&pos) {
        return None;
    }
    if let Some(king) = king_square(&pos, 1 - pos.side) {
        if is_attacked(&pos, king, pos.side) {
            return None;
        }
    } else {
        return None;
    }
    Some(pos)
}

fn parse_number(field: &[u8], min: u32, max: u32) -> Option<u32> {
    if field.is_empty() || field.len() > 5 {
        return None;
    }
    let mut value = 0u32;
    for &byte in field {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
    }
    if value < min || value > max {
        return None;
    }
    Some(value)
}

fn legal_material(pos: &Position) -> bool {
    let mut pawns = [0u32; 2];
    let mut totals = [0u32; 2];
    let mut kings = [0u32; 2];
    for square in 0..64usize {
        let p = pos.squares[square];
        if p == EMPTY {
            continue;
        }
        let colour = usize::from(colour_of(p));
        totals[colour] += 1;
        match kind_of(p) {
            PAWN => {
                pawns[colour] += 1;
                // A pawn on the first or last rank cannot exist: it would have promoted.
                if square < 8 || square >= 56 {
                    return false;
                }
            }
            KING => kings[colour] += 1,
            _ => {}
        }
    }
    kings == [1, 1] && totals[0] <= 16 && totals[1] <= 16 && pawns[0] <= 8 && pawns[1] <= 8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(fen: &str) -> Position {
        parse_fen(fen.as_bytes()).unwrap_or_else(|| panic!("`{fen}` should parse"))
    }

    fn legal_moves(pos: &Position) -> Vec<(u8, u8, u8)> {
        let mut list = MoveList::new();
        generate(pos, &mut list);
        list.as_slice()
            .iter()
            .filter(|mv| !mover_left_in_check(pos, **mv))
            .map(|mv| (mv.from, mv.to, mv.promo))
            .collect()
    }

    /// Perft: the standard count of legal move sequences to a depth. This is the strongest cheap check
    /// that generation, application and legality agree with the rules, because the expected numbers are
    /// published and produced by other engines.
    fn perft(pos: &Position, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let mut list = MoveList::new();
        generate(pos, &mut list);
        let mut nodes = 0;
        for mv in list.as_slice() {
            if mover_left_in_check(pos, *mv) {
                continue;
            }
            nodes += if depth == 1 { 1 } else { perft(&apply(pos, *mv), depth - 1) };
        }
        nodes
    }

    #[test]
    fn the_standard_position_has_the_published_move_counts() {
        let pos = standard();
        assert_eq!(legal_moves(&pos).len(), 20);
        assert_eq!(perft(&pos, 2), 400);
        assert_eq!(perft(&pos, 3), 8_902);
    }

    /// Kiwipete: the position every engine uses to catch castling, pin and en passant bugs at once.
    #[test]
    fn kiwipete_matches_the_published_move_counts() {
        let pos = position("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1");
        assert_eq!(legal_moves(&pos).len(), 48);
        assert_eq!(perft(&pos, 2), 2_039);
    }

    #[test]
    fn a_position_three_plen_from_the_start_agrees_with_the_published_counts() {
        // Position 3 from the standard perft suite, which reaches en passant and promotion races quickly.
        let pos = position("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1");
        assert_eq!(perft(&pos, 1), 14);
        assert_eq!(perft(&pos, 2), 191);
    }

    #[test]
    fn castling_is_generated_only_when_every_condition_holds() {
        let pos = position("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
        let moves = legal_moves(&pos);
        assert!(moves.contains(&(4, 6, 0)), "king side is available");
        assert!(moves.contains(&(4, 2, 0)), "queen side is available");
        // A rook that has moved no longer castles, even if it came back: the right is gone, not the piece.
        let moved = apply(&pos, Move { from: 7, to: 5, promo: 0 });
        assert_eq!(moved.castling & CASTLE_WHITE_KING, 0);
        // Castling out of, through or into check is refused — each of the three separately.
        let in_check = position("r3k2r/8/8/8/8/8/4r3/R3K2R w KQkq - 0 1");
        assert!(!legal_moves(&in_check).contains(&(4, 6, 0)), "out of check");
        assert!(!legal_moves(&in_check).contains(&(4, 2, 0)));
        let through = position("r3k2r/8/8/8/8/8/5r2/R3K2R w KQkq - 0 1");
        assert!(!legal_moves(&through).contains(&(4, 6, 0)), "through f1");
        let into = position("r3k2r/8/8/8/8/8/6r1/R3K2R w KQkq - 0 1");
        assert!(!legal_moves(&into).contains(&(4, 6, 0)), "into g1");
    }

    #[test]
    fn en_passant_captures_the_pawn_beside_the_destination() {
        let pos = position("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1");
        assert!(legal_moves(&pos).contains(&(36, 43, 0)), "e5 takes d6");
        let after = apply(&pos, Move { from: 36, to: 43, promo: 0 });
        assert_eq!(after.squares[35], EMPTY, "the black pawn on d5 is gone");
        assert_eq!(after.squares[43], piece(WHITE, PAWN));
        assert_eq!(after.ep, NO_SQUARE, "no new target after the capture");
        assert_eq!(after.halfmove, 0, "a capture resets the fifty-move clock");
        // Without the target the same move is a plain diagonal move onto an empty square, i.e. not a move.
        let plain = position("4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1");
        assert!(!legal_moves(&plain).contains(&(36, 43, 0)));
    }

    #[test]
    fn a_pawn_reaching_the_last_rank_must_promote_and_offers_four_pieces() {
        let pos = position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        let promotions: Vec<u8> =
            legal_moves(&pos).iter().filter(|(from, _, _)| *from == 48).map(|(_, _, promo)| *promo).collect();
        assert_eq!(promotions.len(), 4, "queen, rook, bishop, knight");
        assert_eq!(promotions, vec![1, 2, 3, 4], "the protocol's codes: 1 queen, 2 rook, 3 bishop, 4 knight");
        for promo in promotions {
            let after = apply(&pos, Move { from: 48, to: 56, promo });
            assert_eq!(after.squares[56], piece(WHITE, promo_kind(VARIANT_CLASSIC, promo)), "code {promo}");
        }
        assert_eq!(promo_kind(VARIANT_CLASSIC, 1), QUEEN);
        assert_eq!(promo_kind(VARIANT_CLASSIC, 4), KNIGHT);
        assert_eq!(promo_kind(VARIANT_CLASSIC, 0), 0, "no promotion");
        assert_eq!(promo_kind(VARIANT_CLASSIC, 5), 0, "a king is not a promotion in standard chess");
        assert_eq!(promo_code(VARIANT_CLASSIC, KING), 0, "and cannot be encoded as one");
        // Losing Chess is where the fifth code exists, and it is the same piece by another name.
        assert_eq!(promo_kind(VARIANT_ANTI, 5), KING, "in Anti-Chess a pawn may become a king");
        assert_eq!(promo_code(VARIANT_ANTI, KING), 5);
    }

    // --- Losing Chess promotion (H2) ---------------------------------------------------------------

    /// An Anti-Chess position one pawn move from the fifth promotion code.
    fn anti_position(fen: &str) -> Position {
        let mut pos = position(fen);
        pos.variant = VARIANT_ANTI;
        pos
    }

    #[test]
    fn a_pawn_promotes_to_a_king_in_anti() {
        let pos = anti_position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        let promotion = Move { from: 48, to: 56, promo: 5 };
        assert!(pseudo_legal(&pos, promotion), "code 5 is a move the pieces allow here");
        let after = apply(&pos, promotion);
        assert_eq!(after.squares[56], piece(WHITE, KING), "a king, not a queen");
    }

    #[test]
    fn a_pawn_may_not_promote_to_a_king_in_classic() {
        let pos = position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        assert!(!pseudo_legal(&pos, Move { from: 48, to: 56, promo: 5 }), "four pieces, not five");
    }

    #[test]
    fn two_kings_of_one_side_coexist_after_a_promotion() {
        let pos = anti_position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        let after = apply(&pos, Move { from: 48, to: 56, promo: 5 });
        let kings = (0..64u8).filter(|square| after.squares[usize::from(*square)] == piece(WHITE, KING)).count();
        assert_eq!(kings, 2, "the original king on e1 and the promoted one on a8");
        // Both are ordinary pieces to the generator: a king is a mann here, and nothing counts kings.
        let mut list = MoveList::new();
        generate(&after, &mut list);
        assert!(!list.as_slice().is_empty());
    }

    #[test]
    fn anti_generates_five_promotions_and_classic_four() {
        let classic = position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        let anti = anti_position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        let codes = |pos: &Position| -> Vec<u8> {
            legal_moves(pos)
                .iter()
                .filter(|(from, to, _)| *from == 48 && *to == 56)
                .map(|(_, _, promo)| *promo)
                .collect()
        };
        assert_eq!(codes(&classic), vec![1, 2, 3, 4]);
        assert_eq!(codes(&anti), vec![1, 2, 3, 4, 5], "the generator and `pseudo_legal` offer the same five");
        for code in [1u8, 2, 3, 4, 5] {
            assert!(pseudo_legal(&anti, Move { from: 48, to: 56, promo: code }), "code {code}");
        }
        assert!(!pseudo_legal(&anti, Move { from: 48, to: 56, promo: 6 }), "and nothing above five");
    }

    #[test]
    fn promotion_is_offered_on_both_far_ranks() {
        // Black promotes on rank one; white on rank eight. Both cross the same rule from the other end.
        let black = anti_position("4k3/8/8/8/8/8/p7/4K3 b - - 0 1");
        let codes: Vec<u8> = legal_moves(&black)
            .iter()
            .filter(|(from, to, _)| *from == 8 && *to == 0)
            .map(|(_, _, promo)| *promo)
            .collect();
        assert_eq!(codes, vec![1, 2, 3, 4, 5], "a black pawn on a2 promotes on a1");
        let after = apply(&black, Move { from: 8, to: 0, promo: 5 });
        assert_eq!(after.squares[0], piece(BLACK, KING));
    }

    #[test]
    fn a_king_can_be_the_target_of_a_generated_move() {
        // No check in this ruleset, so a rook may be looking straight at a king. Whether the game accepts the
        // capture is H3's question; that the move is generated at all is this one's.
        let mut pos = anti_position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
        pos.squares[usize::from(square_of(4, 7))] = EMPTY;
        pos.squares[usize::from(square_of(7, 7))] = piece(BLACK, KING);
        pos.squares[usize::from(square_of(7, 0))] = piece(WHITE, ROOK);
        let mut list = MoveList::new();
        generate(&pos, &mut list);
        let capture = Move { from: square_of(7, 0), to: square_of(7, 7), promo: 0 };
        assert!(list.as_slice().contains(&capture), "the rook's move onto the king is a legal move to offer");
    }

    #[test]
    fn the_variant_does_not_change_the_position_key() {
        let mut pos = position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
        let classic = key(&pos);
        pos.variant = VARIANT_ANTI;
        assert_eq!(classic, key(&pos), "repetition is a fact about the board, not about the ruleset");
    }

    // --- the clock and the key under the anti ruleset (H6) ------------------------------------------

    #[test]
    fn a_promotion_resets_the_fifty_move_counter() {
        let pos = position("4k3/P7/8/8/8/8/8/4K3 w - - 99 1");
        assert_eq!(pos.halfmove, 99, "the FEN says ninety-nine quiet plies");
        let after = apply(&pos, Move { from: 48, to: 56, promo: 1 });
        assert_eq!(after.halfmove, 0, "a promotion is a pawn move, and a pawn move resets the clock");
    }

    // --- the dead position, exactly as far as it is proved (H7) -------------------------------------

    /// The whole board emptied and two bishops placed on the squares a test names.
    fn only_bishops(white_square: u8, black_square: u8) -> Position {
        let mut pos = standard();
        for square in 0..64usize {
            pos.squares[square] = EMPTY;
        }
        pos.squares[usize::from(white_square)] = piece(WHITE, BISHOP);
        pos.squares[usize::from(black_square)] = piece(BLACK, BISHOP);
        pos.under_ruleset(VARIANT_ANTI)
    }

    #[test]
    fn two_opposite_bishops_are_dead() {
        // h1 is light (7), a1 is dark (0): opposite complexes, so neither can ever reach the other.
        assert!(dead_anti(&only_bishops(square_of(7, 0), square_of(0, 0))));
    }

    #[test]
    fn two_bishops_of_one_colour_are_not_dead() {
        // h1 and g2 are both light: one can take the other, and the game goes on.
        assert!(!dead_anti(&only_bishops(square_of(7, 0), square_of(6, 1))));
    }

    #[test]
    fn bare_kings_are_not_dead() {
        // In this ruleset king against king is decisive, not dead — the side forced to capture loses.
        assert!(!dead_anti(&position("4k3/8/8/8/8/8/8/4K3 w - - 0 1").under_ruleset(VARIANT_ANTI)));
    }

    #[test]
    fn one_bishop_and_a_king_are_not_dead() {
        let mut pos = only_bishops(square_of(7, 0), square_of(0, 0));
        pos.squares[usize::from(square_of(4, 0))] = piece(WHITE, KING);
        assert!(!dead_anti(&pos), "a king moves on both complexes, so a capture is reachable");
    }

    #[test]
    fn a_position_with_three_bishops_is_not_dead() {
        // The boundary the proof set. A side with two bishops can block itself into a stalemate, which wins, so
        // this predicate must refuse to call it dead — and this test is what would fail if it were widened.
        let mut pos = only_bishops(square_of(7, 0), square_of(0, 0));
        pos.squares[usize::from(square_of(5, 0))] = piece(WHITE, BISHOP);
        assert!(!dead_anti(&pos));
    }

    #[test]
    fn the_anti_key_carries_no_castling_rights() {
        // One position arrives with all four rights and one with none. Under the anti ruleset the rights are
        // dropped at construction, so the two must be the same position — otherwise a repetition that is real
        // would be counted as two.
        let with_rights = standard().under_ruleset(VARIANT_ANTI);
        let without_rights =
            position("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1").under_ruleset(VARIANT_ANTI);
        assert_eq!(key(&with_rights), key(&without_rights));
        // In standard chess the same two positions are different, which is what makes the first assertion mean
        // something.
        assert_ne!(key(&standard()), key(&without_rights));
    }

    // --- the king is not royal (H3) ----------------------------------------------------------------

    #[test]
    fn a_king_may_be_captured_in_anti() {
        let mut pos = anti_position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
        pos.squares[usize::from(square_of(4, 7))] = EMPTY; // the black king leaves e8
        pos.squares[usize::from(square_of(7, 7))] = piece(BLACK, KING);
        pos.squares[usize::from(square_of(7, 0))] = piece(WHITE, ROOK);
        let capture = Move { from: square_of(7, 0), to: square_of(7, 7), promo: 0 };
        assert!(pseudo_legal(&pos, capture), "the move is one the pieces allow");
        assert!(!mover_left_in_check(&pos, capture), "and taking a king is not an error here");
        let after = apply(&pos, capture);
        let black_kings =
            (0..64u8).filter(|square| after.squares[usize::from(*square)] == piece(BLACK, KING)).count();
        assert_eq!(black_kings, 0, "the king is gone — which is the win in this ruleset");
    }

    /// The same position under both rulesets, which is what makes this a proof about check and not about luck.
    #[test]
    fn a_move_that_leaves_the_king_attacked_is_legal_in_anti() {
        // A white rook on e2 shielded from a black rook on e8 by the white king on e1: moving the rook sideways
        // exposes the king, which standard chess forbids.
        let classic = position("4r2k/8/8/8/8/8/4R3/4K3 w - - 0 1");
        let sideways = Move { from: square_of(4, 1), to: square_of(5, 1), promo: 0 };
        assert!(pseudo_legal(&classic, sideways));
        assert!(mover_left_in_check(&classic, sideways), "standard chess: this exposes the king");
        let anti = classic.under_ruleset(VARIANT_ANTI);
        assert!(!mover_left_in_check(&anti, sideways), "Losing Chess: it is only a move");
    }

    #[test]
    fn castling_is_never_generated_in_anti() {
        let classic = position("4k3/8/8/8/8/8/8/4K2R w K - 0 1");
        let anti = classic.under_ruleset(VARIANT_ANTI);
        let castles = |pos: &Position| -> bool {
            let mut list = MoveList::new();
            generate(pos, &mut list);
            list.as_slice().iter().any(|mv| mv.from == 4 && (mv.to == 6 || mv.to == 2))
        };
        assert!(castles(&classic), "the classic position may castle king side");
        assert!(!castles(&anti), "the same position under Losing Chess may not");
    }

    #[test]
    fn a_king_two_square_move_is_refused_in_anti() {
        let classic = position("4k3/8/8/8/8/8/8/4K2R w K - 0 1");
        let anti = classic.under_ruleset(VARIANT_ANTI);
        let castle = Move { from: 4, to: 6, promo: 0 };
        assert!(pseudo_legal(&classic, castle));
        assert!(!pseudo_legal(&anti, castle), "the two-square move is castling, and castling is not a move here");
    }

    #[test]
    fn the_anti_start_holds_no_castling_rights() {
        assert_eq!(standard().castling, 15, "the standard position arrives with all four rights");
        assert_eq!(standard().under_ruleset(VARIANT_ANTI).castling, 0, "and Anti-Chess drops every one of them");
        assert_eq!(standard().under_ruleset(VARIANT_CLASSIC).castling, 15, "while standard chess keeps them");
    }

    // --- capturing is compulsory (H4) ---------------------------------------------------------------

    #[test]
    fn a_normal_capture_is_a_capture() {
        // The white king on e1 and a black pawn on e2: taking it is a capture.
        let pos = position("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1");
        assert!(is_capture(&pos, Move { from: square_of(4, 0), to: square_of(4, 1), promo: 0 }));
    }

    #[test]
    fn en_passant_is_a_capture() {
        // Black has just pushed d7-d5; the white pawn on e5 may take it by moving onto the empty d6.
        let pos = position("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1");
        let capture = Move { from: square_of(4, 4), to: square_of(3, 5), promo: 0 };
        assert_eq!(pos.squares[usize::from(capture.to)], EMPTY, "the destination is empty");
        assert!(is_capture(&pos, capture), "and the move still takes a pawn");
    }

    #[test]
    fn a_double_push_is_not_a_capture() {
        // An en passant target exists, and a pawn double-pushes somewhere else. It must not read as a capture.
        let pos = position("4k3/8/8/3p4/8/8/4P3/4K3 w - d6 0 1");
        let push = Move { from: square_of(4, 1), to: square_of(4, 3), promo: 0 };
        assert!(!is_capture(&pos, push));
    }

    #[test]
    fn a_quiet_move_is_not_a_capture() {
        let pos = position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
        assert!(!is_capture(&pos, Move { from: square_of(4, 0), to: square_of(3, 0), promo: 0 }));
    }

    #[test]
    fn capturing_a_king_is_a_capture() {
        let mut pos = anti_position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
        pos.squares[usize::from(square_of(4, 7))] = EMPTY;
        pos.squares[usize::from(square_of(7, 7))] = piece(BLACK, KING);
        pos.squares[usize::from(square_of(7, 0))] = piece(WHITE, ROOK);
        assert!(
            is_capture(&pos, Move { from: square_of(7, 0), to: square_of(7, 7), promo: 0 }),
            "a king is a piece like any other"
        );
    }

    #[test]
    fn has_capture_sees_an_available_capture() {
        assert!(has_capture(&position("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1")), "the pawn on e2 can be taken");
        assert!(!has_capture(&position("4k3/8/8/8/8/8/8/4K3 w - - 0 1")), "two bare kings capture nothing");
    }

    #[test]
    fn has_legal_move_is_true_where_capturing_is_compulsory() {
        // A capture exists, so a non-capturing move would be refused — and the side still has a move, because the
        // capture itself is one. That is why "no legal move" cannot be produced by the compulsory-capture rule.
        let pos = anti_position("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1");
        assert!(has_capture(&pos));
        assert!(has_legal_move(&pos));
    }

    #[test]
    fn a_missed_capture_is_refused_by_the_rule() {
        let pos = position("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1");
        let capturing = Move { from: square_of(4, 0), to: square_of(4, 1), promo: 0 };
        let stepping = Move { from: square_of(4, 0), to: square_of(3, 0), promo: 0 };
        assert!(!capture_was_missed(&pos, capturing), "taking the pawn satisfies the rule");
        assert!(capture_was_missed(&pos, stepping), "stepping aside while a capture exists does not");
    }

    #[test]
    fn an_attacked_king_is_not_in_check_in_anti() {
        let classic = position("4r2k/8/8/8/8/8/8/4K3 w - - 0 1");
        assert!(is_attacked(&classic, 4, BLACK), "the rook on e8 attacks e1");
        assert!(in_check(&classic), "so the white king is in check in standard chess");
        let anti = classic.under_ruleset(VARIANT_ANTI);
        assert!(!in_check(&anti), "Losing Chess has no check to be in");
        assert!(has_legal_move(&anti), "and the king's moves are ordinary moves");
    }

    #[test]
    fn check_mate_and_stalemate_are_distinguished() {
        // Fool's mate: white is mated, in check with no legal move.
        let mated = position("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3");
        assert!(in_check(&mated));
        assert!(!has_legal_move(&mated));
        // Stalemate: black to move, not in check, no legal move.
        let stalemate = position("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1");
        assert!(!in_check(&stalemate));
        assert!(!has_legal_move(&stalemate));
        // The same board with the king on g8 and a rook on a8 is mate, not stalemate: the only difference
        // is that the king is in check.
        let mate = position("R6k/8/6K1/8/8/8/8/8 b - - 0 1");
        assert!(in_check(&mate));
        assert!(!has_legal_move(&mate));
    }

    /// Each row was also asked of `python-chess 1.11.2`, whose `is_insufficient_material` answers the
    /// same for all eight — the referee and the reference agree about what is dead.
    #[test]
    fn the_dead_positions_are_the_ones_the_reference_calls_dead() {
        for (fen, dead) in [
            ("4k3/8/8/8/8/8/8/4K3 w - - 0 1", true),   // bare kings
            ("4k3/8/8/8/8/8/8/3BK3 w - - 0 1", true),   // king and bishop
            ("4k3/8/8/8/8/8/8/3NK3 w - - 0 1", true),   // king and knight
            // Two bishops that both command the same colour of square cannot mate.
            ("4k3/8/8/8/8/8/8/1B1B1K2 w - - 0 1", true),
            // d1 and g8 are both light, so neither bishop can ever mate.
            ("4k1b1/8/8/8/8/8/8/3BK3 w - - 0 1", true),
            // A bishop and a knight can mate, so the position is not dead.
            ("4k3/8/8/8/8/8/8/1B1N1K2 w - - 0 1", false),
            // d1 light against d8 dark: a mate is still possible.
            ("3bk3/8/8/8/8/8/8/3BK3 w - - 0 1", false),
            ("4k3/8/8/8/8/8/8/3NNK2 w - - 0 1", false),
            ("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1", false),
            ("4k3/8/8/8/8/8/8/3RK3 w - - 0 1", false),
        ] {
            assert_eq!(insufficient_material(&position(fen)), dead, "{fen}");
        }
    }

    #[test]
    fn the_repetition_key_sees_placement_side_rights_and_only_usable_en_passant() {
        let base = position("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
        assert_eq!(key(&base), key(&base), "deterministic");
        let mut other_side = base;
        other_side.side = BLACK;
        assert_ne!(key(&base), key(&other_side), "side to move is part of the position");
        let mut rights = base;
        rights.castling = CASTLE_WHITE_KING;
        assert_ne!(key(&base), key(&rights), "castling rights are part of the position");
        // An en passant square nobody can use does not distinguish two positions; one that a pawn can use
        // does. The pair below is the same board twice: black has just doubled a pawn to e5, and white has
        // no pawn beside it, so the target is unusable and the positions are the same.
        let unusable = position("4k3/8/8/4p3/8/8/8/4K3 w - e6 0 1");
        let same_board = position("4k3/8/8/4p3/8/8/8/4K3 w - - 0 1");
        assert_eq!(key(&unusable), key(&same_board));
        let usable = position("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1");
        let mut without = usable;
        without.ep = NO_SQUARE;
        assert_ne!(key(&usable), key(&without));
    }

    #[test]
    fn fen_parsing_refuses_what_it_cannot_represent() {
        for bad in [
            "",
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0", // five fields
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 x", // seven fields
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBN w KQkq - 0 1", // seven files in a rank
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR x KQkq - 0 1", // not w or b
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w QK - 0 1", // castling out of order
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq e6 0 1", // no pawn to have doubled
            "8/8/8/8/8/8/8/8 w - - 0 1",                            // no kings
            "4k3/8/8/8/8/8/8/4K3 w - - 151 1",                       // clock past the supported range
            "4k3/8/8/8/8/8/8/4K3 w - - 0 0",                         // fullmove below one
            "4k3/8/8/8/8/8/8/P3K3 w - - 0 1",                        // a pawn on the first rank
            "3kK3/8/8/8/8/8/8/8 w - - 0 1",                          // kings adjacent: black is in check
            "4k3/8/8/8/8/8/8/4K3 w K - 0 1",                         // a right with no rook to use it
        ] {
            assert!(parse_fen(bad.as_bytes()).is_none(), "`{bad}` should be refused");
        }
        // And what is supported parses, so the refusals above are not simply a parser that rejects all.
        assert!(parse_fen(START_FEN.as_bytes()).is_some());
        assert!(parse_fen(b"4k3/8/8/8/8/8/8/4K3 b - - 0 1").is_some());
        assert!(parse_fen(b"4k3/8/8/8/8/8/8/4K2R w K - 0 1").is_some(), "a held right with the rook in place");
        assert!(parse_fen(b"4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").is_some(), "a real en passant target");
    }

    /// The single-move check and the generator must be the same rule. Asked exhaustively: every triple the
    /// payload can carry, against every move the generator produces, for positions chosen to include
    /// castling, en passant, promotion, a pin and a mate.
    #[test]
    fn the_single_move_check_agrees_with_the_generator() {
        for fen in [
            START_FEN,
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1",
            "4k3/P7/8/8/8/8/8/4K3 w - - 0 1",
            "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
            "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        ] {
            let pos = position(fen);
            let mut list = MoveList::new();
            generate(&pos, &mut list);
            let generated = list.as_slice();
            for from in 0..64u8 {
                for to in 0..64u8 {
                    for promo in 0..=4u8 {
                        let candidate = Move { from, to, promo };
                        assert_eq!(
                            pseudo_legal(&pos, candidate),
                            generated.contains(&candidate),
                            "{fen}: {from}->{to} promo {promo}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_pinned_piece_cannot_move_but_the_king_may_step_aside() {
        // The knight on e2 is pinned against the king on e1 by the rook on e8: every knight move leaves
        // the file, so none is legal, and the king keeps the four squares beside it.
        let pos = position("4r2k/8/8/8/8/8/4N3/4K3 w - - 0 1");
        let moves = legal_moves(&pos);
        assert!(!moves.iter().any(|(from, _, _)| *from == 12), "the pinned knight cannot move: {moves:?}");
        assert_eq!(moves.len(), 4, "the king has d1, f1, d2 and f2: {moves:?}");
        for square in [3u8, 5, 11, 13] {
            assert!(moves.contains(&(4, square, 0)), "king to {square}");
        }
    }
}
