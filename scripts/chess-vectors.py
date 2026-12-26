#!/usr/bin/env python3
"""chess-vectors.py — generate `src/games/chess_vectors.rs`, the canonical Ultra Chess test vectors.

The vectors are byte-complete: every one carries the exact ABI input frame the host would write, the
exact 38-byte verdict expected for it, and the SHA3-256 of both. They are produced here, not in Rust,
because a vector measured from the module under test proves nothing: the module would agree with itself.

The reference is **python-chess**, an independent rules engine with its own move generator, its own
legality rules and its own repetition history. This script replays each scenario on it, takes the result
from *its* verdict, encodes the 38 bytes from `docs/ULTRACHESS_REFEREE_SPEC_V1.md` — an encoding written
here from the document, not from the Rust — and only then writes the file. The Rust test replays the same
bytes through the real module; if the two implementations disagree about a single byte, that test fails.

Differential comparison, in full:

  1. python-chess decides whether each move is legal, and raises on one that is not (the illegal-move
     vector expects exactly that).
  2. python-chess supplies the final position's facts: `is_checkmate`, `is_stalemate`,
     `is_insufficient_material`, `is_repetition(n)`, and the halfmove clock.
  3. The adjudication *order* is implemented below from the spec's §4 table — deliberately by hand, so a
     change to the order has to be made twice, in two languages, before the vectors move.
  4. The outcome byte, the score and both digests are computed here from the documented encoding.
  5. `--check` compares the generated file with the one in the tree; `--write` (the default) replaces it.

Usage
    pip install chess==1.11.2
    python3 scripts/chess-vectors.py            # rewrite src/games/chess_vectors.rs
    python3 scripts/chess-vectors.py --check    # fail if the file in the tree is stale
"""

from __future__ import annotations

import hashlib
import pathlib
import random
import struct
import sys

# The reference engine is imported defensively, because the Anti-Chess adjudicator below is written from the spec
# and does not need it. A run that touches a vector python-chess has to judge refuses to start without it, rather
# than dying on an attribute error halfway through.
try:
    import chess

    REFERENCE_VERSION = chess.__version__
except ModuleNotFoundError:  # pragma: no cover - the message in `main` is what a user sees
    chess = None
    REFERENCE_VERSION = None
ROOT = pathlib.Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "src" / "games" / "chess_vectors.rs"

# The ABI and the payload, from `docs/ULTRACHESS_REFEREE_SPEC_V1.md`.
ABI_BYTE = 1
PAYLOAD_VERSION = 1
GAME_CHESS = 2
CHAIN_ID = 3
DAY = 20_000
FLAG_FEN_START = 1
FLAG_DRAW_AGREED = 2

CLAIM_UNFINISHED, CLAIM_WIN, CLAIM_LOSS, CLAIM_DRAW = 0, 1, 2, 3
OUTCOME_INVALID, OUTCOME_WIN, OUTCOME_LOSS, OUTCOME_TIE, OUTCOME_CANCELLED = 0, 1, 2, 3, 4
OUTCOME_NAMES = {
    OUTCOME_INVALID: "invalid",
    OUTCOME_WIN: "win",
    OUTCOME_LOSS: "loss",
    OUTCOME_TIE: "tie",
    OUTCOME_CANCELLED: "cancelled",
}

PLAYER = bytes([0x2B]) * 32
PROMOTIONS = {"q": 1, "r": 2, "b": 3, "n": 4}


def sha3(data: bytes) -> bytes:
    return hashlib.sha3_256(data).digest()


def frame(payload: bytes) -> bytes:
    """The ABI input frame: abi || player || u32le(len) || payload."""
    return bytes([ABI_BYTE]) + PLAYER + struct.pack("<I", len(payload)) + payload


