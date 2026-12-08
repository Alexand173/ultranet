#!/usr/bin/env python3
"""UltraGrid reference port, written from the documentation of `src/ultragrid/mod.rs` and the payload
layout documented in `adapters/grid-verifier/src/lib.rs` alone.

It exists so three implementations have an independent target: the Rust engine, the WebAssembly module
and the Android (Kotlin) port. If this file agrees with the Rust pins on every value, the written rules
fully determine the puzzles, the boards and the day roots — and nothing here was obtained by calling
Rust code or by copying a value out of a failing assertion.

    python3 tools/ultragrid_reference.py --check
    python3 tools/ultragrid_reference.py --emit          # every pinned v2 value, as JSON
    python3 tools/ultragrid_reference.py --vectors       # the four canonical verifier vectors
    python3 tools/ultragrid_reference.py --digests --module <sha3-hex>

`--vectors` and `--digests` are what an operator needs to prepare a verifier submission for a rebuilt
module: the vectors are the published set, and the digests are what an owner signs. Both are computed
here, from the documented encodings, so a re-pin cannot launder a mistake in the Rust code.
"""
import datetime
import hashlib
import json
import struct
import sys

# --- primitives -----------------------------------------------------------------------------------

def sha3(*parts):
    return hashlib.sha3_256(b"".join(parts)).digest()


def le32(value):
    return struct.pack("<I", value)


def le64(value):
    return struct.pack("<Q", value)


def ascii_bytes(text):
    return text.encode("ascii")


# --- tiles ----------------------------------------------------------------------------------------

DX = [0, 1, 0, -1]
DY = [-1, 0, 1, 0]
N, E, S, W = 0, 1, 2, 3
WALL, TERM, STRAIGHT, BEND, TEE, CROSS = 0, 1, 2, 3, 4, 5
PERIOD = {WALL: 1, TERM: 1, STRAIGHT: 2, BEND: 4, TEE: 4, CROSS: 1}
LEVELS_PER_DAY = 10
MIN_PAR = 3
MAX_ATTEMPTS = 2000


def bit(direction):
    return 1 << direction


def arms(kind, orientation):
    if kind == WALL:
        return 0
    if kind in (TERM, CROSS):
        return 15
    if kind == STRAIGHT:
        return bit(N) | bit(S) if orientation % 2 == 0 else bit(E) | bit(W)
    if kind == BEND:
        o = orientation % 4
        return bit(o) | bit((o + 1) % 4)
    return 15 & ~bit((W + orientation % 4) % 4)


def cheapest_orientation(tile, needed):
    """Quarter turns to the nearest orientation opening every side in `needed`, and that orientation."""
    kind, orientation = tile
    period = PERIOD[kind]
    candidates = [
        ((o + period - orientation) % period, o)
        for o in range(period)
        if arms(kind, o) & needed == needed
    ]
    return min(candidates) if candidates else None


# --- the random stream ----------------------------------------------------------------------------

