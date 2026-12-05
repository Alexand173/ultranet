//! The referee's proofs.
//!
//! The perft counts and the pinned digests are the two structural checks: perft says the move generator is a chess
//! generator rather than something that merely compiles, and the digests say the canonical bytes are the ones this
//! module documents. The rest of the file is the rules: what is legal, what is refused, and what a claim can never
//! buy.

use super::*;

/// 64 hex characters, the shape the service already requires of an address.
const PLAYER: &str = "abababababababababababababababababababababababababababababababab";
const CHESS_CHAIN: u32 = 3;

fn replay(fen: &str, mode: &str, moves: &[&str], result: &str, plies: u32) -> Replay {
    Replay {
        v: FORMAT_VERSION,
        rules: RULES_V1.to_string(),
        chain_id: CHESS_CHAIN,
        mode: mode.to_string(),
        player: PLAYER.to_string(),
        start: StartPosition {
            fen: fen.to_string(),
        },
        moves: moves.iter().map(|mv| (*mv).to_string()).collect(),
        claimed: Claim {
            result: result.to_string(),
            plies,
        },
    }
}

fn expected(mode: Mode) -> Expected<'static> {
    Expected {
        chain_id: CHESS_CHAIN,
        player: PLAYER,
        mode,
    }
}

fn perft(position: &Position, mode: Mode, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = position.legal_moves(mode);
    if depth == 1 {
        return moves.len() as u64;
    }
    moves
        .into_iter()
        .map(|mv| perft(&position.apply(mv), mode, depth - 1))
        .sum()
}

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

// --- the move generator ------------------------------------------------------------------------------

#[test]
fn perft_matches_the_known_counts_for_the_starting_position() {
    let start = Position::start();
    assert_eq!(perft(&start, Mode::Classic, 1), 20, "twenty first moves");
    assert_eq!(perft(&start, Mode::Classic, 2), 400, "four hundred lines");
    assert_eq!(
        perft(&start, Mode::Classic, 3),
        8_902,
        "eight thousand nine hundred and two"
    );
}

#[test]
fn a_move_by_the_side_that_is_not_to_move_is_illegal() {
    let start = Position::start();
    assert!(!start.legal_moves(Mode::Classic).contains(&Move {
        from: 52,
        to: 36,
        promotion: None,
    })); // e7e5 with White to move
}

#[test]
fn castling_is_legal_only_when_the_squares_between_are_empty() {
    // The case that makes a naive replay wrong: after 1.e4 e5 the f1 bishop is still on f1, so `e1g1` is not a
    // legal move and a replay that accepts it is replaying nothing.
    let mut position = Position::start();
    for text in ["e2e4", "e7e5"] {
        let mv = parse_uci(text).unwrap();
        assert!(
            position.legal_moves(Mode::Classic).contains(&mv),
            "{text} must be legal"
        );
        position = position.apply(mv);
    }
    let castle = parse_uci("e1g1").unwrap();
    assert!(
        !position.legal_moves(Mode::Classic).contains(&castle),
        "e1g1 is illegal while f1 is occupied"
    );

    // With the bishop and the knight developed it becomes legal, and the referee records both the king and the rook.
    for text in ["g1f3", "b8c6", "f1c4", "f8c5"] {
        let mv = parse_uci(text).unwrap();
        position = position.apply(mv);
    }
    let castle = parse_uci("e1g1").unwrap();
    assert!(position.legal_moves(Mode::Classic).contains(&castle));
    let castled = position.apply(castle);
    assert_eq!(
        castled.piece_at(6).map(|piece| piece.kind),
        Some(Kind::King),
        "king on g1"
    );
    assert_eq!(
        castled.piece_at(5).map(|piece| piece.kind),
        Some(Kind::Rook),
        "rook on f1"
    );
    assert_eq!(castled.piece_at(7), None, "h1 is empty");
    assert_eq!(castled.castling & WHITE_KINGSIDE, 0, "the right is spent");
    assert_eq!(
        castled.castling & WHITE_QUEENSIDE,
        0,
        "castling moves the king, so both rights are spent"
    );
}

