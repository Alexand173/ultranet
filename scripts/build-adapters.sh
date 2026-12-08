#!/usr/bin/env bash
#
# build-adapters.sh — rebuild the adapter modules in adapters/, from source.
#
# Two modules are built here. `grid-verifier` is UltraGrid's replay judge and its bytes are what the
# Games service installs; `chess-referee` is Ultra Chess's referee, and its bytes are the verifier the
# registry must approve before a chess result counts as verified. They share one build recipe on
# purpose — same target, same flags, same path normalisation — so there is one answer to "how is an
# adapter built", and a module that differs
# in bytes differs because of its source and nothing else.
#
# The service validates a module against a narrow instruction set before it runs it and refuses
# anything outside it (src/games/adapter.rs). The wasm feature flags that satisfy that validator are
# pinned in each crate's .cargo/config.toml, not in this script, so the answer to "how is the module
# built" lives beside the module.
#
# Both modules land in src/games/adapters/<name>.wasm. For the grid module those bytes are what the
# service installs, and their SHA3-256 is pinned by a test in src/games/tests.rs — so this script
# prints the hash the pin must carry; it does not edit that pin for you. The chess module is pinned by
# no test and installed by no deployment: it is built so it can be executed and shown to refuse.
#
# Usage
#   ./scripts/build-adapters.sh            # build and copy both modules
#   ./scripts/build-adapters.sh --verify   # ... then prove the service accepts them (slow: builds the node)
#
# Requirements: the pinned toolchain (rust-toolchain.toml) and the wasm32 target:
#   rustup target add wasm32-unknown-unknown

set -Eeuo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD

VERIFY=0
for arg in "$@"; do
    case "$arg" in
        --verify) VERIFY=1 ;;
        *) echo "unknown argument: $arg" >&2; exit 2 ;;
    esac
done

say() { printf '%s\n' "$*"; }
step() { printf '\n── %s\n' "$*"; }

TARGET=wasm32-unknown-unknown
OUT=$ROOT/src/games/adapters

# ── the modules ─────────────────────────────────────────────────────────────────────────────────
#
# Which modules to rebuild. A change to one adapter should not have to rebuild the other, and
# rebuilding UltraGrid's module to work on Chess's would put its pinned bytes at risk for no reason:
#   ./scripts/build-adapters.sh                          # every module
#   ADAPTERS=chess-referee ./scripts/build-adapters.sh    # one of them
SELECTED=${ADAPTERS:-"grid-verifier chess-referee"}
want() {
    for candidate in $SELECTED; do
        if [ "$candidate" = "$1" ]; then
            return 0
        fi
    done
    return 1
}

rustup target list --installed 2>/dev/null | grep -qx "$TARGET" \
    || { echo "the $TARGET target is not installed for this toolchain; run: rustup target add $TARGET" >&2; exit 1; }

# ── path normalisation ──────────────────────────────────────────────────────────────────────────
#
# A panic location embeds the absolute path of the file it came from, and three such strings in the
# grid module come from crates.io sources under $CARGO_HOME. Without remapping, the same source built
# by two people produces two different modules — which is exactly what `Adapter reproducibility` caught
# on 2026-11-26: 49de66d6… built here, 4436023d… built on the runner, from identical source.
#
# Each builder's own paths are mapped to fixed synthetic ones, so the bytes stop depending on where
# the build happened. Nothing here names a user or a directory: CARGO_HOME and the workspace root are
# discovered on the machine doing the building, and the destinations are constants.
#
# Order matters, and not in the obvious direction: rustc applies the **last** matching prefix, which
# was established by building both orders and reading the strings out of the module (2026-11-26). So
# the broad cargo-home mapping goes first as the catch-all, and the per-registry mapping last, so a
# crate source is reported as /cargo/registry/src/<crate>/… with Cargo's index directory name
# (index.crates.io-<hash>) gone — that name is a Cargo internal and is not something to depend on.
CANONICAL_CARGO_HOME=/cargo
CANONICAL_REGISTRY_SRC=/cargo/registry/src
CANONICAL_WORKSPACE=/workspace
CARGO_HOME_DIR=${CARGO_HOME:-$HOME/.cargo}

# Populate the registry before discovering anything. The per-registry mapping below can only be read
# off the disk once the sources are unpacked, and a fresh CI runner starts with an empty cargo home —
# so without this the mapping set would depend on whether the machine had built before, and the same
# source would produce different bytes on a cold runner than on a warm workstation. Fetching first
# makes the mapping set identical on both; it also fails early, and honestly, if a lockfile cannot be
# satisfied.
step "fetching adapter sources"
for name in $SELECTED; do
    [ -d "$ROOT/adapters/$name" ] || { echo "no such adapter: adapters/$name" >&2; exit 1; }
    if [ -f "$ROOT/adapters/$name/Cargo.lock" ]; then
        ( cd "$ROOT/adapters/$name" && cargo fetch --locked --target "$TARGET" )
    else
        # A new adapter has no lockfile yet. The fetch writes one; the build below then holds it with --locked.
        ( cd "$ROOT/adapters/$name" && cargo fetch --target "$TARGET" )
    fi
done

# A cargo home or checkout that is reached through a symlink has two spellings, and rustc records
# whichever one it was given. Both are mapped, so a symlinked cache directory (common on CI images,
# Nix, and anywhere CARGO_HOME is a link) cannot smuggle the real path into the module.
CARGO_HOME_REAL=$(cd "$CARGO_HOME_DIR" 2>/dev/null && pwd -P) || CARGO_HOME_REAL=$CARGO_HOME_DIR
ROOT_REAL=$(cd "$ROOT" && pwd -P)

