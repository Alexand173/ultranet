//! Ultra Chess: the deterministic referee.
//!
//! The phone plays the opponent and reports the result. This module is what lets the server stop believing the
//! report: given a starting position and an ordered move list it replays the game and produces the outcome, the
//! ply count, the final position and digests over all three. A claim from the client is an input to be checked,
//! never evidence.
//!
//! Nothing here reads a clock, a random source, the filesystem or the network, and nothing depends on client state
//! or client version: the same bytes produce the same verdict on every run and on every target.
//!
//! # Rules, and where they come from
//!
//! The three modes are the ones the Android client offers (`android-app/.../ui/chess/ChessRules.kt`):
//!
//! * `classic` — ordinary chess. Check must be answered, mate loses, stalemate draws.
//! * `random` — ordinary chess from a shuffled back rank. It differs from `classic` only in the starting position,
//!   which the replay carries, so the referee needs no special case beyond reading that position.
//! * `anti` — losing chess. The king is **not** royal, captures are compulsory when one is available, losing all
//!   your pieces wins, and a side with no legal move wins rather than loses. Two bare kings are a draw.
//!
//! The referee implements exactly those rules. It does not add castling to `random` (the client disables it there,
//! and the starting position says so through its castling field), and it does not invent variants the client cannot
//! play.
//!
//! # The canonical replay — `chess/v1`
//!
//! ```json
//! {
//!   "v": 1,
//!   "rules": "chess/v1",
//!   "chain_id": 3,
//!   "mode": "classic",
//!   "player": "<64 lowercase hex>",
//!   "start": { "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1" },
//!   "moves": ["e2e4", "e7e5", "f1c4"],
//!   "claimed": { "result": "player_win", "plies": 3 }
//! }
//! ```
//!
//! * `moves` is UCI long algebraic: the origin and destination squares in `a1`..`h8`, plus a lowercase promotion
//!   piece (`q`, `r`, `b`, `n`) when a pawn reaches the last rank. Castling is the king's move (`e1g1`, `e8c8`);
//!   en passant is the capturing pawn's diagonal move (`e5d6`). Nothing else is allowed — no SAN, no whitespace.
//! * `start.fen` is a FEN position. Four fields are enough; it is normalised to six before anything is hashed, so
//!   two spellings of the same position produce the same roots.
//! * `claimed` is the phone's assertion. It is compared with the replay and never feeds a digest.
//!
//! # Digests
//!
//! Domain-separated with the repository's tag style, SHA3-256, over explicitly little-endian integers:
//!
//! ```text
//! chess_moves_root  = SHA3("UltraChess/moves/v1"  ‖ u32le(count)      ‖ count × { u8 from, u8 to, u8 promo })
//! chess_replay_root = SHA3("UltraChess/replay/v1" ‖ u32le(len)        ‖ envelope)
//! chess_state_digest= SHA3("UltraChess/state/v1"  ‖ u32le(fen_len)    ‖ final_fen ‖ u8 outcome ‖ u16le(plies))
//!
//! envelope = "chess/v1" ‖ u8 format_version ‖ u32le(chain_id) ‖ u8 mode_code ‖ player[32]
//!          ‖ u16le(fen_len) ‖ normalised_fen ‖ u16le(count) ‖ the same move bytes as chess_moves_root
//! ```
//!
//! `player` is the 32 raw bytes of the 64-hex address, not the text. `mode_code` is the numbering already used by
//! `games::roots::chess_mode_code` (0 classic, 1 random, 2 anti), so the two modules cannot drift apart.

use serde::Deserialize;
use sha3::{Digest, Sha3_256};

/// The only rules version the referee accepts. An unknown version is refused, not reinterpreted.
pub const RULES_V1: &str = "chess/v1";
/// The canonical format version carried in `v`.
pub const FORMAT_VERSION: u8 = 1;
/// A game longer than the service's own ceiling (10..=1000 plies configurable, 600 by default) is refused here too.
pub const MAX_PLIES: usize = 600;
/// A replay is bounded well below `MAX_JSON_BODY_BYTES` (32 KiB) so the body limit keeps its meaning.
pub const MAX_REPLAY_BYTES: usize = 16 * 1024;
/// The side the reporting player holds. The client puts the player on White and the opponent on Black.
pub const PLAYER_SIDE: Side = Side::White;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    White,
    Black,
}

impl Side {
    pub fn opponent(self) -> Side {
        match self {
            Side::White => Side::Black,
            Side::Black => Side::White,
        }
    }

    fn is_white(self) -> bool {
        self == Side::White
    }