#[test]
fn en_passant_removes_the_pawn_beside_the_destination() {
    let mut position = Position::start();
    for text in ["e2e4", "a7a6", "e4e5", "d7d5"] {
        let mv = parse_uci(text).unwrap();
        position = position.apply(mv);
    }
    let capture = parse_uci("e5d6").unwrap();
    assert!(position.legal_moves(Mode::Classic).contains(&capture));
    let after = position.apply(capture);
    assert_eq!(
        after.piece_at(43).map(|piece| piece.kind),
        Some(Kind::Pawn),
        "the pawn is on d6"
    );
    assert_eq!(after.piece_at(35), None, "the d5 pawn is gone");
    assert_eq!(after.piece_at(36), None, "e5 is empty");
}

#[test]
fn a_pawn_on_the_last_rank_must_promote() {
    let position = Position::from_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    let moves = position.legal_moves(Mode::Classic);
    assert!(
        !moves
            .iter()
            .any(|mv| mv.from == 48 && mv.to == 56 && mv.promotion.is_none()),
        "the pawn may not reach the last rank without promoting"
    );
    for kind in [Kind::Queen, Kind::Rook, Kind::Bishop, Kind::Knight] {
        assert!(moves.contains(&Move {
            from: 48,
            to: 56,
            promotion: Some(kind),
        }));
    }
    assert!(
        !moves.iter().any(|mv| mv.promotion == Some(Kind::King)),
        "a second king is never a promotion"
    );
}

// --- outcomes ------------------------------------------------------------------------------------------

#[test]
fn scholars_mate_is_replayed_to_mate() {
    let game = verify(
        &replay(
            START_FEN,
            "classic",
            &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"],
            "player_win",
            7,
        ),
        &expected(Mode::Classic),
    )
    .expect("a legal game is replayed");

    assert_eq!(game.outcome, Outcome::Win(Side::White));
    assert_eq!(game.plies, 7);
    assert!(game.claim_matches);
    assert!(game.proves_player_win());
    assert_eq!(
        game.final_fen,
        "r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 4"
    );
}

#[test]
fn a_checkmate_that_is_not_the_players_win_is_not_a_player_win() {
    // The same mate, claimed the other way round: the replay is fine, the claim is not.
    let game = verify(
        &replay(
            START_FEN,
            "classic",
            &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"],
            "draw",
            7,
        ),
        &expected(Mode::Classic),
    )
    .expect("the moves are legal");
    assert_eq!(game.outcome, Outcome::Win(Side::White));
    assert!(!game.claim_matches, "a draw was claimed");
    assert!(
        !game.proves_player_win(),
        "a false claim cannot buy a verified win"
    );
}

#[test]
fn a_wrong_ply_count_is_a_claim_that_does_not_hold() {
    let game = verify(
        &replay(
            START_FEN,
            "classic",
            &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"],
            "player_win",
            9,
        ),
        &expected(Mode::Classic),
    )
    .expect("the moves are legal");
    assert_eq!(game.plies, 7);
    assert!(!game.claim_matches);
    assert!(!game.proves_player_win());
}

#[test]
fn stalemate_is_a_draw() {
    let position = Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    assert_eq!(position.outcome(Mode::Classic), Outcome::Draw);
    assert!(
        !position.is_in_check(Side::Black),
        "a stalemate is not a check"
    );

    let game = verify(
        &replay("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1", "classic", &[], "draw", 0),
        &expected(Mode::Classic),
    )
    .expect("a decided position replays");
    assert_eq!(game.outcome, Outcome::Draw);
    assert_eq!(game.plies, 0);
    assert!(game.claim_matches);
}

#[test]
fn anti_chess_forces_a_capture_when_one_exists() {
    let position = Position::from_fen("4k3/8/8/8/8/8/4p3/4K3 w - - 0 1").unwrap();
    let moves = position.legal_moves(Mode::AntiChess);
    assert_eq!(
        moves,
        vec![Move {
            from: 4,
            to: 12,
            promotion: None,
        }],
        "with a capture available the king may only take the pawn"
    );
    // The same position under classic rules is not restricted to the capture.
    assert!(position.legal_moves(Mode::Classic).len() > 1);
}