def encode_payload(fen, player_side, claimed, flags, moves):
    out = bytearray()
    out += bytes([PAYLOAD_VERSION, GAME_CHESS])
    out += struct.pack("<I", CHAIN_ID)
    out += struct.pack("<I", DAY)
    out += bytes([player_side, flags, claimed])
    out += struct.pack("<H", len(moves))
    if flags & FLAG_FEN_START:
        raw = fen.encode("ascii")
        out += bytes([len(raw)]) + raw
    for from_square, to_square, promo in moves:
        out += bytes([from_square, to_square, promo])
    return bytes(out)


def refusal_output(input_frame: bytes) -> bytes:
    return bytes([ABI_BYTE, OUTCOME_INVALID]) + struct.pack("<I", 0) + sha3(b"UltraChess/refused/v1" + input_frame)


def verdict_output(input_frame: bytes, outcome: int, score: int) -> bytes:
    digest = sha3(b"UltraChess/result/v1" + input_frame + bytes([outcome]) + struct.pack("<I", score))
    return bytes([ABI_BYTE, outcome]) + struct.pack("<I", score) + digest


def parse_move(board: chess.Board, text: str):
    """UCI, in the payload's numbering: e2e4, e1g1, a7a8q."""
    move = chess.Move.from_uci(text)
    if move not in board.legal_moves:
        return None
    code = 0
    if move.promotion is not None:
        code = PROMOTIONS[chess.piece_symbol(move.promotion)]
    return (move.from_square, move.to_square, code)


def adjudicate(board: chess.Board, player_side: int, flags: int) -> int:
    """The spec's §4 order, implemented from the document rather than from the Rust."""
    in_check = board.is_check()
    any_move = any(True for _ in board.legal_moves)
    if in_check and not any_move:
        # Mate: the side to move lost.
        side_to_move = 0 if board.turn == chess.WHITE else 1
        return OUTCOME_LOSS if player_side == side_to_move else OUTCOME_WIN
    if (not in_check) and not any_move:
        return OUTCOME_TIE
    if board.is_insufficient_material():
        return OUTCOME_TIE
    if board.is_repetition(5):
        return OUTCOME_TIE
    if board.halfmove_clock >= 150:
        return OUTCOME_TIE
    if board.is_repetition(3):
        return OUTCOME_TIE
    if board.halfmove_clock >= 100:
        return OUTCOME_TIE
    if flags & FLAG_DRAW_AGREED:
        return OUTCOME_TIE
    return OUTCOME_CANCELLED


# --- Anti-Chess, adjudicated from the spec ------------------------------------------------------
#
# python-chess cannot judge Losing Chess: it wants both kings, it applies check, and it has no rule saying a
# capture is compulsory. So the anti vectors are adjudicated by the code below — a second implementation written
# from `docs/ULTRACHESS_REFEREE_SPEC_V2.md` §5, not from the Rust referee. Where the two disagree, one of them is
# wrong and the vector says which bytes to look at.
#
# What this does *not* buy: if both implementations misread the spec the same way, no vector catches it. That is
# why the dead-position predicate also carries a machine proof (4,096 cases in `chess-dead-position-proof.py`).

ANTI_REFERENCE = "spec v2 §5"
WHITE, BLACK = 0, 1
PAWN, KNIGHT, BISHOP, ROOK, QUEEN, KING = "P", "N", "B", "R", "Q", "K"
KNIGHT_STEPS = ((1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2))
BISHOP_DIRS = ((1, 1), (1, -1), (-1, 1), (-1, -1))
ROOK_DIRS = ((1, 0), (-1, 0), (0, 1), (0, -1))
KING_STEPS = ((1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1))
ANTI_PROMOTIONS = {"q": 1, "r": 2, "b": 3, "n": 4, "k": 5}
PROMOTION_KINDS = {1: QUEEN, 2: ROOK, 3: BISHOP, 4: KNIGHT, 5: KING}
START_BOARD = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR"
VARIANT_ANTI = 2


def _file(square):
    return square & 7


def _rank(square):
    return square >> 3


def _square(file, rank):
    return rank * 8 + file


def _on(file, rank):
    return 0 <= file < 8 and 0 <= rank < 8


def _light(square):
    return (_file(square) + _rank(square)) % 2 != 0