    fn letter(self) -> char {
        match self {
            Side::White => 'w',
            Side::Black => 'b',
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl Kind {
    fn letter(self) -> char {
        match self {
            Kind::Pawn => 'p',
            Kind::Knight => 'n',
            Kind::Bishop => 'b',
            Kind::Rook => 'r',
            Kind::Queen => 'q',
            Kind::King => 'k',
        }
    }

    fn from_letter(letter: char) -> Option<Kind> {
        Some(match letter.to_ascii_lowercase() {
            'p' => Kind::Pawn,
            'n' => Kind::Knight,
            'b' => Kind::Bishop,
            'r' => Kind::Rook,
            'q' => Kind::Queen,
            'k' => Kind::King,
            _ => return None,
        })
    }

    /// The letter a promotion is written with in UCI and in the canonical move bytes.
    fn promotion_code(self) -> Option<u8> {
        Some(match self {
            Kind::Queen => 0,
            Kind::Rook => 1,
            Kind::Bishop => 2,
            Kind::Knight => 3,
            Kind::Pawn | Kind::King => return None,
        })
    }

    fn from_promotion_code(code: u8) -> Option<Kind> {
        Some(match code {
            0 => Kind::Queen,
            1 => Kind::Rook,
            2 => Kind::Bishop,
            3 => Kind::Knight,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Piece {
    pub side: Side,
    pub kind: Kind,
}

/// The three rulesets. The two royal-king modes differ only in their starting position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Classic,
    Random,
    AntiChess,
}

impl Mode {
    pub fn from_name(name: &str) -> Option<Mode> {
        match name {
            "classic" => Some(Mode::Classic),
            "random" => Some(Mode::Random),
            "anti" => Some(Mode::AntiChess),
            _ => None,
        }
    }

    /// The code the canonical envelope carries — the same numbering as [`Mode::code`].
    pub fn from_code(code: u8) -> Option<Mode> {
        match code {
            0 => Some(Mode::Classic),
            1 => Some(Mode::Random),
            2 => Some(Mode::AntiChess),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Classic => "classic",
            Mode::Random => "random",
            Mode::AntiChess => "anti",
        }
    }

    /// The same numbering as `games::roots::chess_mode_code`, so a replay and a v1 result record agree.
    pub fn code(self) -> u8 {
        match self {
            Mode::Classic => 0,
            Mode::Random => 1,
            Mode::AntiChess => 2,
        }
    }

    /// In Anti-Chess the king is a piece like any other: no check, no mate, and no castling.
    pub fn king_is_royal(self) -> bool {
        self != Mode::AntiChess
    }

    /// In Anti-Chess a capture that exists must be played.
    pub fn captures_are_compulsory(self) -> bool {
        self == Mode::AntiChess
    }
}

/// What the game is, after a position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Ongoing,
    Win(Side),
    Draw,
}

impl Outcome {
    pub fn code(self) -> u8 {
        match self {
            Outcome::Ongoing => 0,
            Outcome::Win(Side::White) => 1,
            Outcome::Win(Side::Black) => 2,
            Outcome::Draw => 3,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Outcome::Ongoing => "ongoing",
            Outcome::Win(Side::White) => "white_win",
            Outcome::Win(Side::Black) => "black_win",
            Outcome::Draw => "draw",
        }
    }

    fn from_claimed(result: &str) -> Option<Outcome> {
        match result {
            "player_win" => Some(Outcome::Win(PLAYER_SIDE)),
            "opponent_win" => Some(Outcome::Win(PLAYER_SIDE.opponent())),
            "draw" => Some(Outcome::Draw),
            _ => None,
        }
    }

    /// The code the canonical payload carries — the same numbering as [`Outcome::code`].
    pub fn from_code(code: u8) -> Option<Outcome> {
        match code {
            0 => Some(Outcome::Ongoing),
            1 => Some(Outcome::Win(Side::White)),
            2 => Some(Outcome::Win(Side::Black)),
            3 => Some(Outcome::Draw),
            _ => None,
        }
    }
}

/// A move, in the referee's own coordinates. Castling and en passant are *derived* from the position when the
/// move is applied, so they are not fields: a replay cannot claim that a normal king move was a castle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    pub promotion: Option<Kind>,
}

/// Why a replay was refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RefereeError {
    /// `rules` names a version this referee does not implement.
    UnknownRules { found: String },
    /// `v` is not `FORMAT_VERSION`.
    UnknownFormat { found: u8 },
    /// The replay is larger than a body should be.
    TooLarge { bytes: usize, limit: usize },
    /// More moves than a game may have.
    TooManyPlies { found: usize, limit: usize },
    /// The address is not 64 hex characters.
    BadPlayer { found: String },
    /// The FEN could not be read, or does not describe a position the game can start from.
    BadFen { reason: &'static str },
    /// The canonical payload an adapter module receives does not decode.
    BadEnvelope { reason: &'static str },
    /// A move was not legal in the position it was played from.
    IllegalMove { ply: usize, mv: String },
    /// A move continued a game that had already finished.
    MoveAfterEnd { ply: usize },
    /// The envelope names a different chain, player or mode than the submission.
    EnvelopeMismatch { field: &'static str },
    /// The move list stops before the game is decided.
    Incomplete { plies: usize },
}

impl RefereeError {
    /// The stable code the service returns. Two values, both about the replay; nothing here is a retryable state.
    pub fn code(&self) -> &'static str {
        match self {
            RefereeError::Incomplete { .. } => "incomplete_replay",
            _ => "invalid_replay",
        }
    }

    pub fn message(&self) -> String {
        match self {
            RefereeError::UnknownRules { found } => {
                format!("rules version \"{found}\" is not supported")
            }
            RefereeError::UnknownFormat { found } => {
                format!("replay format version {found} is not supported")
            }
            RefereeError::TooLarge { bytes, limit } => {
                format!("the replay is {bytes} bytes; the limit is {limit}")
            }
            RefereeError::TooManyPlies { found, limit } => {
                format!("the replay has {found} moves; the limit is {limit}")
            }
            RefereeError::BadPlayer { found } => {
                format!("player must be 64 hex characters, not \"{found}\"")
            }
            RefereeError::BadFen { reason } => {
                format!("the starting position is not usable: {reason}")
            }
            RefereeError::BadEnvelope { reason } => {
                format!("the replay payload is malformed: {reason}")
            }
            RefereeError::IllegalMove { ply, mv } => {
                format!("move {ply} (\"{mv}\") is not legal in that position")
            }
            RefereeError::MoveAfterEnd { ply } => {
                format!("move {ply} continues a game that had already finished")
            }
            RefereeError::EnvelopeMismatch { field } => {
                format!("the replay's {field} does not match the submission")
            }
            RefereeError::Incomplete { plies } => {
                format!("the replay stops after {plies} moves with the game undecided")
            }
        }
    }
}

// --- squares -------------------------------------------------------------------------------------------

const FILES: usize = 8;
const RANKS: usize = 8;
const SQUARES: usize = FILES * RANKS;

const WHITE_KINGSIDE: u8 = 1;
const WHITE_QUEENSIDE: u8 = 2;
const BLACK_KINGSIDE: u8 = 4;
const BLACK_QUEENSIDE: u8 = 8;

fn file_of(square: u8) -> u8 {
    square % 8
}

fn rank_of(square: u8) -> u8 {
    square / 8
}

fn square(file: u8, rank: u8) -> u8 {
    rank * 8 + file
}

/// The square name UCI uses, `a1` = index 0.
fn square_name(square: u8) -> String {
    let mut name = String::with_capacity(2);
    name.push((b'a' + file_of(square)) as char);
    name.push((b'1' + rank_of(square)) as char);
    name
}

fn square_from_name(text: &[u8]) -> Option<u8> {
    if text.len() != 2 {
        return None;
    }
    let file = text[0].checked_sub(b'a')?;
    let rank = text[1].checked_sub(b'1')?;
    if (file as usize) < FILES && (rank as usize) < RANKS {
        Some(square(file, rank))
    } else {
        None
    }
}

// --- position ------------------------------------------------------------------------------------------

/// A board, who is to move, and the state the rules need. Cheap to copy, which the search and the replay rely on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Position {
    squares: [Option<Piece>; SQUARES],
    side_to_move: Side,
    castling: u8,
    en_passant: Option<u8>,
    halfmove: u32,
    fullmove: u32,
}

impl Position {
    /// The ordinary starting position.
    pub fn start() -> Position {
        Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
            .expect("the standard position is well formed")
    }

    pub fn piece_at(&self, square: u8) -> Option<Piece> {
        self.squares[square as usize]
    }

    pub fn side_to_move(&self) -> Side {
        self.side_to_move
    }

    /// Reads a FEN. Four fields are accepted; the counters default to `0` and `1`.
    pub fn from_fen(fen: &str) -> Result<Position, RefereeError> {
        let fields: Vec<&str> = fen.split_whitespace().collect();
        if fields.len() < 4 {
            return Err(RefereeError::BadFen {
                reason: "a FEN needs at least four fields",
            });
        }
        let mut squares = [None; SQUARES];
        let rows: Vec<&str> = fields[0].split('/').collect();
        if rows.len() != RANKS {
            return Err(RefereeError::BadFen {
                reason: "the board must have eight ranks",
            });
        }
        for (row_index, row) in rows.iter().enumerate() {
            // FEN writes rank 8 first; the referee counts rank 1 as zero.
            let rank = (RANKS - 1 - row_index) as u8;
            let mut file = 0u8;
            for character in row.chars() {
                if let Some(digit) = character.to_digit(10) {
                    file = file
                        .checked_add(digit as u8)
                        .filter(|file| (*file as usize) <= FILES)
                        .ok_or(RefereeError::BadFen {
                            reason: "a rank runs past its eighth file",
                        })?;
                    continue;
                }
                let kind = Kind::from_letter(character).ok_or(RefereeError::BadFen {
                    reason: "a piece letter is not one of pnbrqk",
                })?;
                if (file as usize) >= FILES {
                    return Err(RefereeError::BadFen {
                        reason: "a rank runs past its eighth file",
                    });
                }
                squares[square(file, rank) as usize] = Some(Piece {
                    side: if character.is_ascii_uppercase() {
                        Side::White
                    } else {
                        Side::Black
                    },
                    kind,
                });
                file += 1;
            }
            if (file as usize) != FILES {
                return Err(RefereeError::BadFen {
                    reason: "every rank must describe eight files",
                });
            }
        }

        let side_to_move = match fields[1] {
            "w" => Side::White,
            "b" => Side::Black,
            _ => {
                return Err(RefereeError::BadFen {
                    reason: "the side to move must be w or b",
                })
            }
        };

        let mut castling = 0u8;
        if fields[2] != "-" {
            for character in fields[2].chars() {
                castling |= match character {
                    'K' => WHITE_KINGSIDE,
                    'Q' => WHITE_QUEENSIDE,
                    'k' => BLACK_KINGSIDE,
                    'q' => BLACK_QUEENSIDE,
                    _ => {
                        return Err(RefereeError::BadFen {
                            reason: "a castling letter is not one of KQkq",
                        })
                    }
                };
            }
        }

        let en_passant = if fields[3] == "-" {
            None
        } else {
            let bytes = fields[3].as_bytes();
            Some(square_from_name(bytes).ok_or(RefereeError::BadFen {
                reason: "the en passant square is not a square",
            })?)
        };

        let halfmove = fields
            .get(4)
            .map(|value| value.parse::<u32>())
            .transpose()
            .map_err(|_| RefereeError::BadFen {
                reason: "the halfmove clock is not a number",
            })?
            .unwrap_or(0);
        let fullmove = fields
            .get(5)
            .map(|value| value.parse::<u32>())
            .transpose()
            .map_err(|_| RefereeError::BadFen {
                reason: "the move number is not a number",
            })?
            .unwrap_or(1);

        let position = Position {
            squares,
            side_to_move,
            castling,
            en_passant,
            halfmove,
            fullmove: fullmove.max(1),
        };
        for side in [Side::White, Side::Black] {
            let kings = position
                .squares
                .iter()
                .filter(|piece| {
                    piece.is_some_and(|piece| piece.side == side && piece.kind == Kind::King)
                })
                .count();
            if kings != 1 {
                return Err(RefereeError::BadFen {
                    reason: "each side must start with exactly one king",
                });
            }
        }
        Ok(position)
    }

    /// Six fields, always, whichever spelling came in.
    pub fn to_fen(&self) -> String {
        let mut fen = String::with_capacity(90);
        for rank in (0..RANKS).rev() {
            let mut empty = 0u8;
            for file in 0..FILES {
                match self.squares[square(file as u8, rank as u8) as usize] {
                    None => empty += 1,
                    Some(piece) => {
                        if empty > 0 {
                            fen.push((b'0' + empty) as char);
                            empty = 0;
                        }
                        let letter = piece.kind.letter();
                        fen.push(if piece.side.is_white() {
                            letter.to_ascii_uppercase()
                        } else {
                            letter
                        });
                    }
                }
            }
            if empty > 0 {
                fen.push((b'0' + empty) as char);
            }
            if rank > 0 {
                fen.push('/');
            }
        }
        fen.push(' ');
        fen.push(self.side_to_move.letter());
        fen.push(' ');
        if self.castling == 0 {
            fen.push('-');
        } else {
            if self.castling & WHITE_KINGSIDE != 0 {
                fen.push('K');
            }
            if self.castling & WHITE_QUEENSIDE != 0 {
                fen.push('Q');
            }
            if self.castling & BLACK_KINGSIDE != 0 {
                fen.push('k');
            }
            if self.castling & BLACK_QUEENSIDE != 0 {
                fen.push('q');
            }
        }
        fen.push(' ');
        match self.en_passant {
            Some(square) => fen.push_str(&square_name(square)),
            None => fen.push('-'),
        }
        fen.push(' ');
        fen.push_str(&self.halfmove.to_string());
        fen.push(' ');
        fen.push_str(&self.fullmove.to_string());
        fen
    }

    fn count_pieces(&self, side: Side) -> usize {
        self.squares
            .iter()
            .filter(|piece| piece.is_some_and(|piece| piece.side == side))
            .count()
    }

    fn king_square(&self, side: Side) -> Option<u8> {
        (0..SQUARES as u8).find(|square| {
            self.squares[*square as usize]
                .is_some_and(|piece| piece.side == side && piece.kind == Kind::King)
        })
    }

    fn is_capture(&self, mv: Move) -> bool {
        let target_empty = self.squares[mv.to as usize].is_none();
        let pawn = self.squares[mv.from as usize].is_some_and(|piece| piece.kind == Kind::Pawn);
        // A pawn move to an empty square that changes file can only be en passant.
        !target_empty || (pawn && file_of(mv.from) != file_of(mv.to))
    }
}

// --- move generation ------------------------------------------------------------------------------------

const KNIGHT_STEPS: [(i8, i8); 8] = [
    (-2, -1),
    (-2, 1),
    (-1, -2),
    (-1, 2),
    (1, -2),
    (1, 2),
    (2, -1),
    (2, 1),
];
const KING_STEPS: [(i8, i8); 8] = [
    (-1, -1),
    (-1, 0),
    (-1, 1),
    (0, -1),
    (0, 1),
    (1, -1),
    (1, 0),
    (1, 1),
];
const BISHOP_DIRS: [(i8, i8); 4] = [(-1, -1), (-1, 1), (1, -1), (1, 1)];
const ROOK_DIRS: [(i8, i8); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

fn step_target(from: u8, step: (i8, i8)) -> Option<u8> {
    let file = file_of(from) as i8 + step.0;
    let rank = rank_of(from) as i8 + step.1;
    if (0..8).contains(&file) && (0..8).contains(&rank) {
        Some(square(file as u8, rank as u8))
    } else {
        None
    }
}

impl Position {
    /// Every move the rules allow in this position, in a stable order (by origin square, then by target), so a
    /// replay and a keyed search see the same list.
    pub fn legal_moves(&self, mode: Mode) -> Vec<Move> {
        let pseudo = self.pseudo_legal_moves(mode);
        let mut legal: Vec<Move> = if mode.king_is_royal() {
            let mover = self.side_to_move;
            pseudo
                .into_iter()
                .filter(|mv| !self.leaves_king_in_check(*mv, mover))
                .collect()
        } else {
            pseudo
        };
        // A capture that exists must be played. Narrowing the list is the client's rule, and it is what makes
        // `anti` playable at all: the player never sees a move they may not make.
        if mode.captures_are_compulsory() {
            let captures: Vec<Move> = legal
                .iter()
                .copied()
                .filter(|mv| self.is_capture(*mv))
                .collect();
            if !captures.is_empty() {
                legal = captures;
            }
        }
        legal
    }

    fn pseudo_legal_moves(&self, mode: Mode) -> Vec<Move> {
        let mut moves = Vec::with_capacity(32);
        for from in 0..SQUARES as u8 {
            let Some(piece) = self.squares[from as usize] else {
                continue;
            };
            if piece.side != self.side_to_move {
                continue;
            }
            match piece.kind {
                Kind::Pawn => self.pawn_moves(from, piece.side, &mut moves),
                Kind::Knight => self.step_moves(from, piece.side, &KNIGHT_STEPS, &mut moves),
                Kind::Bishop => self.slide_moves(from, piece.side, &BISHOP_DIRS, &mut moves),
                Kind::Rook => self.slide_moves(from, piece.side, &ROOK_DIRS, &mut moves),
                Kind::Queen => {
                    self.slide_moves(from, piece.side, &BISHOP_DIRS, &mut moves);
                    self.slide_moves(from, piece.side, &ROOK_DIRS, &mut moves);
                }
                Kind::King => {
                    self.step_moves(from, piece.side, &KING_STEPS, &mut moves);
                    if mode.king_is_royal() {
                        self.castling_moves(from, piece.side, &mut moves);
                    }
                }
            }
        }
        moves
    }

    fn step_moves(&self, from: u8, side: Side, steps: &[(i8, i8)], moves: &mut Vec<Move>) {
        for step in steps {
            let Some(to) = step_target(from, *step) else {
                continue;
            };
            if let Some(occupant) = self.squares[to as usize] {
                if occupant.side == side {
                    continue;
                }
            }
            moves.push(Move {
                from,
                to,
                promotion: None,
            });
        }
    }

    fn slide_moves(&self, from: u8, side: Side, directions: &[(i8, i8)], moves: &mut Vec<Move>) {
        for direction in directions {
            let mut current = from;
            while let Some(to) = step_target(current, *direction) {
                match self.squares[to as usize] {
                    None => moves.push(Move {
                        from,
                        to,
                        promotion: None,
                    }),
                    Some(occupant) => {
                        if occupant.side != side {
                            moves.push(Move {
                                from,
                                to,
                                promotion: None,
                            });
                        }
                        break;
                    }
                }
                current = to;
            }
        }
    }

    fn pawn_moves(&self, from: u8, side: Side, moves: &mut Vec<Move>) {
        let forward: i8 = if side.is_white() { 1 } else { -1 };
        let start_rank = if side.is_white() { 1 } else { 6 };
        let last_rank = if side.is_white() { 7 } else { 0 };
        let rank = rank_of(from) as i8;
        let next_rank = rank + forward;
        if !(0..8).contains(&next_rank) {
            return;
        }
        let file = file_of(from);
        let one = square(file, next_rank as u8);

        if self.squares[one as usize].is_none() {
            self.push_pawn_move(from, one, last_rank, moves);
            if rank_of(from) == start_rank {
                let two = square(file, (rank + forward * 2) as u8);
                if self.squares[two as usize].is_none() {
                    moves.push(Move {
                        from,
                        to: two,
                        promotion: None,
                    });
                }
            }
        }

        for file_step in [-1i8, 1i8] {
            let target_file = file as i8 + file_step;
            if !(0..8).contains(&target_file) {
                continue;
            }
            let to = square(target_file as u8, next_rank as u8);
            match self.squares[to as usize] {
                Some(occupant) if occupant.side != side => {
                    self.push_pawn_move(from, to, last_rank, moves);
                }
                None if self.en_passant == Some(to) => moves.push(Move {
                    from,
                    to,
                    promotion: None,
                }),
                _ => {}
            }
        }
    }

    fn push_pawn_move(&self, from: u8, to: u8, last_rank: u8, moves: &mut Vec<Move>) {
        if rank_of(to) != last_rank {
            moves.push(Move {
                from,
                to,
                promotion: None,
            });
            return;
        }
        // Landing on the last rank must promote; a second king is never an option.
        for kind in [Kind::Queen, Kind::Rook, Kind::Bishop, Kind::Knight] {
            moves.push(Move {
                from,
                to,
                promotion: Some(kind),
            });
        }
    }

    fn castling_moves(&self, from: u8, side: Side, moves: &mut Vec<Move>) {
        let rank = if side.is_white() { 0 } else { 7 };
        if from != square(4, rank) {
            return;
        }
        let (kingside, queenside) = if side.is_white() {
            (WHITE_KINGSIDE, WHITE_QUEENSIDE)
        } else {
            (BLACK_KINGSIDE, BLACK_QUEENSIDE)
        };
        let enemy = side.opponent();

        let own_king_here = self.squares[from as usize]
            .is_some_and(|piece| piece.kind == Kind::King && piece.side == side);
        if !own_king_here {
            return;
        }

        if self.castling & kingside != 0
            && self.squares[square(5, rank) as usize].is_none()
            && self.squares[square(6, rank) as usize].is_none()
            && self.squares[square(7, rank) as usize]
                .is_some_and(|piece| piece.kind == Kind::Rook && piece.side == side)
            && !self.is_attacked(from, enemy)
            && !self.is_attacked(square(5, rank), enemy)
            && !self.is_attacked(square(6, rank), enemy)
        {
            moves.push(Move {
                from,
                to: square(6, rank),
                promotion: None,
            });
        }

        if self.castling & queenside != 0
            && self.squares[square(1, rank) as usize].is_none()
            && self.squares[square(2, rank) as usize].is_none()
            && self.squares[square(3, rank) as usize].is_none()
            && self.squares[square(0, rank) as usize]
                .is_some_and(|piece| piece.kind == Kind::Rook && piece.side == side)
            && !self.is_attacked(from, enemy)
            && !self.is_attacked(square(3, rank), enemy)
            && !self.is_attacked(square(2, rank), enemy)
        {
            moves.push(Move {
                from,
                to: square(2, rank),
                promotion: None,
            });
        }
    }

    fn leaves_king_in_check(&self, mv: Move, mover: Side) -> bool {
        self.apply(mv).is_in_check(mover)
    }

    pub fn is_in_check(&self, side: Side) -> bool {
        match self.king_square(side) {
            Some(king) => self.is_attacked(king, side.opponent()),
            // Anti-Chess can reach a position with no king at all; nothing is in check there.
            None => false,
        }
    }

    /// Whether `by` attacks `target` in this position. Serves check, mate and castling safety.
    pub fn is_attacked(&self, target: u8, by: Side) -> bool {
        for from in 0..SQUARES as u8 {
            let Some(piece) = self.squares[from as usize] else {
                continue;
            };
            if piece.side != by {
                continue;
            }
            let file_delta = file_of(target) as i8 - file_of(from) as i8;
            let rank_delta = rank_of(target) as i8 - rank_of(from) as i8;
            let file_distance = file_delta.abs();
            let rank_distance = rank_delta.abs();
            let attacks = match piece.kind {
                Kind::Pawn => {
                    // A pawn captures forwards, which is up for White and down for Black.
                    let forward: i8 = if piece.side.is_white() { 1 } else { -1 };
                    rank_delta == forward && file_distance == 1
                }
                Kind::Knight => {
                    (file_distance == 1 && rank_distance == 2)
                        || (file_distance == 2 && rank_distance == 1)
                }
                Kind::Bishop => file_distance == rank_distance && self.path_is_clear(from, target),
                Kind::Rook => {
                    (file_delta == 0 || rank_delta == 0) && self.path_is_clear(from, target)
                }
                Kind::Queen => {
                    (file_delta == 0 || rank_delta == 0 || file_distance == rank_distance)
                        && self.path_is_clear(from, target)
                }
                Kind::King => file_distance <= 1 && rank_distance <= 1,
            };
            if attacks {
                return true;
            }
        }
        false
    }

    fn path_is_clear(&self, from: u8, to: u8) -> bool {
        let file_step = (file_of(to) as i8 - file_of(from) as i8).signum();
        let rank_step = (rank_of(to) as i8 - rank_of(from) as i8).signum();
        let mut file = file_of(from) as i8 + file_step;
        let mut rank = rank_of(from) as i8 + rank_step;
        while (file != file_of(to) as i8 || rank != rank_of(to) as i8)
            && (0..8).contains(&file)
            && (0..8).contains(&rank)
        {
            if self.squares[square(file as u8, rank as u8) as usize].is_some() {
                return false;
            }
            file += file_step;
            rank += rank_step;
        }
        true
    }

    /// Applies a move that is already known to be legal. Castling moves the rook and en passant removes the pawn
    /// beside the destination, both derived here rather than taken from the input; neither depends on the mode.
    pub fn apply(&self, mv: Move) -> Position {
        let mut next = self.clone();
        let Some(piece) = self.squares[mv.from as usize] else {
            return next;
        };
        let mover = piece.side;

        next.squares[mv.to as usize] = Some(Piece {
            side: mover,
            kind: mv.promotion.unwrap_or(piece.kind),
        });
        next.squares[mv.from as usize] = None;

        let pawn = piece.kind == Kind::Pawn;
        let captured_on_empty = self.squares[mv.to as usize].is_none();
        if pawn && captured_on_empty && file_of(mv.from) != file_of(mv.to) {
            let captured = if mover.is_white() {
                mv.to - 8
            } else {
                mv.to + 8
            };
            next.squares[captured as usize] = None;
        }

        let castle = piece.kind == Kind::King
            && rank_of(mv.from) == rank_of(mv.to)
            && (file_of(mv.to) as i8 - file_of(mv.from) as i8).abs() == 2;
        if castle {
            let rank = rank_of(mv.from);
            let (rook_from, rook_to) = if file_of(mv.to) == 6 {
                (square(7, rank), square(5, rank))
            } else {
                (square(0, rank), square(3, rank))
            };
            next.squares[rook_to as usize] = next.squares[rook_from as usize];
            next.squares[rook_from as usize] = None;
        }

        let touches = |square: u8| mv.from == square || mv.to == square;
        let mut rights = self.castling;
        if touches(square(4, 0)) || touches(square(7, 0)) {
            rights &= !WHITE_KINGSIDE;
        }
        if touches(square(4, 0)) || touches(square(0, 0)) {
            rights &= !WHITE_QUEENSIDE;
        }
        if touches(square(4, 7)) || touches(square(7, 7)) {
            rights &= !BLACK_KINGSIDE;
        }
        if touches(square(4, 7)) || touches(square(0, 7)) {
            rights &= !BLACK_QUEENSIDE;
        }

        let double_push = pawn && (rank_of(mv.to) as i8 - rank_of(mv.from) as i8).abs() == 2;
        let capture = !captured_on_empty || (pawn && file_of(mv.from) != file_of(mv.to));
        Position {
            squares: next.squares,
            side_to_move: mover.opponent(),
            castling: rights,
            en_passant: if double_push {
                Some((mv.from + mv.to) / 2)
            } else {
                None
            },
            halfmove: if capture || pawn {
                0
            } else {
                self.halfmove + 1
            },
            fullmove: if mover == Side::Black {
                self.fullmove + 1
            } else {
                self.fullmove
            },
        }
    }

    /// What the game is in this position.
    pub fn outcome(&self, mode: Mode) -> Outcome {
        let moves = self.legal_moves(mode);
        self.outcome_with(mode, &moves)
    }

    /// The same decision from a move list the caller already generated. The adapter path generates one list per
    /// ply and asks both questions from it; `outcome` costs a second generation, which the fuel budget notices.
    pub fn outcome_with(&self, mode: Mode, moves: &[Move]) -> Outcome {
        if mode.king_is_royal() {
            if !moves.is_empty() {
                return Outcome::Ongoing;
            }
            return if self.is_in_check(self.side_to_move) {
                Outcome::Win(self.side_to_move.opponent())
            } else {
                Outcome::Draw
            };
        }

        let white = self.count_pieces(Side::White);
        let black = self.count_pieces(Side::Black);
        if white == 0 {
            return Outcome::Win(Side::White);
        }
        if black == 0 {
            return Outcome::Win(Side::Black);
        }
        if white == 1 && black == 1 {
            return Outcome::Draw;
        }
        if moves.is_empty() {
            return Outcome::Win(self.side_to_move);
        }
        Outcome::Ongoing
    }
}

// --- the canonical replay -------------------------------------------------------------------------------

/// A starting position as the wire format carries it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartPosition {
    pub fen: String,
}

/// What the phone says happened. Checked, never trusted.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub result: String,
    pub plies: u32,
}

/// The canonical replay — `chess/v1`. See the module documentation for the field rules.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    pub v: u8,
    pub rules: String,
    pub chain_id: u32,
    pub mode: String,
    pub player: String,
    pub start: StartPosition,
    pub moves: Vec<String>,
    pub claimed: Claim,
}

/// What the submission already knows, so the replay cannot redirect itself to another chain, player or mode.
#[derive(Clone, Copy, Debug)]
pub struct Expected<'a> {
    pub chain_id: u32,
    pub player: &'a str,
    pub mode: Mode,
}

/// The result of a successful replay: the game as the referee found it, with digests over the evidence.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VerifiedGame {
    pub outcome: Outcome,
    pub plies: usize,
    pub final_fen: String,
    pub state_digest: [u8; 32],
    pub moves_root: [u8; 32],
    pub replay_root: [u8; 32],
    /// Whether the phone's own assertion agrees with the replay. A false here is not an error: it is a claim that
    /// did not hold, and it is enough to withhold `verified`.
    pub claim_matches: bool,
}