#[test]
fn anti_chess_is_decided_by_the_pieces_left() {
    // Two bare kings cannot resolve.
    let bare = Position::from_fen("8/8/8/4k3/8/4K3/8/8 w - - 0 1").unwrap();
    assert_eq!(bare.outcome(Mode::AntiChess), Outcome::Draw);

    // Losing chess: the side that loses its last piece wins. The player is White, so Black taking White's king is
    // the player's win — the position is empty of White pieces, and that is the rule, not a bug.
    let player_wins = verify(
        &replay(
            "7k/6q1/8/8/8/8/8/K7 b - - 0 1",
            "anti",
            &["g7a1"],
            "player_win",
            1,
        ),
        &expected(Mode::AntiChess),
    )
    .expect("the capture is legal in this mode");
    assert_eq!(player_wins.outcome, Outcome::Win(Side::White));
    assert_eq!(player_wins.plies, 1);
    assert!(player_wins.proves_player_win());
    assert_eq!(player_wins.final_fen, "7k/8/8/8/8/8/8/q7 w - - 0 2");

    // The mirror image: when the player takes the opponent's last piece, the opponent wins. The same claim is then
    // a claim that does not hold, and it cannot buy a verified win.
    let player_loses = verify(
        &replay(
            "7k/6Q1/8/8/8/8/8/K7 w - - 0 1",
            "anti",
            &["g7h8"],
            "player_win",
            1,
        ),
        &expected(Mode::AntiChess),
    )
    .expect("the capture is legal in this mode");
    assert_eq!(player_loses.outcome, Outcome::Win(Side::Black));
    assert!(!player_loses.claim_matches);
    assert!(!player_loses.proves_player_win());
}

#[test]
fn a_random_start_carries_its_own_position_and_no_castling() {
    // The client's `random` mode is ordinary chess from a shuffled back rank with castling switched off. The
    // referee needs no special case: the position says both things.
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1";
    let position = Position::from_fen(fen).unwrap();
    assert!(position
        .legal_moves(Mode::Random)
        .iter()
        .all(|mv| !(mv.from == 4 && file_of(mv.to) == 6)));
}

// --- refusals ------------------------------------------------------------------------------------------

#[test]
fn an_illegal_move_is_refused_with_its_ply() {
    let error = verify(
        &replay(
            START_FEN,
            "classic",
            &["e2e4", "e7e5", "e1g1"],
            "player_win",
            3,
        ),
        &expected(Mode::Classic),
    )
    .expect_err("e1g1 is not legal while f1 is occupied");
    assert_eq!(
        error,
        RefereeError::IllegalMove {
            ply: 3,
            mv: "e1g1".to_string()
        }
    );
    assert_eq!(error.code(), "invalid_replay");
}

#[test]
fn a_move_after_the_game_is_decided_is_refused() {
    let error = verify(
        &replay(
            START_FEN,
            "classic",
            &[
                "e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7", "a7a6",
            ],
            "player_win",
            8,
        ),
        &expected(Mode::Classic),
    )
    .expect_err("mate ended the game at ply 7");
    assert_eq!(error, RefereeError::MoveAfterEnd { ply: 8 });
}

#[test]
fn an_unfinished_game_is_an_incomplete_replay() {
    let error = verify(
        &replay(
            START_FEN,
            "classic",
            &["e2e4", "e7e5", "f1c4"],
            "player_win",
            3,
        ),
        &expected(Mode::Classic),
    )
    .expect_err("the game is still going");
    assert_eq!(error, RefereeError::Incomplete { plies: 3 });
    assert_eq!(error.code(), "incomplete_replay");
}

#[test]
fn an_unknown_rules_version_is_refused() {
    let mut request = replay(START_FEN, "classic", &["e2e4"], "player_win", 1);
    request.rules = "chess/v2".to_string();
    let error = verify(&request, &expected(Mode::Classic)).expect_err("v2 is not implemented");
    assert_eq!(
        error,
        RefereeError::UnknownRules {
            found: "chess/v2".to_string()
        }
    );
    assert_eq!(error.code(), "invalid_replay");
}

#[test]
fn an_unknown_format_version_is_refused() {
    let mut request = replay(START_FEN, "classic", &["e2e4"], "player_win", 1);
    request.v = 2;
    assert_eq!(
        verify(&request, &expected(Mode::Classic)).expect_err("format 2 is not implemented"),
        RefereeError::UnknownFormat { found: 2 }
    );
}