def anti_position(board_field=START_BOARD, fen_halfmove=0):
    """A position: 64 entries of `(colour, kind)` or `None`, the side to move, the en passant target, the clock."""
    squares = [None] * 64
    rank, file = 7, 0
    for char in board_field:
        if char == "/":
            rank -= 1
            file = 0
        elif char.isdigit():
            file += int(char)
        else:
            squares[_square(file, rank)] = (WHITE if char.isupper() else BLACK, char.upper())
            file += 1
    return {"squares": squares, "side": WHITE, "ep": None, "halfmove": fen_halfmove}


def _push_promotions(moves, start, end):
    for code in (1, 2, 3, 4, 5):  # the fifth is Anti-Chess only: a pawn may become a king
        moves.append((start, end, code))


def _step_moves(pos, moves, start, steps, side):
    file, rank = _file(start), _rank(start)
    for step_file, step_rank in steps:
        f, r = file + step_file, rank + step_rank
        if not _on(f, r):
            continue
        target = _square(f, r)
        occupant = pos["squares"][target]
        if occupant is None or occupant[0] != side:
            moves.append((start, target, 0))


def _ray_moves(pos, moves, start, directions, side):
    file, rank = _file(start), _rank(start)
    for step_file, step_rank in directions:
        f, r = file + step_file, rank + step_rank
        while _on(f, r):
            target = _square(f, r)
            occupant = pos["squares"][target]
            if occupant is None:
                moves.append((start, target, 0))
            else:
                if occupant[0] != side:
                    moves.append((start, target, 0))
                break
            f += step_file
            r += step_rank


def anti_generate(pos):
    """Every move the pieces allow. There is no check here, so there is no second legality filter."""
    moves = []
    squares = pos["squares"]
    side = pos["side"]
    for start in range(64):
        piece = squares[start]
        if piece is None or piece[0] != side:
            continue
        kind = piece[1]
        file, rank = _file(start), _rank(start)
        if kind == PAWN:
            forward = 1 if side == WHITE else -1
            last = 7 if side == WHITE else 0
            home = 1 if side == WHITE else 6
            if _on(file, rank + forward) and squares[_square(file, rank + forward)] is None:
                one = _square(file, rank + forward)
                if rank + forward == last:
                    _push_promotions(moves, start, one)
                else:
                    moves.append((start, one, 0))
                    if rank == home:
                        two = _square(file, rank + 2 * forward)
                        if squares[two] is None:
                            moves.append((start, two, 0))
            for sideways in (-1, 1):
                if not _on(file + sideways, rank + forward):
                    continue
                target = _square(file + sideways, rank + forward)
                occupant = squares[target]
                if occupant is not None and occupant[0] != side:
                    if rank + forward == last:
                        _push_promotions(moves, start, target)
                    else:
                        moves.append((start, target, 0))
                elif occupant is None and pos["ep"] == target:
                    moves.append((start, target, 0))  # en passant
        elif kind == KNIGHT:
            _step_moves(pos, moves, start, KNIGHT_STEPS, side)
        elif kind == BISHOP:
            _ray_moves(pos, moves, start, BISHOP_DIRS, side)
        elif kind == ROOK:
            _ray_moves(pos, moves, start, ROOK_DIRS, side)
        elif kind == QUEEN:
            _ray_moves(pos, moves, start, BISHOP_DIRS, side)
            _ray_moves(pos, moves, start, ROOK_DIRS, side)
        elif kind == KING:
            _step_moves(pos, moves, start, KING_STEPS, side)  # no castling: it does not exist here
    return moves


def anti_is_capture(pos, move):
    start, end, _ = move
    occupant = pos["squares"][end]
    if occupant is not None:
        return occupant[0] != pos["squares"][start][0]
    return pos["squares"][start][1] == PAWN and pos["ep"] == end and _file(start) != _file(end)