impl VerifiedGame {
    /// The only question the service asks: did the player win, and did the phone tell the truth about it?
    pub fn proves_player_win(&self) -> bool {
        self.outcome == Outcome::Win(PLAYER_SIDE) && self.claim_matches
    }
}

fn sha3(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha3_256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

fn parse_player(text: &str) -> Result<[u8; 32], RefereeError> {
    let trimmed = text.trim().trim_start_matches("0x").to_ascii_lowercase();
    if trimmed.len() != 64 {
        return Err(RefereeError::BadPlayer {
            found: text.to_string(),
        });
    }
    let mut bytes = [0u8; 32];
    for (index, chunk) in trimmed.as_bytes().chunks(2).enumerate() {
        let text = std::str::from_utf8(chunk).map_err(|_| RefereeError::BadPlayer {
            found: text.to_string(),
        })?;
        bytes[index] = u8::from_str_radix(text, 16).map_err(|_| RefereeError::BadPlayer {
            found: text.to_string(),
        })?;
    }
    Ok(bytes)
}

fn parse_uci(text: &str) -> Result<Move, RefereeError> {
    let bytes = text.as_bytes();
    if bytes.len() != 4 && bytes.len() != 5 {
        return Err(RefereeError::IllegalMove {
            ply: 0,
            mv: text.to_string(),
        });
    }
    let from = square_from_name(&bytes[0..2]).ok_or_else(|| RefereeError::IllegalMove {
        ply: 0,
        mv: text.to_string(),
    })?;
    let to = square_from_name(&bytes[2..4]).ok_or_else(|| RefereeError::IllegalMove {
        ply: 0,
        mv: text.to_string(),
    })?;
    let promotion = if bytes.len() == 5 {
        Some(
            Kind::from_letter(bytes[4] as char)
                .filter(|kind| kind.promotion_code().is_some())
                .ok_or_else(|| RefereeError::IllegalMove {
                    ply: 0,
                    mv: text.to_string(),
                })?,
        )
    } else {
        None
    };
    Ok(Move {
        from,
        to,
        promotion,
    })
}

fn move_bytes(moves: &[Move]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(moves.len() * 3);
    for mv in moves {
        bytes.push(mv.from);
        bytes.push(mv.to);
        bytes.push(mv.promotion.and_then(Kind::promotion_code).unwrap_or(255));
    }
    bytes
}

/// `chess_moves_root`, as documented in the module header.
pub fn moves_root(moves: &[Move]) -> [u8; 32] {
    let bytes = move_bytes(moves);
    sha3(&[
        b"UltraChess/moves/v1",
        &(moves.len() as u32).to_le_bytes(),
        &bytes,
    ])
}

/// The envelope hashed by `chess_replay_root`. Exposed so a reviewer can recompute it by hand.
pub fn canonical_envelope(
    chain_id: u32,
    mode: Mode,
    player: &[u8; 32],
    start_fen: &str,
    moves: &[Move],
) -> Vec<u8> {
    let mut envelope = Vec::with_capacity(64 + start_fen.len() + moves.len() * 3);
    envelope.extend_from_slice(RULES_V1.as_bytes());
    envelope.push(FORMAT_VERSION);
    envelope.extend_from_slice(&chain_id.to_le_bytes());
    envelope.push(mode.code());
    envelope.extend_from_slice(player);
    envelope.extend_from_slice(&(start_fen.len() as u16).to_le_bytes());
    envelope.extend_from_slice(start_fen.as_bytes());
    envelope.extend_from_slice(&(moves.len() as u16).to_le_bytes());
    envelope.extend_from_slice(&move_bytes(moves));
    envelope
}

/// `chess_replay_root`, as documented in the module header.
pub fn replay_root(envelope: &[u8]) -> [u8; 32] {
    sha3(&[
        b"UltraChess/replay/v1",
        &(envelope.len() as u32).to_le_bytes(),
        envelope,
    ])
}

/// `chess_state_digest`, as documented in the module header.
pub fn state_digest(fen: &str, outcome: Outcome, plies: usize) -> [u8; 32] {
    sha3(&[
        b"UltraChess/state/v1",
        &(fen.len() as u32).to_le_bytes(),
        fen.as_bytes(),
        &[outcome.code()],
        &(plies as u16).to_le_bytes(),
    ])
}

/// The UCI spelling of a move, so a refusal names the move the same way the client wrote it.
fn move_name(mv: Move) -> String {
    let mut text = square_name(mv.from);
    text.push_str(&square_name(mv.to));
    if let Some(kind) = mv.promotion {
        text.push(kind.letter());
    }
    text
}

/// Plays one move, enforcing the three refusals that are about the move itself: the game must still be running, the
/// move must be legal, and it must belong to the side to move. The host path and the adapter both go through here,
/// so there is one place where "legal" is decided.
fn play_one(position: &Position, mv: Move, mode: Mode, ply: usize) -> Result<Position, RefereeError> {
    // One generation per ply, decided twice from the same list. The adapter runs this under a fuel budget, and
    // generating the moves twice — once to ask "is the game over", once to ask "is this move legal" — multiplied
    // the cost by three across a replay and exhausted it.
    let legal = position.legal_moves(mode);
    if position.outcome_with(mode, &legal) != Outcome::Ongoing {
        return Err(RefereeError::MoveAfterEnd { ply });
    }
    if !legal.contains(&mv) {
        return Err(RefereeError::IllegalMove {
            ply,
            mv: move_name(mv),
        });
    }
    Ok(position.apply(mv))
}

/// Turns a replayed game into the verdict and the digests. The claim is compared here and never feeds the digests.
fn finish(
    start_fen: &str,
    chain_id: u32,
    mode: Mode,
    player: &[u8; 32],
    played: &[Move],
    position: Position,
    claimed: Option<Outcome>,
    claimed_plies: u32,
) -> Result<VerifiedGame, RefereeError> {
    let outcome = position.outcome(mode);
    if outcome == Outcome::Ongoing {
        return Err(RefereeError::Incomplete {
            plies: played.len(),
        });
    }
    let claim_matches = claimed == Some(outcome) && claimed_plies as usize == played.len();
    let final_fen = position.to_fen();
    let envelope = canonical_envelope(chain_id, mode, player, start_fen, played);
    if envelope.len() > MAX_REPLAY_BYTES {
        return Err(RefereeError::TooLarge {
            bytes: envelope.len(),
            limit: MAX_REPLAY_BYTES,
        });
    }
    Ok(VerifiedGame {
        outcome,
        plies: played.len(),
        state_digest: state_digest(&final_fen, outcome, played.len()),
        moves_root: moves_root(played),
        replay_root: replay_root(&envelope),
        final_fen,
        claim_matches,
    })
}

/// Builds the payload an adapter module is handed — the exact bytes [`verify_canonical`] reads back — after the
/// checks that need the text replay. It does not replay the game: legality is decided in one place, in
/// [`verify_canonical`], so the host and the module cannot drift apart.
pub fn payload_for(replay: &Replay, expected: &Expected) -> Result<Vec<u8>, RefereeError> {
    if replay.v != FORMAT_VERSION {
        return Err(RefereeError::UnknownFormat { found: replay.v });
    }
    if replay.rules != RULES_V1 {
        return Err(RefereeError::UnknownRules {
            found: replay.rules.clone(),
        });
    }
    let mode =
        Mode::from_name(&replay.mode).ok_or(RefereeError::EnvelopeMismatch { field: "mode" })?;
    if mode != expected.mode {
        return Err(RefereeError::EnvelopeMismatch { field: "mode" });
    }
    if replay.chain_id != expected.chain_id {
        return Err(RefereeError::EnvelopeMismatch {
            field: "chain_id",
        });
    }
    let player = parse_player(&replay.player)?;
    if player != parse_player(expected.player)? {
        return Err(RefereeError::EnvelopeMismatch { field: "player" });
    }
    if replay.moves.len() > MAX_PLIES {
        return Err(RefereeError::TooManyPlies {
            found: replay.moves.len(),
            limit: MAX_PLIES,
        });
    }
    if replay.start.fen.len() > MAX_REPLAY_BYTES {
        return Err(RefereeError::TooLarge {
            bytes: replay.start.fen.len(),
            limit: MAX_REPLAY_BYTES,
        });
    }

    let start = Position::from_fen(&replay.start.fen)?;
    let start_fen = start.to_fen();
    let mut moves: Vec<Move> = Vec::with_capacity(replay.moves.len());
    for (index, text) in replay.moves.iter().enumerate() {
        moves.push(parse_uci(text).map_err(|_| RefereeError::IllegalMove {
            ply: index + 1,
            mv: text.clone(),
        })?);
    }
    let envelope = canonical_envelope(replay.chain_id, mode, &player, &start_fen, &moves);
    if envelope.len() > MAX_REPLAY_BYTES {
        return Err(RefereeError::TooLarge {
            bytes: envelope.len(),
            limit: MAX_REPLAY_BYTES,
        });
    }
    let claimed = Outcome::from_claimed(&replay.claimed.result);
    Ok(adapter_payload(
        replay.chain_id,
        claimed,
        replay.claimed.plies,
        &envelope,
    ))
}

/// Replays the game and returns what the referee found. A returned value means every move was legal and the game
/// reached a decision; a refusal means the evidence is not usable, not that the player lost.
pub fn verify(replay: &Replay, expected: &Expected) -> Result<VerifiedGame, RefereeError> {
    if replay.v != FORMAT_VERSION {
        return Err(RefereeError::UnknownFormat { found: replay.v });
    }
    if replay.rules != RULES_V1 {
        return Err(RefereeError::UnknownRules {
            found: replay.rules.clone(),
        });
    }
    let mode =
        Mode::from_name(&replay.mode).ok_or(RefereeError::EnvelopeMismatch { field: "mode" })?;
    if mode != expected.mode {
        return Err(RefereeError::EnvelopeMismatch { field: "mode" });
    }
    if replay.chain_id != expected.chain_id {
        return Err(RefereeError::EnvelopeMismatch { field: "chain_id" });
    }
    let player = parse_player(&replay.player)?;
    let expected_player = parse_player(expected.player)?;
    if player != expected_player {
        return Err(RefereeError::EnvelopeMismatch { field: "player" });
    }
    if replay.moves.len() > MAX_PLIES {
        return Err(RefereeError::TooManyPlies {
            found: replay.moves.len(),
            limit: MAX_PLIES,
        });
    }
    if replay.start.fen.len() > MAX_REPLAY_BYTES {
        return Err(RefereeError::TooLarge {
            bytes: replay.start.fen.len(),
            limit: MAX_REPLAY_BYTES,
        });
    }

    let start = Position::from_fen(&replay.start.fen)?;
    let start_fen = start.to_fen();

    let mut position = start;
    let mut played: Vec<Move> = Vec::with_capacity(replay.moves.len());
    for (index, text) in replay.moves.iter().enumerate() {
        let ply = index + 1;
        let mv = parse_uci(text).map_err(|_| RefereeError::IllegalMove {
            ply,
            mv: text.clone(),
        })?;
        position = play_one(&position, mv, mode, ply)?;
        played.push(mv);
    }

    let claimed = Outcome::from_claimed(&replay.claimed.result);
    finish(
        &start_fen,
        replay.chain_id,
        mode,
        &player,
        &played,
        position,
        claimed,
        replay.claimed.plies,
    )
}

// --- the adapter payload -----------------------------------------------------------------------------------

/// The payload version carried by the bytes an adapter module receives.
pub const PAYLOAD_VERSION: u8 = 1;
/// `u8 version ‖ u32le expected_chain ‖ u8 claimed_result ‖ u16le claimed_plies ‖ u32le envelope_len`.
pub const PAYLOAD_HEADER_BYTES: usize = 12;

/// Builds the exact bytes an adapter module is given as its payload. The host and the module share this function, so
/// the two cannot disagree about the layout.
pub fn adapter_payload(
    chain_id: u32,
    claimed_result: Option<Outcome>,
    claimed_plies: u32,
    envelope: &[u8],
) -> Vec<u8> {
    let mut payload = Vec::with_capacity(PAYLOAD_HEADER_BYTES + envelope.len());
    payload.push(PAYLOAD_VERSION);
    payload.extend_from_slice(&chain_id.to_le_bytes());
    payload.push(claimed_result.map(Outcome::code).unwrap_or(0));
    payload.extend_from_slice(&(claimed_plies.min(u16::MAX as u32) as u16).to_le_bytes());
    payload.extend_from_slice(&(envelope.len() as u32).to_le_bytes());
    payload.extend_from_slice(envelope);
    payload
}

/// A cursor over bytes that refuses to read past the end.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let bytes = self.take(2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let bytes = self.take(4)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn done(&self) -> bool {
        self.at == self.bytes.len()
    }
}