class Stream:
    """`block(i) = SHA3-256("UltraGrid/stream/v1" || seed || u32le(len(label)) || label || u64le(i))`."""

    def __init__(self, seed, label):
        self.seed = seed
        self.label = label
        self.counter = 0
        self.block = b""
        self.position = 32

    def next_u32(self):
        if self.position + 4 > 32:
            self.block = sha3(
                b"UltraGrid/stream/v1",
                self.seed,
                le32(len(self.label)),
                self.label,
                le64(self.counter),
            )
            self.counter += 1
            self.position = 0
        word = struct.unpack("<I", self.block[self.position:self.position + 4])[0]
        self.position += 4
        return word

    def below(self, n):
        limit = (0xFFFFFFFF // n) * n
        while True:
            word = self.next_u32()
            if word < limit:
                return word % n


# --- puzzles --------------------------------------------------------------------------------------

def connected(cells, width, height, source, target):
    seen = [False] * len(cells)
    stack = [source]
    seen[source] = True
    while stack:
        here = stack.pop()
        if here == target:
            return True
        x, y = here % width, here // width
        for direction in range(4):
            nx, ny = x + DX[direction], y + DY[direction]
            if nx < 0 or ny < 0 or nx >= width or ny >= height:
                continue
            there = ny * width + nx
            if seen[there]:
                continue
            if arms(*cells[here]) & bit(direction) and arms(*cells[there]) & bit((direction + 2) % 4):
                seen[there] = True
                stack.append(there)
    return False


def route(width, height, blocked, weights, source, target):
    count = width * height
    distance = [0xFFFFFFFF] * count
    previous = [None] * count
    done = [False] * count
    distance[source] = 0
    while True:
        best, best_distance = None, 0xFFFFFFFF
        for index in range(count):
            if not done[index] and distance[index] < best_distance:
                best_distance = distance[index]
                best = index
        if best is None:
            break
        done[best] = True
        if best == target:
            break
        x, y = best % width, best // width
        for direction in range(4):
            nx, ny = x + DX[direction], y + DY[direction]
            if nx < 0 or ny < 0 or nx >= width or ny >= height:
                continue
            nxt = ny * width + nx
            if blocked[nxt] or done[nxt]:
                continue
            candidate = best_distance + weights[nxt]
            if candidate < distance[nxt]:
                distance[nxt] = candidate
                previous[nxt] = best
    if distance[target] == 0xFFFFFFFF:
        return None
    path = [target]
    while path[-1] != source:
        path.append(previous[path[-1]])
    path.reverse()
    return path


def direction_between(a, b, width):
    ax, ay, bx, by = a % width, a // width, b % width, b // width
    return next(d for d in range(4) if ax + DX[d] == bx and ay + DY[d] == by)


def side(level):
    return 4 + level // 2


def attempt(stream, level):
    width = height = side(level)
    count = width * height

    source = stream.below(height) * width
    target = stream.below(height) * width + (width - 1)

    blocked = [False] * count
    for _ in range(count // 8):
        cell = stream.below(count)
        if cell != source and cell != target:
            blocked[cell] = True

    weights = [1 + stream.below(4) for _ in range(count)]
    path = route(width, height, blocked, weights, source, target)
    if path is None:
        return None

    cells = [(WALL, 0)] * count
    for cell in range(count):
        if blocked[cell]:
            continue
        roll = stream.below(100)
        kind = STRAIGHT if roll < 25 else BEND if roll < 65 else TEE if roll < 90 else CROSS
        cells[cell] = (kind, stream.below(PERIOD[kind]))
    cells[source] = (TERM, 0)
    cells[target] = (TERM, 0)

    reference = []
    par = 0
    for window in range(1, len(path) - 1):
        before, here, after = path[window - 1], path[window], path[window + 1]
        needed = bit(direction_between(here, before, width)) | bit(direction_between(here, after, width))
        opposite_arms = needed in (bit(N) | bit(S), bit(E) | bit(W))
        roll = stream.below(100)
        if opposite_arms:
            kind = STRAIGHT if roll < 60 else CROSS if roll < 75 else TEE
        else:
            kind = BEND if roll < 65 else TEE
        period = PERIOD[kind]
        valid = [o for o in range(period) if arms(kind, o) & needed == needed]
        planted = valid[stream.below(len(valid))]
        scramble = stream.below(period)
        tile = (kind, (planted + scramble) % period)
        cells[here] = tile
        found = cheapest_orientation(tile, needed)
        if found is not None and found[0] > 0:
            reference.append((here, found[0]))
            par += found[0]

    if par < MIN_PAR or connected(cells, width, height, source, target):
        return None
    return {
        "width": width,
        "height": height,
        "cells": cells,
        "source": source,
        "target": target,
        "par": par,
        "reference": reference,
        "level": level,
    }


def generate(seed, level):
    """The puzzle for `level` from `seed`, with the turn list that is known to solve it."""
    stream = Stream(seed, b"puzzle/" + bytes([level]))
    for _ in range(MAX_ATTEMPTS):
        generated = attempt(stream, level)
        if generated is not None:
            return generated
    raise SystemExit(f"no acceptable puzzle for level {level} after {MAX_ATTEMPTS} attempts")


def canonical_bytes(puzzle):
    """`version, level, width, height, source u16le, target u16le, par u16le`, then `kind << 3 | orientation`."""
    out = bytes([1, puzzle["level"], puzzle["width"], puzzle["height"]])
    out += struct.pack("<HHH", puzzle["source"], puzzle["target"], puzzle["par"])
    out += bytes((kind << 3) | orientation for kind, orientation in puzzle["cells"])
    return out


def puzzle_id(puzzle):
    return sha3(b"UltraGrid/puzzle-id/v1", canonical_bytes(puzzle))


def move_limit(puzzle):
    par = puzzle["par"]
    return par + max(2, par // 4)


def verify(puzzle, answer):
    """Replay `answer` on the puzzle's starting grid. Returns (verdict, moves) with verdict in win/loss/refused."""
    if len(answer) > len(puzzle["cells"]):
        return "refused", 0
    cells = list(puzzle["cells"])
    touched = [False] * len(cells)
    moves = 0
    for cell, turns in answer:
        if cell < 0 or cell >= len(cells):
            return "refused", 0
        kind = cells[cell][0]
        if PERIOD[kind] == 1:
            return "refused", 0
        if turns == 0 or turns >= PERIOD[kind]:
            return "refused", 0
        if touched[cell]:
            return "refused", 0
        touched[cell] = True
        for _ in range(turns):
            cells[cell] = (kind, (cells[cell][1] + 1) % PERIOD[kind])
        moves += turns
    if connected(cells, puzzle["width"], puzzle["height"], puzzle["source"], puzzle["target"]):
        return ("win" if moves <= move_limit(puzzle) else "loss"), moves
    return "loss", moves


# --- the daily set --------------------------------------------------------------------------------

def valid_date(date):
    return (
        len(date) == 10
        and date[4] == "-"
        and date[7] == "-"
        and all(i in (4, 7) or c.isdigit() for i, c in enumerate(date))
    )


def daily_seed_v1(chain_id, date, previous_root):
    if not valid_date(date):
        return None
    return sha3(b"UltraGrid/day-seed/v1", le32(chain_id), ascii_bytes(date), previous_root)


def daily_seed_v2(chain_id, date, previous_root, player):
    """`SHA3-256("UltraGrid/day-seed/v2" || u32le(chain_id) || date || previous_root || player)`."""
    if not valid_date(date):
        return None
    if len(previous_root) != 32 or len(player) != 32:
        return None
    return sha3(b"UltraGrid/day-seed/v2", le32(chain_id), ascii_bytes(date), previous_root, player)


def daily_set(seed):
    return [generate(seed, level) for level in range(LEVELS_PER_DAY)]


def set_commitment(puzzles):
    return sha3(b"UltraGrid/set/v1", le32(len(puzzles)), b"".join(puzzle_id(p) for p in puzzles))


def aggregate(boards):
    """Sorted ascending by the raw 32-byte address, so arrival order cannot change the result."""
    ordered = sorted(boards, key=lambda pair: pair[0])
    body = b"".join(address + commitment for address, commitment in ordered)
    return sha3(b"UltraGrid/set-aggregate/v2", le32(len(ordered)), body)


def day_root_v1(date, commitment, results_root):
    return sha3(b"UltraGrid/day-root/v1", ascii_bytes(date), commitment, results_root)


def day_root_v2(date, aggregate_root, results_root):
    return sha3(b"UltraGrid/day-root/v2", ascii_bytes(date), aggregate_root, results_root)


def grid_results_root(results):
    """`address(32) || level(1) || moves(u16le) || puzzle_id(32)`, sorted by (address, level)."""
    ordered = sorted(results, key=lambda r: (r[0], r[1]))
    body = b"".join(a + bytes([l]) + struct.pack("<H", m) + i for a, l, m, i in ordered)
    return sha3(b"UltraGrid/results/v1", le32(len(ordered)), body)


# --- the adapter module ---------------------------------------------------------------------------

ABI_VERSION = 1
PAYLOAD_VERSION = 2
GAME_GRID = 1
HEADER_BYTES = 44

OUTCOME_INVALID, OUTCOME_WIN, OUTCOME_LOSS = 0, 1, 2


def date_of_day(day):
    return (datetime.date(1970, 1, 1) + datetime.timedelta(days=day)).isoformat()


def day_of_date(date):
    return (datetime.date.fromisoformat(date) - datetime.date(1970, 1, 1)).days


def result_digest(seed, level, count, player, answer):
    out = [b"UltraGrid/result/v1", seed, bytes([level]), le32(count), player]
    for cell, turns in answer:
        out.append(struct.pack("<H", cell))
        out.append(bytes([turns]))
    return sha3(*out)


def refused_digest(frame):
    return sha3(b"UltraGrid/refused/v1", frame)


def verdict(frame):
    """The 38 bytes the module writes: `abi(1) || outcome(1) || score u32le || digest(32)`."""
    prefix = 1 + 32 + 4
    if len(frame) < prefix or frame[0] != ABI_VERSION:
        return bytes([ABI_VERSION, OUTCOME_INVALID]) + le32(0) + refused_digest(frame)
    player = frame[1:33]
    declared = struct.unpack("<I", frame[33:37])[0]
    payload = frame[prefix:]
    if declared != len(payload):
        return bytes([ABI_VERSION, OUTCOME_INVALID]) + le32(0) + refused_digest(frame)

    if len(payload) < HEADER_BYTES or payload[0] != PAYLOAD_VERSION or payload[1] != GAME_GRID:
        return bytes([ABI_VERSION, OUTCOME_INVALID]) + le32(0) + refused_digest(frame)
    chain_id = struct.unpack("<I", payload[2:6])[0]
    day = struct.unpack("<I", payload[6:10])[0]
    previous_root = payload[10:42]
    level = payload[42]
    count = payload[43]
    if level >= LEVELS_PER_DAY or len(payload) != HEADER_BYTES + count * 3:
        return bytes([ABI_VERSION, OUTCOME_INVALID]) + le32(0) + refused_digest(frame)

    answer = [
        (struct.unpack("<H", payload[HEADER_BYTES + 3 * i:HEADER_BYTES + 3 * i + 2])[0], payload[HEADER_BYTES + 3 * i + 2])
        for i in range(count)
    ]
    date = date_of_day(day)
    seed = daily_seed_v2(chain_id, date, previous_root, player)
    if seed is None:
        return bytes([ABI_VERSION, OUTCOME_INVALID]) + le32(0) + refused_digest(frame)
    puzzle = generate(seed, level)
    digest = result_digest(seed, level, count, player, answer)
    outcome, moves = verify(puzzle, answer)
    if outcome == "refused":
        return bytes([ABI_VERSION, OUTCOME_INVALID]) + le32(0) + digest
    score = OUTCOME_WIN if outcome == "win" else OUTCOME_LOSS
    return bytes([ABI_VERSION, score]) + le32(moves) + digest


def payload_v2(chain_id, date, previous_root, level, answer):
    out = bytes([PAYLOAD_VERSION, GAME_GRID]) + le32(chain_id) + le32(day_of_date(date)) + previous_root
    out += bytes([level, len(answer)])
    for cell, turns in answer:
        out += struct.pack("<H", cell) + bytes([turns])
    return out


def frame_for(player, payload):
    return bytes([ABI_VERSION]) + player + le32(len(payload)) + payload


# --- the signed verifier submission ---------------------------------------------------------------
#
# `src/games/verifier.rs` documents this encoding field by field. Reproduced here from that comment, in
# that order, so the two digests an owner signs are not taken from a failing assertion's output.

def vectors_hash(vectors):
    out = [b"UltraNet/verifier-vectors/v1"]
    for vector in sorted(vectors, key=lambda v: v["name"]):
        out += [
            le32(len(ascii_bytes(vector["name"]))),
            ascii_bytes(vector["name"]),
            sha3(bytes.fromhex(vector["input"])),
            sha3(bytes.fromhex(vector["output"])),
        ]
    return sha3(*out)


def submit_digest(fields):
    out = [b"UltraNet/verifier-admin/v1"]

    def text(value):
        out.append(le32(len(ascii_bytes(value))))
        out.append(ascii_bytes(value))

    text(fields["action"])
    text(fields["game_id"])
    out.append(le32(fields["chain_id"]))
    out.append(le32(fields["version"]))
    out.append(bytes.fromhex(fields["module_hash"]))
    out.append(le32(fields["abi_version"]))
    text(fields["class"])
    text(fields["input_schema"])
    text(fields["output_schema"])
    out.append(le64(fields["fuel"]))
    out.append(le32(fields["memory_pages"]))
    out.append(le32(fields["max_input_bytes"]))
    out.append(le64(fields["max_run_ms"]))
    out.append(bytes.fromhex(fields["vectors_hash"]))
    text(fields["nonce"])
    out.append(le64(fields["timestamp"]))
    return sha3(*out)


# --- pinned values --------------------------------------------------------------------------------
#
# The v1 pins are the contract the old engine already published: if these drift, the port is wrong.
# The v2 pins were produced by this file, independently of Rust, and are what the Rust tests compare to.

V1_SEED = bytes([0x42]) * 32
V1_GOLDEN = [
    ("f65ba372918e9d85", 9), ("6c668928d256eaae", 9), ("2ca87b8575c4ed80", 8), ("bf734a2072d011e2", 5),
    ("90d5841a4936de7b", 5), ("ecc8f7553ed68e99", 5), ("8f60a599beb109a1", 8), ("fe1591381a86dd19", 5),
    ("0078468086630f4f", 3), ("f0dea9b16887eae6", 10),
]
V1_COMMITMENT = "3a8539a3bf36d06a85483a40d288b174e111ca42e74012e1081da54e0a91027c"
V1_STREAM_WORDS = [1190497459, 3033664823, 940410908, 2627798237]

# The v2 fixture: one chain, one day, four addresses. `A` is the address the vectors are published for.
V2_CHAIN = 1
V2_DATE = "2026-11-16"
V2_ROOT = bytes([0x22]) * 32
V2_PLAYERS = {
    "A": bytes.fromhex("7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"),
    "B": bytes.fromhex("3b8ef38ada262f3290bbab6a89b9ae436921f13a8900493af925dde29487ee3c"),
    "C": bytes.fromhex("1111111111111111111111111111111111111111111111111111111111111111"),
    "D": bytes.fromhex("2222222222222222222222222222222222222222222222222222222222222222"),
}

V2_SEED_A = "2a32b3d19d00759b0bccb2926bc2a29ee2a2d5227216885a23831a49a1651e3b"
V2_COMMITMENT_A = "023e068ffb9099f45b39c198deeb49b9c428c7a4416bb19817d18d6b71545be5"
V2_COMMITMENT_B = "afdeed53e5f9b4ecbb88b56c952d0b779d4272f90f9fe03eaae25f8412640411"
V2_AGGREGATE = "9ea41af914ae7294465f98f996366c88cb46b37f4961bc6b874097f0ed682ce5"
V2_AGGREGATE_EMPTY = "fe5c5093d497b7e9c9f8beac3a58b4744b05bd32ebddb80999d749dfa4015c95"
V2_DAY_ROOT = "95175287f5e13639521213ff72a887a1f6d2bd5a1cfe2404776ea2697a4ae7b5"
V2_DAY_ROOT_V1 = "42e4c9f26819e331cc7ba1e75bbe36dc5e2064c325dde0ffd1a04ab792dce95e"
V2_RESULTS_ROOT = "354b5eaa238a39f300644e263d581cce9240224c2dab9a52f470b22d5446983c"
V2_VECTORS_HASH = "b3a9fd2557e4ce51a1c532b2bae8e7470bcb4804652d6849954572c2a9eb4c5b"

# The 38-byte verdicts the module owes for the four published inputs, in name order.
V2_VECTOR_OUTPUTS = [
    "0100000000000ef634ca3d8055f09d03992a71a3a374a28e55da72b16edb05921fe05c11c5ad",
    "010200000000e7825b8f5d47da9bb2255189a6ed1218c56fe7e314320745f84698b99df2aa47",
    "0100000000008e6cb13127acc48ea98d372010692351e3b94fdf5bb10d381b8de0f2310709b7",
    "0101030000006af7d28319cf3179c1694840bca2727fcf315724769d66acfc92f3ef6c927fae",
]


def v2_fixture():
    """Every v2 value the tests pin, computed from the rules alone."""
    seeds = {name: daily_seed_v2(V2_CHAIN, V2_DATE, V2_ROOT, player) for name, player in V2_PLAYERS.items()}
    commitments = {name: set_commitment(daily_set(seed)) for name, seed in seeds.items()}
    boards = [(V2_PLAYERS[name], commitments[name]) for name in V2_PLAYERS]
    results = grid_results_root(
        [(V2_PLAYERS["A"], 0, 5, bytes([1]) * 32), (V2_PLAYERS["B"], 3, 9, bytes([2]) * 32)]
    )
    return {
        "seeds": seeds,
        "commitments": commitments,
        "aggregate": aggregate(boards),
        "aggregate_reversed": aggregate(list(reversed(boards))),
        "aggregate_empty": aggregate([]),
        "day_root": day_root_v2(V2_DATE, aggregate(boards), results),
        "day_root_v1": day_root_v1(V2_DATE, commitments["A"], results),
        "results_root": results,
    }


def canonical_vectors():
    """The four published test vectors, for the player `A`'s own board."""
    player = V2_PLAYERS["A"]
    seed = daily_seed_v2(V2_CHAIN, V2_DATE, V2_ROOT, player)
    puzzle = generate(seed, 0)

    empty_payload = payload_v2(V2_CHAIN, V2_DATE, V2_ROOT, 0, [])
    reference_payload = payload_v2(V2_CHAIN, V2_DATE, V2_ROOT, 0, puzzle["reference"])
    out_of_range = payload_v2(V2_CHAIN, V2_DATE, V2_ROOT, 0, [])
    out_of_range = out_of_range[:42] + bytes([10]) + out_of_range[43:]

    # The v1 payload is the historical encoding for the same day, refused by a v2 module.
    old_seed = daily_seed_v1(V2_CHAIN, V2_DATE, V2_ROOT)
    v1_payload = bytes([1, GAME_GRID]) + le32(V2_CHAIN) + le32(day_of_date(V2_DATE)) + V2_ROOT + bytes([0, 0])

    wanted = [
        ("the-grid-v1-payload-is-refused", v1_payload),
        ("the-grid-v2-empty-answer-is-a-loss", empty_payload),
        ("the-grid-v2-level-out-of-range-is-refused", out_of_range),
        ("the-grid-v2-reference-answer-is-a-win", reference_payload),
    ]
    vectors = []
    for name, payload in wanted:
        frame = frame_for(player, payload)
        vectors.append({
            "name": name,
            "input": frame.hex(),
            "output": verdict(frame).hex(),
        })
    return vectors, out_of_range, old_seed


def pinned_report():
    fixture = v2_fixture()
    vectors, _, _ = canonical_vectors()
    return {
        "date": V2_DATE,
        "root": V2_ROOT.hex(),
        "seed_a": fixture["seeds"]["A"].hex(),
        "seed_b": fixture["seeds"]["B"].hex(),
        "commitment_a": fixture["commitments"]["A"].hex(),
        "commitment_b": fixture["commitments"]["B"].hex(),
        "aggregate": fixture["aggregate"].hex(),
        "aggregate_reversed": fixture["aggregate_reversed"].hex(),
        "aggregate_empty": fixture["aggregate_empty"].hex(),
        "day_root": fixture["day_root"].hex(),
        "day_root_v1": fixture["day_root_v1"].hex(),
        "results_root": fixture["results_root"].hex(),
        "vectors_hash": vectors_hash(vectors).hex(),
        "vectors": vectors,
    }


def check():
    """Every pinned value, recomputed here and compared with what the tests hold."""
    puzzles = daily_set(V1_SEED)
    ids = [puzzle_id(p) for p in puzzles]
    out = [(i[:8].hex(), p["par"]) for i, p in zip(ids, puzzles)]
    stream = Stream(V1_SEED, b"puzzle/\x00")
    assert [stream.next_u32() for _ in range(4)] == V1_STREAM_WORDS, "stream words drifted"
    assert out == V1_GOLDEN, "v1 puzzle ids or pars drifted"
    assert set_commitment(puzzles) == bytes.fromhex(V1_COMMITMENT), "v1 set commitment drifted"

    report = pinned_report()
    assert report["aggregate"] == report["aggregate_reversed"], "aggregate depends on arrival order"
    assert report["aggregate"] != report["aggregate_empty"], "an empty day is not this day"
    assert report["seed_a"] != report["seed_b"], "two players share a seed"
    assert report["commitment_a"] != report["commitment_b"], "two players share a board"
    assert report["day_root"] != report["day_root_v1"], "v1 and v2 day roots collided"

    expected = {name: value for name, value in V2_PINS.items()}
    for key, value in expected.items():
        assert report[key] == value, f"{key} drifted: {report[key]} != {value}"

    outcomes = [bytes.fromhex(v["output"])[1] for v in report["vectors"]]
    assert outcomes == [0, 2, 0, 1], f"vector outcomes drifted: {outcomes}"
    produced = [v["output"] for v in report["vectors"]]
    assert produced == V2_VECTOR_OUTPUTS, f"the published verdicts drifted: {produced}"
    if V2_VECTORS_HASH is not None:
        assert report["vectors_hash"] == V2_VECTORS_HASH, "vector commitment drifted"
    print("ok: v1 stream, ids, pars and commitment; v2 seeds, boards, aggregate, roots and four vectors")


V2_PINS = {
    "seed_a": V2_SEED_A,
    "seed_b": "8ae70418b0de71240ef48412f725b1868f8c78fa458af18a661606ae48de3aca",
    "commitment_a": V2_COMMITMENT_A,
    "commitment_b": V2_COMMITMENT_B,
    "aggregate": V2_AGGREGATE,
    "aggregate_empty": V2_AGGREGATE_EMPTY,
    "day_root": V2_DAY_ROOT,
    "day_root_v1": V2_DAY_ROOT_V1,
    "results_root": V2_RESULTS_ROOT,
}


def main():
    args = sys.argv[1:]
    if "--check" in args:
        check()
        return
    if "--emit" in args:
        print(json.dumps(pinned_report(), indent=2))
        return
    if "--vectors" in args:
        vectors, _, _ = canonical_vectors()
        print(json.dumps({"vectors": vectors, "vectors_hash": vectors_hash(vectors).hex()}, indent=2))
        return
    if "--digests" in args:
        module = args[args.index("--module") + 1]
        vectors, _, _ = canonical_vectors()
        commitment = vectors_hash(vectors)
        fields = {
            "action": "submit",
            "game_id": "7a358592d71c98b2d4682f4fda79ebbe",
            "chain_id": 1,
            "version": 1,
            "module_hash": module,
            "abi_version": 1,
            "class": "replay",
            "input_schema": "result/v1",
            "output_schema": "judgement/v1",
            "fuel": 5_000_000,
            "memory_pages": 16,
            "max_input_bytes": 4096,
            "max_run_ms": 100,
            "vectors_hash": commitment.hex(),
            "nonce": "46252d982e3c45ba88f7b8ec51c72b00",
        }
        print(json.dumps({
            "module_hash": module,
            "vectors_hash": commitment.hex(),
            "digest_1795962336": submit_digest({**fields, "timestamp": 1_795_962_336}).hex(),
            "digest_1795966633": submit_digest({**fields, "timestamp": 1_795_966_633}).hex(),
        }, indent=2))
        return
    # Default: the ten ids, pars and the v1 commitment, exactly as before.
    puzzles = daily_set(V1_SEED)
    print([(puzzle_id(p)[:8].hex(), p["par"]) for p in puzzles])
    print(set_commitment(puzzles).hex())


if __name__ == "__main__":
    main()
