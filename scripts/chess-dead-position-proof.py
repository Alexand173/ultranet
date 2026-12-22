#!/usr/bin/env python3
"""Bounded proof for the dead-position predicate of `docs/ULTRACHESS_REFEREE_SPEC_V2.md` §5.4.

The predicate the referee implements for Anti-Chess is deliberately narrow:

    exactly one bishop per side, standing on squares of opposite colour, and nothing else on the board

§5.4 claims three things about such a position, and this script checks all three by enumeration rather than
by argument. The enumeration is small and complete — every placement of two bishops on opposite complexes,
for each side to move — so "checked" here means checked, not sampled. It is not a search of the Anti-Chess
state space and does not pretend to be one.

    (i)   no capture is available, now or ever: the opponent's bishop is never on one of the mover's
          diagonals, because diagonal squares share the bishop's square colour;
    (ii)  the side to move always has a legal move, so a stalemate — which *wins* in Anti-Chess — can never
          arise. The board edge is the case geometry alone does not settle, so it is enumerated too;
    (iii) the set is closed: every legal move is a non-capture, so the predicate still holds afterwards.

Exit code 0 means the predicate is sound for the cases it claims. Anything else is a bug in the predicate or
in this script, and the predicate must not ship.

Run: python3 scripts/chess-dead-position-proof.py
"""

import sys

# a1 = 0 … h8 = 63, file-major, the numbering the payload uses.
# Light iff (file + rank) is odd, matching `board.rs`:773.
DIAGONALS = ((1, 1), (1, -1), (-1, 1), (-1, -1))
CORNERS = (0, 7, 56, 63)


def square(file: int, rank: int) -> int:
    return rank * 8 + file


def file_of(square_number: int) -> int:
    return square_number & 7


def rank_of(square_number: int) -> int:
    return square_number >> 3


def is_light(square_number: int) -> bool:
    return (file_of(square_number) + rank_of(square_number)) % 2 != 0


def diagonal_squares(start: int) -> list[int]:
    """Every square on the bishop's diagonals, walked to the board edge."""
    out: list[int] = []
    for step_file, step_rank in DIAGONALS:
        file, rank = file_of(start) + step_file, rank_of(start) + step_rank
        while 0 <= file < 8 and 0 <= rank < 8:
            out.append(square(file, rank))
            file += step_file
            rank += step_rank
    return out


def legal_bishop_moves(start: int, occupied: set[int]) -> list[int]:
    """Bishop moves from `start`, stopping each ray at the board edge or the first occupied square."""
    out: list[int] = []
    for step_file, step_rank in DIAGONALS:
        file, rank = file_of(start) + step_file, rank_of(start) + step_rank
        while 0 <= file < 8 and 0 <= rank < 8:
            target = square(file, rank)
            if target in occupied:
                break
            out.append(target)
            file += step_file
            rank += step_rank
    return out


def main() -> int:
    cases = 0
    no_move: list[tuple[int, int, str]] = []
    captures_available = 0
    closure_violations = 0
    corner_cases = 0
    histogram: dict[int, int] = {}

    for white in range(64):
        for black in range(64):
            if is_light(white) == is_light(black):
                continue  # the predicate requires opposite complexes
            for mover_side in ("white", "black"):
                cases += 1
                mover, opponent = (white, black) if mover_side == "white" else (black, white)
                occupied = {mover, opponent}
                moves = legal_bishop_moves(mover, occupied)

                # (ii) the side to move always has a legal move
                if not moves:
                    no_move.append((mover, opponent, mover_side))
                histogram[len(moves)] = histogram.get(len(moves), 0) + 1
                if mover in CORNERS:
                    corner_cases += 1

                # (i) the opponent is never capturable
                if opponent in diagonal_squares(mover):
                    captures_available += 1

                # (iii) closure: the predicate still holds after any legal move
                for target in moves:
                    if is_light(target) == is_light(opponent):
                        closure_violations += 1

    print(f"cases (placement x side to move)       : {cases}")
    print(f"positions with no legal move           : {len(no_move)}")
    print(f"placements where a capture is available: {captures_available}")
    print(f"closure violations                     : {closure_violations}")
    print(f"corner-bishop cases                    : {corner_cases}")
    print("legal moves per position               :", dict(sorted(histogram.items())))
    for mover, opponent, side in no_move:
        print(f"  NO MOVE: {side} bishop {mover} against {opponent}")

    ok = not no_move and not captures_available and not closure_violations
    print("predicate is sound for every case it claims" if ok else "PREDICATE IS NOT SOUND")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
