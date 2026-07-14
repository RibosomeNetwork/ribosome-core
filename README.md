# RIBO Chain

> **Bounded-Composition Useful Proof-of-Work (BC-UPoW)** — a Substrate blockchain that turns
> consensus work into a public scientific commons of discovered RNA sequences.

RIBO is a reference implementation of the *BC-UPoW* protocol: it secures a ledger with a
sequential-time baseline (VDF + PoW) **and** rewards useful work — multi-state RNA inverse
design — verified succinctly inside a zkVM, with the discovered sequences published on-chain
as a public biological repository.

This crate tree is built on top of the [Polkadot SDK / Substrate][substrate] framework.

[substrate]: https://github.com/paritytech/polkadot-sdk/tree/master/substrate

---

## Why RIBO?

A standard proof-of-work puzzle faces an untenable trilemma: it cannot simultaneously provide
robust consensus guarantees **and** offer substantial value to society through useful
computation, because useful problems have exploitable mathematical regularities that an
attacker can leverage to dramatically reduce puzzle hardness over time.

RIBO sidesteps this trilemma by:

1. **Decoupling** useful work from consensus security. The consensus floor is a sequential-time
   primitive (VDF + hashing PoW) whose hardness is independent of the useful layer.
2. **Bounded discount.** Verified useful work submissions in an epoch discount the *cost* of
   producing a block, but only up to a hard protocol cap `δ_max` (default 15 %).
3. **Strict Data Availability.** zkVM privacy is intentionally bypassed — the cryptographic
   hash of each discovered RNA sequence is exposed as a public input to the proof, and the
   plaintext sequence itself is broadcast and permanently recorded on the ledger.

The result is a ledger whose security improves with time **and** whose block production
directly funds an open-access biological repository.

---

## Repository Layout

```
ribo-chain/
├── Cargo.toml              # Workspace manifest
├── README.md               # This file
├── node/                   # Substrate node binary (CLI, service, chain-spec, RPC)
├── runtime/                # Runtime aggregating all pallets
├── primitives/             # Shared types (Submission, DiscountParams, Beacon, …)
├── pallets/
│   ├── ribo/               # Useful work layer: submissions, beacon, RNA repository, discount
│   ├── ribo-pow/           # Consensus engine glue (VDF floor + PoW + discount integration)
│   └── vdf-floor/          # Sequential-time baseline primitive (VDF evaluation / verification)
├── scripts/                # build / run / test helpers
├── docs/                   # Architecture, security, deployment, contributing
└── chain-spec/             # Genesis JSONs (dev / local / testnet)
```

---

## Protocol Parameters (defaults; see Table 2 of the paper)

| Parameter | Symbol | Default | Purpose |
|---|---|---|---|
| Max discount | `δ_max` | **0 %** at launch (raiseable to 15 %) | 85 %+ of block cost is always pure sequential work |
| Scaling constant | `α` | `0.0015` | Calibrates the discount curve `δ(k) = min(δ_max, α·√k)` |
| Saturation point | `k_sat` | `10_000` | Unique solutions to reach the cap |
| Per-key contribution cap | `1 %` | of epoch count | Prevents a single participant dominating the discount |
| Epoch length | `T` | `2_016` blocks (~1 week @ 5 min blocks) | Difficulty adjustment / beacon rotation window |
| Block time | `τ` | `5 min` | Target block interval |
| VDF difficulty | `D_vdf` | `2^22` sequential steps | Sequential baseline |
| PoW difficulty | `D_pow` | retargets every epoch | Anti-grinding, fast verification |

> **Deployment safety:** The protocol launches with `δ_max = 0`. Useful work can still be
> submitted, verified, and stored on-chain, but the discount to the sequential baseline is
> zero, preserving ledger security. Raising `δ_max` requires a multi-step governance upgrade
> (see `docs/deployment.md`).

---

## Discount Curve

For `k` publicly verified useful-work submissions in an epoch:

```
δ(k) = min(δ_max, α · √k)
```

The effective cost to produce a valid block in epoch `e` is:

```
C_effective(e) = C_h · (1 − δ(k_e))
```

where `C_h` is the honest cost of the sequential baseline (VDF + PoW).

Marginal contribution of the `j`-th submission (incentive per solver):

```
Δδ_j = α · (√j − √(j − 1))
```

Concavity penalises consolidation: a single entity spamming many solutions earns diminishing
marginal rewards, while distributed solvers each earn a larger share.

---

## Build & Run

### Requirements