fn truncated() -> RefereeError {
    RefereeError::BadEnvelope {
        reason: "the payload ends before it says it does",
    }
}

/// Verifies the canonical payload — the same bytes an adapter module receives — so the host and the module run one set
/// of rules over one set of bytes. `player` is the address the caller has already established; the payload's own
/// address must match it, and its chain must match the chain the payload names as expected.
pub fn verify_canonical(payload: &[u8], player: &[u8; 32]) -> Result<VerifiedGame, RefereeError> {
    let limit = MAX_REPLAY_BYTES + PAYLOAD_HEADER_BYTES;
    if payload.len() > limit {
        return Err(RefereeError::TooLarge {
            bytes: payload.len(),
            limit,
        });
    }

    let mut header = Reader::new(payload);
    let version = header.byte().ok_or_else(truncated)?;
    if version != PAYLOAD_VERSION {
        return Err(RefereeError::BadEnvelope {
            reason: "unknown payload version",
        });
    }
    let expected_chain = header.u32().ok_or_else(truncated)?;
    let claimed_code = header.byte().ok_or_else(truncated)?;
    let claimed_result = match claimed_code {
        0 => None,
        code => Some(Outcome::from_code(code).ok_or(RefereeError::BadEnvelope {
            reason: "the claimed result is not one of the four",
        })?),
    };
    let claimed_plies = u32::from(header.u16().ok_or_else(truncated)?);
    let envelope_len = header.u32().ok_or_else(truncated)? as usize;
    let envelope = header.take(envelope_len).ok_or_else(truncated)?;
    if !header.done() {
        return Err(RefereeError::BadEnvelope {
            reason: "the payload carries bytes after the envelope",
        });
    }

    let mut body = Reader::new(envelope);
    let tag = body.take(RULES_V1.len()).ok_or_else(truncated)?;
    if tag != RULES_V1.as_bytes() {
        return Err(RefereeError::UnknownRules {
            found: String::from_utf8_lossy(tag).into_owned(),
        });
    }
    let format = body.byte().ok_or_else(truncated)?;
    if format != FORMAT_VERSION {
        return Err(RefereeError::UnknownFormat { found: format });
    }
    let chain_id = body.u32().ok_or_else(truncated)?;
    if chain_id != expected_chain {
        return Err(RefereeError::EnvelopeMismatch { field: "chain_id" });
    }
    let mode = Mode::from_code(body.byte().ok_or_else(truncated)?).ok_or(RefereeError::BadEnvelope {
        reason: "the mode code is not one of the three",
    })?;
    let envelope_player = body.take(32).ok_or_else(truncated)?;
    if envelope_player != player {
        return Err(RefereeError::EnvelopeMismatch { field: "player" });
    }
    let fen_len = body.u16().ok_or_else(truncated)? as usize;
    let fen = body.take(fen_len).ok_or_else(truncated)?;
    let fen = std::str::from_utf8(fen).map_err(|_| RefereeError::BadFen {
        reason: "the starting position is not text",
    })?;
    let count = body.u16().ok_or_else(truncated)? as usize;
    if count > MAX_PLIES {
        return Err(RefereeError::TooManyPlies {
            found: count,
            limit: MAX_PLIES,
        });
    }
    let mut moves: Vec<Move> = Vec::with_capacity(count);
    for _ in 0..count {
        let from = body.byte().ok_or_else(truncated)?;
        let to = body.byte().ok_or_else(truncated)?;
        let promotion = match body.byte().ok_or_else(truncated)? {
            255 => None,
            code => Some(Kind::from_promotion_code(code).ok_or(RefereeError::BadEnvelope {
                reason: "the promotion code is not one of the four",
            })?),
        };
        if from as usize >= SQUARES || to as usize >= SQUARES {
            return Err(RefereeError::IllegalMove {
                ply: moves.len() + 1,
                mv: format!("{from:02x}{to:02x}"),
            });
        }
        moves.push(Move {
            from,
            to,
            promotion,
        });
    }
    if !body.done() {
        return Err(RefereeError::BadEnvelope {
            reason: "the envelope carries bytes after the moves",
        });
    }

    let start = Position::from_fen(fen)?;
    let start_fen = start.to_fen();
    let mut position = start;
    let mut played: Vec<Move> = Vec::with_capacity(moves.len());
    for (index, mv) in moves.iter().enumerate() {
        position = play_one(&position, *mv, mode, index + 1)?;
        played.push(*mv);
    }
    finish(
        &start_fen,
        chain_id,
        mode,
        player,
        &played,
        position,
        claimed_result,
        claimed_plies,
    )
}

#[cfg(test)]
mod tests;