def anti_apply(pos, move):
    start, end, promo = move
    squares = list(pos["squares"])
    piece = squares[start]
    squares[start] = None
    captured = squares[end] is not None or anti_is_capture(pos, move)
    if squares[end] is None and piece[1] == PAWN and _file(start) != _file(end):
        squares[_square(_file(end), _rank(start))] = None  # en passant
    squares[end] = (piece[0], PROMOTION_KINDS[promo]) if promo else piece
    ep = None
    if piece[1] == PAWN and abs(_rank(end) - _rank(start)) == 2:
        ep = _square(_file(start), (_rank(start) + _rank(end)) // 2)
    halfmove = 0 if (piece[1] == PAWN or captured) else pos["halfmove"] + 1
    return {"squares": squares, "side": 1 - pos["side"], "ep": ep, "halfmove": halfmove}


def anti_key(pos):
    """Placement and side to move, plus the en passant square only while a pawn could actually use it."""
    placement = tuple(pos["squares"])
    ep = None
    if pos["ep"] is not None:
        for start, end, _ in anti_generate(pos):
            if end == pos["ep"] and anti_is_capture(pos, (start, end, 0)):
                ep = pos["ep"]
                break
    return (placement, pos["side"], ep)


def anti_dead(pos):
    """§5.4, exactly: exactly two bishops, one a side, on opposite square colours."""
    pieces = [(square, piece) for square, piece in enumerate(pos["squares"]) if piece is not None]
    if len(pieces) != 2:
        return False
    complexes = {}
    for square, (colour, kind) in pieces:
        if kind != BISHOP:
            return False
        complexes.setdefault(colour, set()).add(_light(square))
    if set(complexes) != {WHITE, BLACK}:
        return False
    return len(complexes[WHITE]) == 1 and len(complexes[BLACK]) == 1 and complexes[WHITE] != complexes[BLACK]


def anti_adjudicate(pos, player_side, repetitions):
    """§5.3, in order: a win is losing everything or being stalemated; the draws are repetition, the clock, death."""
    counts = [0, 0]
    for piece in pos["squares"]:
        if piece is not None:
            counts[piece[0]] += 1
    if counts[player_side] == 0:
        return OUTCOME_WIN
    if counts[1 - player_side] == 0:
        return OUTCOME_LOSS
    if not anti_generate(pos):
        return OUTCOME_WIN if pos["side"] == player_side else OUTCOME_LOSS
    if repetitions >= 3 or pos["halfmove"] >= 100:
        return OUTCOME_TIE
    if anti_dead(pos):
        return OUTCOME_TIE
    return OUTCOME_CANCELLED


def _anti_square(name):
    return (ord(name[0]) - ord("a")) + (int(name[1]) - 1) * 8


def anti_replay(moves):
    """Replay a UCI move list under the anti rules, or say which ply is not a game and why."""
    pos = anti_position()
    history = [anti_key(pos)]
    played = []
    for text in moves:
        start, end = _anti_square(text[:2]), _anti_square(text[2:4])
        promo = ANTI_PROMOTIONS[text[4]] if len(text) > 4 else 0
        legal = anti_generate(pos)
        if (start, end, promo) not in legal:
            return None, f"{text} is not a move the pieces allow"
        # A capture, where one exists, must be played. This is the rule of the game, not a legality test.
        if promo == 0 or True:
            if not anti_is_capture(pos, (start, end, promo)) and any(anti_is_capture(pos, m) for m in legal):
                return None, f"{text} ignores a capture that exists"
        played.append((start, end, promo))
        pos = anti_apply(pos, (start, end, promo))
        history.append(anti_key(pos))
    return (pos, played, history), None


def encode_payload_v2(variant, player_side, claimed, moves):
    """`result/v2`: the v1 header with `variant` inserted at offset 11, and everything after it one byte later."""
    out = bytearray()
    out += bytes([2, GAME_CHESS])
    out += struct.pack("<I", CHAIN_ID)
    out += struct.pack("<I", DAY)
    out += bytes([player_side, variant, 0, claimed])
    out += struct.pack("<H", len(moves))
    for start, end, promo in moves:
        out += bytes([start, end, promo])
    return bytes(out)


def verdict_output_v2(input_frame: bytes, outcome: int, score: int) -> bytes:
    digest = sha3(b"UltraChess/result/v2" + input_frame + bytes([outcome]) + struct.pack("<I", score))
    return bytes([ABI_BYTE, outcome]) + struct.pack("<I", score) + digest


def scenario_anti(name, moves, must_be=None, note="", player_side=0):
    """One anti vector: replay here, encode from the spec, and check the declared outcome."""
    replayed, why = anti_replay(moves)
    if replayed is None:
        payload = encode_payload_v2(VARIANT_ANTI, player_side, CLAIM_UNFINISHED,
                                    [(_anti_square(m[:2]), _anti_square(m[2:4]),
                                      ANTI_PROMOTIONS[m[4]] if len(m) > 4 else 0) for m in moves])
        vector = {"name": name, "note": f"{note} — refused: {why}", "outcome": OUTCOME_INVALID,
                  "input": frame(payload), "expected": None, "anti": True}
        if must_be is not None and must_be != OUTCOME_INVALID:
            raise SystemExit(f"{name}: the scenario claims {OUTCOME_NAMES[must_be]} but is refused ({why})")
        return vector
    pos, played, history = replayed
    final_key = history[-1]
    repetitions = history.count(final_key)
    outcome = anti_adjudicate(pos, player_side, repetitions)
    if must_be is not None and outcome != must_be:
        raise SystemExit(f"{name}: expected {OUTCOME_NAMES[must_be]}, this adjudicator says {OUTCOME_NAMES[outcome]}")
    payload = encode_payload_v2(VARIANT_ANTI, player_side, CLAIM_UNFINISHED, played)
    frame_bytes = frame(payload)
    return {"name": name, "note": note, "outcome": outcome, "input": frame_bytes,
            "expected": verdict_output_v2(frame_bytes, outcome, len(played)), "anti": True}


def scenario(name, moves, fen=None, player_side=0, claimed=CLAIM_UNFINISHED, extra_flags=0,
             must_be=None, note=""):
    """Build one vector: replay on the reference, encode the answer, and check the declared result.

    `must_be` is the outcome the scenario is *about*; a scenario whose reference verdict disagrees with
    its own subject fails here rather than being written out as a surprise.
    """
    board = chess.Board(fen) if fen else chess.Board()
    flags = extra_flags | (FLAG_FEN_START if fen else 0)

    played = []
    illegal = None
    for text in moves:
        move = parse_move(board, text)
        if move is None:
            # The illegal move stays in the payload: the request is the one that was made, and a payload
            # that quietly dropped it would be a different — and legal — request.
            raw = chess.Move.from_uci(text)
            code = 0 if raw.promotion is None else PROMOTIONS[chess.piece_symbol(raw.promotion)]
            played.append((raw.from_square, raw.to_square, code))
            illegal = raw
            break
        played.append(move)
        board.push(chess.Move.from_uci(text))

    payload = encode_payload(fen, player_side, claimed, flags, played)
    input_frame = frame(payload)
    if illegal is not None:
        outcome = OUTCOME_INVALID
        expected = refusal_output(input_frame)
    else:
        outcome = adjudicate(board, player_side, flags)
        expected = verdict_output(input_frame, outcome, len(played))

    if must_be is not None and outcome != must_be:
        raise SystemExit(
            f"`{name}` was expected to be {OUTCOME_NAMES[must_be]} but the reference says "
            f"{OUTCOME_NAMES[outcome]} — fix the scenario, not the expectation"
        )
    return {
        "name": name,
        "note": note,
        "outcome": outcome,
        "input": input_frame,
        "expected": expected,
    }



def random_game(plies, seed):
    """A legal game of `plies` half-moves, drawn from a seeded generator so it is reproducible.

    Its purpose is cost, not chess: a long game is the only way to see whether the referee's per-ply work
    fits the host's fuel budget, and a vector is the only place that number can be recorded as evidence.
    """
    rng = random.Random(seed)
    board = chess.Board()
    moves = []
    for _ in range(plies):
        legal = list(board.legal_moves)
        if not legal:
            break
        move = rng.choice(legal)
        moves.append(move.uci())
        board.push(move)
    return moves


def build():
    vectors = [
        # 1. Fool's mate, from the standard start, twice: the same game read from each side.
        scenario(
            "fools-mate/white-is-mated",
            ["f2f3", "e7e5", "g2g4", "d8h4"],
            must_be=OUTCOME_LOSS,
            note="1. f3 e5 2. g4 Qh4# — the player is white",
        ),
        scenario(
            "fools-mate/black-wins",
            ["f2f3", "e7e5", "g2g4", "d8h4"],
            player_side=1,
            claimed=CLAIM_WIN,
            must_be=OUTCOME_WIN,
            note="the same game, the player is black",
        ),
        # 2. Illegal requests.
        scenario(
            "illegal/black-moves-first",
            ["e7e5"],
            must_be=OUTCOME_INVALID,
            note="a move by the side that is not to move",
        ),
        scenario(
            "illegal/pinned-knight",
            ["e2c3"],
            fen="4r2k/8/8/8/8/8/4N3/4K3 w - - 0 1",
            must_be=OUTCOME_INVALID,
            note="the knight is pinned on the e-file and every move leaves the king in check",
        ),
        # 3. Stalemate.
        scenario(
            "stalemate/cornered-king",
            [],
            fen="7k/5Q2/6K1/8/8/8/8/8 b - - 0 1",
            claimed=CLAIM_DRAW,
            must_be=OUTCOME_TIE,
            note="black to move, not in check, no legal move",
        ),
        # Checkmate delivered on the board rather than by the start position.
        scenario(
            "checkmate/back-rank-rook",
            ["a1a8"],
            fen="6k1/5ppp/8/8/8/8/8/R6K w - - 0 1",
            must_be=OUTCOME_WIN,
            note="Ra8# on an empty eighth rank",
        ),
        # 4. Castling: the third move is legal only because the rook is on f1 afterwards.
        scenario(
            "castling/long-castle-then-rook-to-the-eighth",
            ["e1c1", "a8b8", "d1d8"],
            fen="r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
            must_be=OUTCOME_CANCELLED,
            note="white castles long (king c1, rook d1) and the third move is made by that rook, from d1",
        ),
        # 5. En passant: a diagonal move onto an empty square, legal only as an en passant capture.
        scenario(
            "en-passant/capture-on-the-target",
            ["e5d6"],
            fen="4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1",
            must_be=OUTCOME_CANCELLED,
            note="exd6 en passant removes the pawn on d5",
        ),
        # 6. Promotion: mate *because* the pawn promoted to a queen.
        scenario(
            "promotion/queen-mates",
            ["e7e8q"],
            fen="k7/4P3/1K6/8/8/8/8/8 w - - 0 1",
            must_be=OUTCOME_WIN,
            note="e8=Q# — a rook mates too, a bishop or knight does not",
        ),
        # 7. Repetition: knights out and back twice returns the start position for the third time.
        scenario(
            "repetition/threefold-knight-shuffle",
            ["g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8"],
            must_be=OUTCOME_TIE,
            note="the standard position occurs three times",
        ),
        # 8. Fifty-move rule: the hundredth quiet ply.
        scenario(
            "fifty-move/hundredth-quiet-ply",
            ["a1b1"],
            fen="4k3/8/8/8/8/8/8/R3K3 w - - 99 1",
            must_be=OUTCOME_TIE,
            note="the clock reaches 100 without a capture or a pawn move",
        ),
        # 9. Draw by agreement, which is the only thing that authorises one.
        scenario(
            "draw-agreed/flag-and-claim",
            ["e2e4", "e7e5"],
            claimed=CLAIM_DRAW,
            extra_flags=FLAG_DRAW_AGREED,
            must_be=OUTCOME_TIE,
            note="the protocol records an agreement; the position is not terminal",
        ),
        # 10. A long game, so the fuel a real game costs is recorded rather than estimated.
        scenario(
            "long-game/one-hundred-and-twenty-plies",
            random_game(120, seed=20261129),
            note="120 legal plies from a seeded generator; the fuel it costs is why the per-ply check is"
                 " the single-move one",
        ),
        # 11. Unfinished: a game that has simply not ended.
        scenario(
            "unfinished/two-plies",
            ["e2e4", "e7e5"],
            must_be=OUTCOME_CANCELLED,
            note="no terminal condition, so the result is not decided",
        ),
        # 12. Kingside castling: the king crosses f1, the rook lands on f1.
        scenario(
            "castling/kingside",
            ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "e1g1"],
            must_be=OUTCOME_CANCELLED,
            note="O-O: the king goes e1->g1 and the h1 rook to f1, over an empty f1 and an unattacked g1",
        ),
        # 13. Castling through an attacked square is not a move at all.
        scenario(
            "castling/through-check",
            ["e1g1"],
            fen="4k3/8/b7/8/8/8/8/4K2R w K - 0 1",
            must_be=OUTCOME_INVALID,
            note="f1 is attacked by the a6 bishop, so O-O is not a legal move and the replay refuses it",
        ),
        # 14. Promotion onto an occupied square captures and promotes.
        scenario(
            "promotion/capture",
            ["b7a8q"],
            fen="r3k3/1P6/8/8/8/8/8/4K3 w - - 0 1",
            must_be=OUTCOME_CANCELLED,
            note="the b7 pawn captures the a8 rook and promotes: promotion onto an occupied square",
        ),
        # 11. A payload this referee must refuse before it plays anything.
        {
            "name": "malformed/trailing-byte",
            "note": "one byte after the last move, so the payload is not the length it declares",
            "outcome": OUTCOME_INVALID,
            "input": frame(encode_payload(None, 0, 0, 0, [(12, 28, 0)]) + b"\x00"),
            "expected": None,  # filled below, it depends on the frame
        },
        {
            "name": "malformed/missing-promotion",
            "note": "a pawn reaches the last rank without naming a piece",
            "outcome": OUTCOME_INVALID,
            "input": frame(encode_payload("4k3/P7/8/8/8/8/8/4K3 w - - 0 1", 0, 0, FLAG_FEN_START,
                                          [(48, 56, 0)])),
            "expected": None,
        },
        # 20. Anti-Chess. Every one of these is a play from the standard position, because `result/v2` forbids a
        # start in an anti payload (§3) — a scenario that needs a FEN cannot be an anti vector at all.
        scenario_anti(
            "anti/legal-move",
            ["e2e4"],
            must_be=OUTCOME_CANCELLED,
            note="1. e4, no capture available, so the game simply goes on",
        ),
        scenario_anti(
            "anti/capture-taken",
            ["e2e4", "d7d5", "e4d5"],
            must_be=OUTCOME_CANCELLED,
            note="1. e4 d5 2. exd5 — a capture, taken because it must be",
        ),
        scenario_anti(
            "anti/mandatory-capture-refused",
            ["e2e4", "d7d5", "g1f3"],
            must_be=OUTCOME_INVALID,
            note="after 1. e4 d5 the pawn on e4 can take, so a knight move is not a move in this game",
        ),
        scenario_anti(
            "anti/castling-refused",
            ["e1g1"],
            must_be=OUTCOME_INVALID,
            note="the king's two-square move is castling, and castling does not exist here",
        ),
        scenario_anti(
            "anti/threefold",
            ["b1c3", "b8c6", "c3b1", "c6b8", "b1c3", "b8c6", "c3b1", "c6b8"],
            must_be=OUTCOME_TIE,
            note="knights out and back twice: the start position occurs for the third time",
        ),
    ]
    for vector in vectors:
        if vector["expected"] is None:
            vector["expected"] = refusal_output(vector["input"])
    return vectors


