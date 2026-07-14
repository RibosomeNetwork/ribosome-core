#!/usr/bin/env bash
# Run the workspace test suite.
set -euo pipefail
cd "$(dirname "$0")/.."
exec cargo test --workspace --exclude ribo-node "$@"