# Written as `if` rather than `[ … ] && …` on purpose: under `set -e` those read as an error one day
# away, and this script must not depend on the subtle rule about which command in an && list is
# allowed to fail.
BUILDER_PREFIXES=()
if [ "$CARGO_HOME_REAL" != "$CARGO_HOME_DIR" ]; then
    BUILDER_PREFIXES+=("$CARGO_HOME_REAL")
fi
BUILDER_PREFIXES+=("$CARGO_HOME_DIR")
if [ "$ROOT_REAL" != "$ROOT" ]; then
    BUILDER_PREFIXES+=("$ROOT_REAL")
fi
BUILDER_PREFIXES+=("$ROOT")

REMAP_PAIRS=()
for prefix in "${BUILDER_PREFIXES[@]}"; do
    case "$prefix" in
        "$ROOT"|"$ROOT_REAL") REMAP_PAIRS+=("$prefix=$CANONICAL_WORKSPACE") ;;
        *) REMAP_PAIRS+=("$prefix=$CANONICAL_CARGO_HOME") ;;
    esac
done
# Both spellings of the cargo home may hold a registry, and a glob that matches nothing must simply
# contribute nothing.
for index in "$CARGO_HOME_DIR"/registry/src/*/ "$CARGO_HOME_REAL"/registry/src/*/; do
    if [ -d "$index" ]; then
        REMAP_PAIRS+=("${index%/}=$CANONICAL_REGISTRY_SRC")
    fi
done

step "path normalisation"
printf '%s\n' "${REMAP_PAIRS[@]}" | sed 's/^/  /'

# `RUSTFLAGS` would replace the target's flags rather than add to them, which would drop the features
# and link arguments in each crate's .cargo/config.toml. A wrapper passes them alongside.
RUSTC_WRAPPER=$ROOT/scripts/rustc-remap-paths.sh
[ -x "$RUSTC_WRAPPER" ] || { echo "the rustc wrapper is missing or not executable: $RUSTC_WRAPPER" >&2; exit 1; }
ADAPTER_REMAP_PAIRS=$(printf '%s\n' "${REMAP_PAIRS[@]}")
export RUSTC_WRAPPER ADAPTER_REMAP_PAIRS

# ── building one module ─────────────────────────────────────────────────────────────────────────
#
# Every failure — a compile error, a missing artifact, a leaked builder path — stops the script, so a
# half-built set can never be copied into the repository as if it were complete.
build_adapter() {
    local name=$1
    local artifact=$2

    step "$name"
    (
        cd "$ROOT/adapters/$name"
        # Cold by construction. Cargo does not invalidate cached units when the rustc wrapper changes,
        # so an incremental build can reuse dependency artifacts compiled *before* the remapping existed
        # and silently produce a different module than a fresh checkout would. That is the same class of
        # bug this script exists to prevent, so the cache is cleared rather than trusted — each crate's
        # units cost a couple of seconds.
        rm -rf target
        cargo build --release --locked --target "$TARGET"
    )
    local built=$ROOT/adapters/$name/target/$TARGET/release/$artifact
    [ -f "$built" ] || { echo "build produced no module at $built" >&2; exit 1; }

    # Checked *before* it is copied into the repository: a build that still carries a builder path must
    # not be able to overwrite the committed module on its way to being refused.
    python3 - "$built" "$OUT/$name.wasm" "${BUILDER_PREFIXES[@]}" <<'PY'
import hashlib
import sys

built, destination = sys.argv[1], sys.argv[2]
builder_prefixes = sys.argv[3:]
data = open(built, "rb").read()
print(f"  module      : {destination}")
print(f"  bytes       : {len(data)}")
print(f"  sha3-256    : {hashlib.sha3_256(data).hexdigest()}")

# A path that leaked into the module is a path that will differ on the next machine to build it, so
# this is checked rather than assumed: a new dependency that panics from somewhere unremapped fails
# the build here instead of failing the reproducibility job days later.
leaked = sorted({prefix for prefix in builder_prefixes if prefix.encode() in data})
if leaked:
    print("  REFUSED     : machine-specific paths survived remapping: " + ", ".join(leaked), file=sys.stderr)
    sys.exit(1)
print("  path check  : no builder paths in the module")
PY

    mkdir -p "$OUT"
    cp "$built" "$OUT/$name.wasm"
    chmod 0644 "$OUT/$name.wasm"
}

if want grid-verifier; then
    build_adapter grid-verifier grid_verifier.wasm
fi
if want chess-referee; then
    build_adapter chess-referee chess_referee.wasm
fi

if [ "$VERIFY" -eq 1 ]; then
    step "the service must accept the modules it ships"
    # The grid row is pinned by hash; the chess row is pinned by behaviour. Both are executed by the
    # production runtime, so this proves the bytes just built are the bytes the host accepts — not that
    # the files on disk are still the ones that were built, which only `git status` can say.
    cargo test --locked -j 1 --lib the_shipped_grid_verifier -- --test-threads=1
    # The chess group includes the canonical vectors, so `--verify` re-runs every one of them against
    # the module that was just built, through the production runner.
    cargo test --locked -j 1 --lib games::adapters -- --test-threads=1
fi

say ""
say "Pin the sha3-256 of src/games/adapters/grid-verifier.wasm in src/games/tests.rs"
say "(the_shipped_grid_verifier_is_a_module_the_runtime_accepts) if it changed — a module whose bytes"
say "changed for an unchanged reason is a bug, not a rebuild. The chess referee has no pin: it is"
say "installed nowhere, so no operator approves its hash and a rebuild is not an identity change."