def reference_label(vectors) -> str:
    """What decided these expectations.

    It stays exactly `python-chess <version>` while every vector is standard chess, so regenerating a v1-only set
    is byte-identical to what was there before. An anti vector adds the spec, because python-chess cannot judge
    Losing Chess and claiming otherwise would be a lie in the file itself.
    """
    label = f"python-chess {REFERENCE_VERSION}"
    if any(vector.get("anti") for vector in vectors):
        label += f"; {ANTI_REFERENCE}"
    return label


def render(vectors) -> str:
    lines = [
        "//! The canonical Ultra Chess test vectors, byte-complete.",
        "//!",
        "//! **Generated. Do not edit by hand.** `scripts/chess-vectors.py` produced this file from the",
        f"//! scenarios it documents, adjudicated by an independent reference (`python-chess {REFERENCE_VERSION}`),",
        "//! and encoded from `docs/ULTRACHESS_REFEREE_SPEC_V1.md` — not from the Rust referee, which is the",
        "//! thing these vectors exist to check.",
        "//!",
        "//! `input` is the whole ABI frame the host writes; `expected_output` is the 38 bytes the module must",
        "//! return for it. The two hashes are SHA3-256 over those exact bytes, computed here, so a vector whose",
        "//! bytes were edited out of band fails before anything runs.",
        "",
        "/// One scenario: the request, the answer, and what the answer means.",
        "pub struct Vector {",
        "    pub name: &'static str,",
        "    pub note: &'static str,",
        "    /// The ABI outcome byte this vector is about: 0 invalid, 1 win, 2 loss, 3 tie, 4 cancelled.",
        "    pub outcome: u8,",
        "    /// The ABI input frame, hex.",
        "    pub input: &'static str,",
        "    /// The 38-byte verdict expected for it, hex.",
        "    pub expected_output: &'static str,",
        "    /// SHA3-256 of `input`, hex.",
        "    pub input_hash: &'static str,",
        "    /// SHA3-256 of `expected_output`, hex.",
        "    pub expected_output_hash: &'static str,",
        "}",
        "",
        f"/// The reference the expectations came from.",
        f'pub const REFERENCE: &str = "{reference_label(vectors)}";',
        "",
        "pub const VECTORS: &[Vector] = &[",
    ]
    for vector in vectors:
        lines += [
            "    Vector {",
            f'        name: "{vector["name"]}",',
            f'        note: "{vector["note"]}",',
            f'        outcome: {vector["outcome"]},',
            f'        input: "{vector["input"].hex()}",',
            f'        expected_output: "{vector["expected"].hex()}",',
            f'        input_hash: "{sha3(vector["input"]).hex()}",',
            f'        expected_output_hash: "{sha3(vector["expected"]).hex()}",',
            "    },",
        ]
    lines += ["];", ""]
    return "\n".join(lines)


def main() -> int:
    if chess is None:
        print(
            "this generator needs python-chess to judge the v1 and classic/random vectors:\n"
            "    python3 -m venv /tmp/h8-venv && /tmp/h8-venv/bin/pip install chess==1.11.2\n"
            "    /tmp/h8-venv/bin/python scripts/chess-vectors.py",
            file=sys.stderr,
        )
        return 2
    vectors = build()
    rendered = render(vectors)
    if "--check" in sys.argv:
        current = OUTPUT.read_text() if OUTPUT.exists() else ""
        if current != rendered:
            print(f"{OUTPUT.relative_to(ROOT)} is stale: run python3 scripts/chess-vectors.py", file=sys.stderr)
            return 1
        print(f"{OUTPUT.relative_to(ROOT)} matches the generator ({len(vectors)} vectors)")
        return 0
    OUTPUT.write_text(rendered)
    print(f"wrote {OUTPUT.relative_to(ROOT)}: {len(vectors)} vectors, reference python-chess {REFERENCE_VERSION}")
    for vector in vectors:
        print(f"  {vector['name']:38s} {OUTCOME_NAMES[vector['outcome']]:10s} "
              f"in {len(vector['input']):4d}B  sha3 {sha3(vector['input']).hex()[:16]}…")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