#[test]
fn a_replay_for_another_chain_player_or_mode_is_refused() {
    let base = replay(START_FEN, "classic", &["e2e4"], "player_win", 1);

    let mut other_chain = base.clone();
    other_chain.chain_id = CHESS_CHAIN + 1;
    assert_eq!(
        verify(&other_chain, &expected(Mode::Classic)).expect_err("another chain"),
        RefereeError::EnvelopeMismatch { field: "chain_id" }
    );

    let mut other_player = base.clone();
    other_player.player = "cd".repeat(32);
    assert_eq!(
        verify(&other_player, &expected(Mode::Classic)).expect_err("another player"),
        RefereeError::EnvelopeMismatch { field: "player" }
    );

    let mut other_mode = base.clone();
    other_mode.mode = "anti".to_string();
    assert_eq!(
        verify(&other_mode, &expected(Mode::Classic)).expect_err("another mode"),
        RefereeError::EnvelopeMismatch { field: "mode" }
    );

    assert_eq!(
        verify(&base, &expected(Mode::Random)).expect_err("the submission says random"),
        RefereeError::EnvelopeMismatch { field: "mode" }
    );
}

#[test]
fn a_start_position_without_two_kings_is_refused() {
    let error = Position::from_fen("8/8/8/8/8/8/8/4K3 w - - 0 1").expect_err("no black king");
    assert_eq!(
        error,
        RefereeError::BadFen {
            reason: "each side must start with exactly one king"
        }
    );
}

#[test]
fn a_replay_longer_than_the_limit_is_refused() {
    let moves: Vec<&str> = std::iter::repeat_n("e2e4", MAX_PLIES + 1).collect();
    let error = verify(
        &replay(START_FEN, "classic", &moves, "player_win", 1),
        &expected(Mode::Classic),
    )
    .expect_err("too many moves");
    assert_eq!(
        error,
        RefereeError::TooManyPlies {
            found: MAX_PLIES + 1,
            limit: MAX_PLIES
        }
    );
}

// --- determinism and the canonical bytes ----------------------------------------------------------------

#[test]
fn the_same_replay_twice_produces_identical_digests() {
    let request = replay(
        START_FEN,
        "classic",
        &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"],
        "player_win",
        7,
    );
    let first = verify(&request, &expected(Mode::Classic)).unwrap();
    let second = verify(&request, &expected(Mode::Classic)).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.replay_root, second.replay_root);
    assert_eq!(first.moves_root, second.moves_root);
    assert_eq!(first.state_digest, second.state_digest);
}

#[test]
fn the_envelope_ignores_how_the_fen_was_spelled() {
    // Four fields and six fields describe the same position, so they must hash the same.
    let short = Position::from_fen("4k3/P7/8/8/8/8/8/4K3 w - -").unwrap();
    let long = Position::from_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert_eq!(short.to_fen(), long.to_fen());

    let moves = vec![parse_uci("a7a8q").unwrap()];
    let player = parse_player(PLAYER).unwrap();
    assert_eq!(
        canonical_envelope(CHESS_CHAIN, Mode::Classic, &player, &short.to_fen(), &moves),
        canonical_envelope(CHESS_CHAIN, Mode::Classic, &player, &long.to_fen(), &moves)
    );
}