- Rust **1.78+** (use [rustup](https://rustup.rs))
- `clang`, `cmake`, `pkg-config`, `libssl-dev`, `protobuf-compiler`
- Linux / macOS recommended

### Quick start (dev chain)

```bash
# 1. Install Substrate build prerequisites
make init

# 2. Build the node (release)
make build

# 3. Run a single-node dev chain with instant finality
./target/release/ribo-node --dev

# 4. Interact via polkadot.js
#    Open https://polkadot.js.org/apps and connect to ws://127.0.0.1:9944
```

### Useful commands

```bash
# Run unit tests across the workspace
make test

# Build a chain spec for a local two-node testnet
./target/release/ribo-node build-spec --chain=local > chain-spec/local.json

# Generate raw genesis
./target/release/ribo-node build-spec --chain=chain-spec/local.json --raw > chain-spec/local-raw.json

# Purge dev chain
./target/release/ribo-node purge-chain --dev

# Run benchmarks for pallet-ribo (produces weights.rs)
./target/release/ribo-node benchmark pallet \
    --chain dev --pallet pallet_ribo --extrinsic '*' --steps 20 --repeat 50 \
    --output pallets/ribo/src/weights.rs --template pallets/ribo/weight-template.hbs
```

---

## Pallet Overview

### `pallet-ribo` — Useful Work Layer

Public extrinsics:

| Call | Purpose |
|---|---|
| `submit_solution(submission: RiboSubmission)` | Submit a verified RNA inverse-design solution for the current epoch. Validates zkVM proof, beacon binding, sequence-hash binding, signature, and per-key contribution cap. Records the plaintext sequence on-chain. |
| `rotate_epoch()` (inherent) | Called at the epoch boundary by consensus to rotate the randomness beacon and finalise the discount factor for the next epoch. |

Storage (key items):

- `CurrentEpoch`, `EpochBeacon`
- `EpochSolutionCount(k)`, `SubmitterContribution(epoch, account) → u32`
- `SubmittedSequences(epoch, idx) → RnaSequence` (public scientific commons)
- `DiscountParams { δ_max, α, k_sat, key_contribution_pct }`
- `ProgramId` (hash of canonical RNA verifier binary)

### `pallet-vdf-floor` — Sequential-Time Baseline

Wraps the Wesolowski VDF evaluator/verifier. Exposes:

- `evaluate(seed, difficulty) → proof`
- `verify(seed, proof, difficulty) → bool`

Used by `pallet-ribo-pow` as the sequential-cost floor `Π_floor`.

### `pallet-ribo-pow` — Consensus Glue

Implements `FindAuthor` + `PowAlgorithm` against the RIBO discount curve:

- Block producers must publish a valid VDF proof bound to the previous block hash.
- They must additionally satisfy a retargeting PoW puzzle on the block header.
- The PoW target is *loosened* by `δ(k_e)` for the current epoch — never by more than
  `δ_max`.
- Block reward is split between the sequencer (VDF/PoW miner) and the contributors to the
  epoch's useful work pool, weighted by marginal contribution `Δδ_j`.

---

## Documentation

- [`docs/architecture.md`](docs/architecture.md) — End-to-end architecture and data flow
- [`docs/protocol.md`](docs/protocol.md) — BC-UPoW formalisation, proofs, security arguments
- [`docs/security.md`](docs/security.md) — Threat model, stockpiling / cross-epoch hoarding / Sybil resistance
- [`docs/deployment.md`](docs/deployment.md) — Zero-discount launch, upgrade path, calibration
- [`docs/contributing.md`](docs/contributing.md) — Development workflow
- [`docs/rna-verifier.md`](docs/rna-verifier.md) — Spec for the zkVM RNA verifier program

---

## Status

This is a **research / reference implementation** of the RIBO protocol. It is *not* ready for
production use. In particular:

- The zkVM circuit (RISC-V / SP1 / RISC Zero) integration is mocked behind a pluggable
  `ZkVerifier` trait. See `primitives/src/zkvm.rs`.
- The RNA folding oracle (Zuker-Stiegler + McCaskill DP) is provided as a native reference
  implementation; the on-chain verifier checks a succinct proof *about* it.
- VDF verification is implemented using a class-group Wesolowski scheme stub; replace with a
  audited implementation (e.g. `chia_vdf` / `rusk-vdf`) before any testnet launch.

---

## License

GPL-3.0-only. See [`LICENSE`](LICENSE).

## References

The RIBO whitepaper is the canonical specification for this codebase.

Key cryptographic primitives referenced:

1. Rivest, Shamir, Wagner — *Time-lock puzzles and timed-release crypto* (1996)
2. Boneh, Bonneau, Bünz, Fisch — *Verifiable Delay Functions* (CRYPTO 2018)
3. Pietrzak — *Simple Verifiable Delay Functions* (ITCS 2019)
4. Wesolowski — *Efficient Verifiable Delay Functions* (EUROCRYPT 2019)
5. Zuker & Stiegler — *Optimal computer folding of large RNA sequences* (NAR 1981)
6. McCaskill — *The equilibrium partition function and base pair binding probabilities for RNA*
   (Biopolymers 1990)
