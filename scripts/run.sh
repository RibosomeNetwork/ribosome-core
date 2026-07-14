#!/usr/bin/env bash
# Run a single-node dev chain with instant finality.
set -euo pipefail
cd "$(dirname "$0")/.."
exec cargo run --release -p ribo-node -- --dev --tmp "$@"
