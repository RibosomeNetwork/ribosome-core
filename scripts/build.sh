#!/usr/bin/env bash
# Build the RIBO node in release mode.
set -euo pipefail
cd "$(dirname "$0")/.."
echo ">>> cargo build --release (ribo-node)"
cargo build --release -p ribo-node
echo ">>> Built target/release/ribo-node"