/// The digests below were computed from this module's documented byte layout by a separate implementation
/// (`hashlib.sha3_256` in Python), not by running this code. They pin the layout, so a change to field order, to
/// an integer width or to a domain tag fails here rather than in production.
#[test]
fn pinned_canonical_vectors() {
    let player = parse_player(PLAYER).unwrap();

    let cases: Vec<(&str, u8, &str, &[&str], &str, &str)> = vec![
        (
            "castling, ten plies",
            Mode::Classic.code(),
            START_FEN,
            &[
                "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "e1g1", "g8f6", "d2d3", "e8g8",
            ],
            "bc285862d0c27f58ff4110f30a85eee3d1dcd91d5ae92db6b5623b334ec08809",
            "937d8e3e59d69c7f647866dea2890a28f9e1f97873480a530eef461cb59947a4",
        ),
        (
            "scholar's mate, seven plies",
            Mode::Classic.code(),
            START_FEN,
            &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"],
            "97ea9b803c722f9310fc955ec72701a3be96728bef89d948ebc45ff2738c16b0",
            "d0bc16869b892fd9a0f5321badb265950c54371af614384aa27a60ca26fd04fd",
        ),
        (
            "promotion, one ply",
            Mode::Classic.code(),
            "4k3/P7/8/8/8/8/8/4K3 w - - 0 1",
            &["a7a8q"],
            "c575b9d915ffdc37b8d2e814eb658d09b6c16b9d2345ab685a3a75447908bfc6",
            "dad8127db34f778bfbd2f5eb2772f2ff7b81b0c3e5f454ee142744a9393eb5a2",
        ),
        (
            "en passant, five plies",
            Mode::Classic.code(),
            START_FEN,
            &["e2e4", "a7a6", "e4e5", "d7d5", "e5d6"],
            "33a05d01f995d840ed0a9fba65ac600d8cdc81c45d2c48f652fba0bb2f4e5cc9",
            "5b8d47654b71766941a01ac405e689766516d30faf1f7354c5ff848eb6586285",
        ),
        (
            "anti mode code, three plies",
            Mode::AntiChess.code(),
            START_FEN,
            &["e2e4", "e7e5", "f1c4"],
            "9411de2b007e2dd493691ec963b2b31e8085a251afaeb5fdb4c251782854ac29",
            "f0a404dc1409a6b267c3b1cc4496625bc9f8b1ac07475abb7b69c4b27c903861",
        ),
    ];

    for (name, mode_code, fen, moves, expected_moves_root, expected_replay_root) in cases {
        let mode = match mode_code {
            0 => Mode::Classic,
            1 => Mode::Random,
            _ => Mode::AntiChess,
        };
        let parsed: Vec<Move> = moves.iter().map(|text| parse_uci(text).unwrap()).collect();
        let normalised = Position::from_fen(fen).unwrap().to_fen();
        let envelope = canonical_envelope(CHESS_CHAIN, mode, &player, &normalised, &parsed);
        assert_eq!(
            to_hex(&moves_root(&parsed)),
            expected_moves_root,
            "{name}: chess_moves_root"
        );
        assert_eq!(
            to_hex(&replay_root(&envelope)),
            expected_replay_root,
            "{name}: chess_replay_root"
        );
    }
}

#[test]
fn the_state_digest_binds_the_final_position_and_the_result() {
    // Computed independently, like the roots above.
    assert_eq!(
        to_hex(&state_digest(
            "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1",
            Outcome::Draw,
            0
        )),
        "e2b24c39c63e91defb4d07b123061f8616f77d23d3c2f5fabce163268ffdbe46"
    );
    assert_eq!(
        to_hex(&state_digest(
            "8/8/8/4k3/8/4K3/8/8 w - - 0 1",
            Outcome::Draw,
            0
        )),
        "ed9bf090008ef699a3a076768080f7ad7928341fc160c8fef335f38c796ce413"
    );
    // The result is part of the digest: the same position with another outcome hashes differently.
    assert_ne!(
        state_digest("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1", Outcome::Draw, 0),
        state_digest(
            "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1",
            Outcome::Win(Side::White),
            0
        )
    );
}

fn to_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

// --- the mode table -------------------------------------------------------------------------------------

#[test]
fn the_mode_names_and_codes_are_the_ones_the_rest_of_the_service_uses() {
    assert_eq!(Mode::from_name("classic").map(Mode::code), Some(0));
    assert_eq!(Mode::from_name("random").map(Mode::code), Some(1));
    assert_eq!(Mode::from_name("anti").map(Mode::code), Some(2));
    assert_eq!(Mode::from_name("Anti-Chess"), None);
    assert!(!Mode::AntiChess.king_is_royal());
    assert!(Mode::AntiChess.captures_are_compulsory());
    assert!(Mode::Classic.king_is_royal());
    assert!(!Mode::Classic.captures_are_compulsory());
    assert_eq!(Mode::Random.king_is_royal(), Mode::Classic.king_is_royal());
}
