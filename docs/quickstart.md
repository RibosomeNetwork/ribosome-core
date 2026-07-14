# Quickstart

This guide walks you through building and running the RIBO node in under 5 minutes.

## Prerequisites

- **Rust 1.78+** via [rustup](https://rustup.rs):
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  source $HOME/.cargo/env
  ```
- **System packages** (Linux):
  ```bash
  sudo apt-get update
  sudo apt-get install -y clang cmake pkg-config libssl-dev protobuf-compiler git
  ```
- **WASM target**:
  ```bash
  rustup target add wasm32-unknown-unknown
  ```

## Build

```bash
git clone https://github.com/ribo-chain/ribo
cd ribo
cargo build --release -p ribo-node
```

The binary ends up at `target/release/ribo-node`. The first build takes ~15–30 minutes
on a modern laptop (Substrate is large).

## Run a single-node dev chain

```bash
./target/release/ribo-node --dev --tmp
```

- `--dev`: use the `dev` chain spec (single validator, instant finality).
- `--tmp`: use a temporary data dir (wiped on exit).

You should see log output ending with:

```
🔄 RIBO PoW miner + proposer as authority (consensus=Aura)
🌱 RIBO Development block #1 ready
✨ RIBO Development block #1 imported
```

## Connect via polkadot.js

1. Open [https://polkadot.js.org/apps](https://polkadot.js.org/apps).
2. Click the network selector (top-left) → **Development** → **Local Node**.
3. Click **Switch**.
4. You should see the RIBO Development chain with block #1.

## Submit a useful-work solution

The easiest way to submit a solution is via the **Extrinsics** tab in polkadot.js:

1. Go to **Developer** → **Extrinsics**.
2. Select the `alice` account.
3. Submit the `ribo.submitSolution` extrinsic with a valid `RiboSubmission`.

> **Note:** Building a valid submission requires generating a zkVM proof. In dev mode
> (with `ZkVerifierKind = Mock`), you can use the `mock_proof_for` helper from
> `pallets/ribo/src/benchmarking.rs` to construct a valid mock proof.

## Query the discount curve

Go to **Developer** → **Chain State** → **Ribo**:

- `currentEpoch`: the current epoch index.
- `epochBeacon`: the current beacon value.
- `currentDiscountBps`: the current `δ(k_e)` in basis points.
- `discountParams`: the active discount curve parameters.
- `totalSequences`: the total number of RNA sequences ever stored on-chain.
- `submittedSequences(0)`: the first sequence in the public ledger.

## Run a 2-node local testnet via Docker

```bash
docker-compose -f docker/docker-compose.yml up -d
```

This brings up `ribo-alice` (port 9944) and `ribo-bob` (port 9945). Both run as
validators on the `local` chain spec.

```bash
# Tail Alice's logs.
docker-compose -f docker/docker-compose.yml logs -f alice

# Stop.
docker-compose -f docker/docker-compose.yml down
```

## Switch to manual-seal consensus

By default the node uses Aura for block production (with RIBO sealing verification on
import). To run in pure VDF + PoW mode:

```bash
./target/release/ribo-node --dev --tmp \
    --ribo-consensus=manual-seal \
    --ribo-block-period-ms=6000
```

The `--ribo-block-period-ms` flag controls how often a new block is produced.

## Run the tests

```bash
# All workspace tests.
cargo test --workspace --exclude ribo-node

# Just the RIBO pallet tests.
cargo test -p pallet-ribo

# The RNA verifier tests.
cargo test -p pallet-rna-verifier

# The real-VDF tests (requires the `real-vdf` feature).
cargo test -p ribo-primitives --features real-vdf

# The runtime integration tests.
cargo test -p ribo-runtime
```

## Generate a real RSA modulus

The dev chain ships with a 768-bit RSA modulus (real prime product, but small). To
generate a production-sized 2048-bit modulus:

```bash
# Takes 30-90 seconds.
RIBO_RSA_BITS=1024 python3 scripts/generate_rsa_modulus.py
```

This overwrites `primitives/src/dev_rsa_modulus_hex.txt` with the new modulus. Rebuild
the node to pick up the change.

## Generate chain specs

```bash
./scripts/gen-spec.sh
```

This produces `chain-spec/dev.json`, `chain-spec/local.json`, `chain-spec/testnet.json`
(plus `-raw` variants) using the built `ribo-node` binary.

## Run benchmarks

```bash
# Build with benchmarking enabled.
cargo build --release --features runtime-benchmarks -p ribo-node

# Regenerate weights.rs.
./scripts/benchmark.sh
```

## Next steps

- Read [the architecture doc](architecture.md) for an end-to-end overview.
- Read [the protocol doc](protocol.md) for the BC-UPoW formalisation.
- Read [the SP1 integration guide](sp1-integration.md) for production zkVM setup.
- Read [the consensus integration doc](consensus-integration.md) for the manual-seal
  wiring plan.
- Read [the API doc](api.md) for the full RPC reference.
