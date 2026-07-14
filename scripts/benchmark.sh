#!/usr/bin/env bash
# Run `ribo-node benchmark pallet` for every RIBO pallet and regenerate weights.rs files.
#
# Usage:
#   ./scripts/benchmark.sh
#
# Requirements:
#   - Built `target/release/ribo-node` with `--features runtime-benchmarks`
#   - `cargo build --release --features runtime-benchmarks -p ribo-node`

set -euo pipefail
cd "$(dirname "$0")/.."

BIN=${BIN:-target/release/ribo-node}
CHAIN=${CHAIN:-dev}
STEPS=${STEPS:-20}
REPEAT=${REPEAT:-50}

if [ ! -x "$BIN" ]; then
    echo ">>> $BIN not found. Building with --features runtime-benchmarks..."
    cargo build --release --features runtime-benchmarks -p ribo-node
fi

echo ">>> Benchmarking pallet-ribo..."
"$BIN" benchmark pallet \
    --chain "$CHAIN" \
    --pallet pallet_ribo \
    --extrinsic '*' \
    --steps "$STEPS" \
    --repeat "$REPEAT" \
    --output pallets/ribo/src/weights.rs \
    --template pallets/ribo/weight-template.hbs

# pallet-vdf-floor and pallet-ribo-pow don't have benchmarking scaffolding yet.
# Add them when they grow non-trivial extrinsics.

# To benchmark the standard pallets (balances, timestamp, etc.) — useful for
# accurate fee calculations:
if [ "${BENCH_STANDARD:-0}" = "1" ]; then
    echo ">>> Benchmarking pallet-balances..."
    "$BIN" benchmark pallet \
        --chain "$CHAIN" \
        --pallet pallet_balances \
        --extrinsic '*' \
        --steps "$STEPS" \
        --repeat "$REPEAT" \
        --output /tmp/balances-weights.rs

    echo ">>> Benchmarking pallet-timestamp..."
    "$BIN" benchmark pallet \
        --chain "$CHAIN" \
        --pallet pallet_timestamp \
        --extrinsic '*' \
        --steps "$STEPS" \
        --repeat "$REPEAT" \
        --output /tmp/timestamp-weights.rs
fi

echo ">>> Done. weights.rs regenerated."
