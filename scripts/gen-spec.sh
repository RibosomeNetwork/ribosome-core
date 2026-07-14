#!/usr/bin/env bash
# Generate chain specs (dev, local, testnet) in both pretty and raw forms.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p chain-spec
BIN=${1:-target/release/ribo-node}

if [ ! -x "$BIN" ]; then
    echo ">>> $BIN not found, building..."
    cargo build --release -p ribo-node
fi

for chain in dev local testnet; do
    echo ">>> Generating chain-spec/$chain.json"
    ./$BIN build-spec --chain=$chain > chain-spec/$chain.json
    echo ">>> Generating chain-spec/$chain-raw.json"
    ./$BIN build-spec --chain=$chain --raw > chain-spec/$chain-raw.json
done
