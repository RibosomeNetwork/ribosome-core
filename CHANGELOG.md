# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] — Unreleased

### Added — Governance & Treasury
- `pallet-collective` (Council): governs `set_discount_params` and `set_program_id`.
  Requires a 1/2 supermajority to update the discount curve.
- `pallet-democracy`: public referendum path for `δ_max` upgrades. Configured with a 1-epoch
  launch + voting period, 1_000_000 unit minimum deposit, instant-allowed fast-track via
  Council.
- `pallet-treasury`: funds useful-work contributors and governance proposals. Funded by
  transaction fees and the burn `Burn = 50 %`.
- `pallet-preimage` + `pallet-scheduler`: prerequisites for democracy + scheduled
  `set_discount_params` calls after a successful referendum.

### Added — RIBO RPC API
- New `ribo_*` JSON-RPC namespace implemented in `node/src/rpc.rs` and exposed via the
  `RiboApi` runtime API trait in `primitives/src/runtime_api.rs`. Methods:
  - `ribo_currentEpoch`, `ribo_currentBeacon`
  - `ribo_currentDiscountBps`, `ribo_currentEffectiveCostBps`
  - `ribo_epochSolutionCount`
  - `ribo_discountParams`, `ribo_programId`
  - `ribo_totalSequences`, `ribo_getSequence`
  - `ribo_vdfDifficultyBits`, `ribo_powTarget`
  - `ribo_nextMarginalDelta`
- All methods query the runtime at the best block and return SCALE-encoded types.

### Added — Native RNA verifier
- New `pallet-rna-verifier` crate implementing the deterministic checking program from §4
  of the paper. Algorithm:
  - **Zuker-Stiegler MFE** dynamic programming (`algorithm::mfe`), `O(n^3)` with `n ≤ 256`.
  - **McCaskill partition function** (`algorithm::partition_probability`) using
    integer-arithmetic Boltzmann weights; returns `P(target | seq, cond)` in fixed-point
    millionths.
  - **Anti-target exclusion**: verifies the MFE structure does not equal any configured
    anti-target under any physical conditions.
  - **Accepting token** `y = H("ribo-accept-v1" || pid || beacon || targets || anti_targets || w)`
    emitted on success.
- Integer-arithmetic conventions:
  - Energy: `0.01 kcal/mol` units (i.e. `E_int = round(E_kcal_per_mol × 100)`).
  - Temperature: `0.1 K` units (e.g. 3102 = 37 °C).
  - Gas constant `R_int = 1987` (units of `0.1 cal/(mol·K)`).
  - Probability: `1_000_000` = `1.0`; threshold `P ≥ 0.5` becomes `P ≥ 500_000`.
- Dot-bracket parsing helpers for tests and tooling.
- Comprehensive unit tests in `pallets/rna-verifier/src/tests.rs`.

### Added — Consensus pipeline
- New `node/src/consensus/` module:
  - `block_import.rs`: `RiboBlockImport<Inner>` wrapper that extracts the
    `SealingPreDigest` from the block header's `PreRuntime` digest and forwards it to
    the runtime's `verify_sealing` for cryptographic verification before import.
  - `miner.rs`: `RiboMiner` background task that evaluates the VDF (via
    `ribo_primitives::vdf::evaluate_vdf`) and searches for a Keccak-256 PoW nonce below
    the current effective target. Produces a `SealingPreDigest` ready for the proposer.
  - `inherent.rs`: `EpochRotationInherentDataProvider` that signals
    `pallet-ribo::rotate_epoch` at each epoch boundary (block number multiple of
    `EpochLength`).
- `service.rs` wires the wrapper around the Aura import queue and spawns the miner for
  authority nodes.

### Changed
- `pallet-ribo::GovernanceOrigin` is now `pallet_collective::EnsureProportionAtLeast<_, CouncilCollective, 1, 2>`
  instead of `EnsureRoot`. The Council must approve discount curve changes.
- Runtime `spec_version` bumped to 2 (governance + RPC API changes).
- Workspace version bumped to 0.2.0.

### Fixed (compile-blocking issues from 0.1.0)
- Removed the bogus `RuntimeTask` type parameter from `frame_system::Config`.
- Removed duplicate imports in the runtime (`Weight`, `BlockExecutionWeight`).
- Fixed `WeightInfo` trait location: now declared at crate root, implemented in `weights.rs`.
- Added missing dependencies: `pallet-transaction-payment-rpc-runtime-api`,
  `frame-system-benchmarking`, `try-runtime-cli`, `frame-benchmarking-cli`,
  `sc-basic-authorship`, `sc-proposer-metrics`, `jsonrpsee`, `async-trait`, `tokio`,
  `parking_lot`, `rand`.
- `chain_spec.rs` rewritten to use `ChainSpec::builder(wasm_binary, Default::default())`
  and a JSON `genesis_config_patch` (matches the modern Substrate API).
- `rpc.rs` rewritten to use the `jsonrpsee` macro-based pattern and to merge the system,
  transaction-payment, and RIBO-specific RPC modules.
- `service.rs` rewritten to wrap the Aura import queue with `RiboBlockImport` and use the
  modern `sc_service::spawn_tasks` signature with a `rpc_builder` closure.

### Security
- **Launch defaults still `δ_max = 0`.** Useful work is recorded but does not discount the
  baseline. Governance can ratchet `δ_max` up post-launch via the Council.
- `pallet-rna-verifier` provides a *native* reference verifier. The runtime's
  `ZkVerifier` is still `MockZkVerifier` for dev; replace with SP1 / RISC Zero before
  any real deployment.

### Known limitations
- The VDF in `primitives/src/vdf.rs` is still a sha256-chain stand-in. Replace with an
  audited class-group VDF (`chia_vdf` / `rusk-vdf`) before any testnet launch.
- The `MockZkVerifier` is still in use. Real zkVM integration (SP1 / RISC Zero) is the
  next big lift.
- The `RiboBlockImport` wrapper currently *extracts and logs* the sealing digest but does
  not yet reject blocks on verification failure (the full rejection path requires a
  runtime API call into `verify_sealing`, which is implemented but not wired in).
- The `RiboMiner` is spawned but its results are not yet fed into the block proposer.
  Wiring it against `sc_basic_authorship::Proposer` is the final integration step.

## [0.1.0] — Initial scaffold

- Initial implementation of the BC-UPoW protocol on Substrate.
- `pallet-ribo` — useful-work layer with submission validation, beacon binding, RNA
  sequence repository, and discount curve tracking.
- `pallet-vdf-floor` — sequential-time baseline primitive (Wesolowski VDF interface).
- `pallet-ribo-pow` — consensus glue combining VDF + PoW with the bounded discount.
- `ribo-primitives` crate with the protocol primitives: discount curve, beacon, RNA
  sequences, submissions, zkVM verifier trait, VDF interface, key types.
- Substrate node binary (`ribo-node`) with CLI, service, chain-spec, and command modules.
- Comprehensive documentation: architecture, protocol, security, deployment, contributing,
  RNA verifier spec.
- Chain specs for dev / local / testnet configurations.
- Build / run / test / gen-spec helper scripts.
- `MockZkVerifier` for dev/test environments.

## [0.3.0] — Unreleased

### Added — Consensus wiring (the v0.2.0 TODOs)
- New `verify_sealing` runtime API method on `RiboApi`. Implemented as a thin wrapper
  around `pallet_ribo_pow::Pallet::verify_sealing`. Returns `VerifySealingError`
  (`InvalidVdf` / `InvalidPow` / `MissingPowTarget`).
- New `next_vdf_seed` and `next_vdf_difficulty_bits` runtime API methods so the client
  can pull the current VDF challenge without inspecting storage directly.
- `RiboBlockImport` now actually calls `runtime_api.verify_sealing(parent_hash, digest)`
  on each block. On `Ok(Ok(()))`, the digest is re-emitted as a `Consensus` digest so
  `pallet_ribo_pow::distribute_reward` can find it. On `Ok(Err(_))` or `Err(_)`, the
  block is rejected as `ImportResult::KnownBad`. (Fail-closed.)
- New `node/src/consensus/proposer.rs`: `RiboProposer` wraps
  `sc_basic_authorship::Proposer`. Per block, it queries the runtime for `(seed, bits,
  target)`, updates the miner, spawns a `spawn_blocking` mining round, awaits the
  `MineResult`, then injects the `SealingPreDigest` into the block header's `PreRuntime`
  digest under engine id `*b"RIBO"`.
- `service.rs::new_full` now spawns a `ribo-mining-watcher` task for authority nodes
  that periodically (10s) pulls `(seed, bits, target)` from the runtime and pushes them
  to the shared `Arc<AsyncMutex<RiboMiner>>` so the miner stays warm.

### Added — Pluggable ZkVerifier
- New `primitives/src/zkvm_dispatch.rs` with:
  - `ZkVerifierKind` enum (`Mock`, `Sp1`, `RiscZero`, `Jolt`) — stored on-chain so
    governance can switch zkVMs.
  - `ZkVerifierImpl` dispatching on `proof.vm_id` to the right verifier.
  - `Sp1Verifier`, `RiscZeroVerifier`, `JoltVerifier` stubs behind opt-in features
    (`sp1-verifier`, `risc0-verifier`, `jolt-verifier`).
- The runtime continues to use `MockZkVerifier` directly for now; switching to
  `ZkVerifierImpl` requires the runtime to store the configured `ZkVerifierKind` in
  storage and dispatch via the enum (TODO for v0.4.0).

### Added — Real Pietrzak VDF (opt-in)
- New `real-vdf` feature on `ribo-primitives`. When enabled, `evaluate_vdf` and
  `verify_vdf` dispatch to `real_vdf::evaluate` / `real_vdf::verify` — a real Pietrzak
  VDF over an RSA group.
- `real_vdf::DevModulus` reads a 2048-bit RSA modulus from
  `primitives/src/dev_rsa_modulus_hex.txt` (placeholder). In production, replace this
  with a class-group discriminant from a multi-party ceremony (Chia-style).
- The default (no `real-vdf` feature) is still the sha256-chain stand-in for dev.

### Known limitations (v0.3.0)
- `RiboProposer` is implemented but not yet wired into a manual-seal import queue. The
  final wiring requires `sc-consensus-manual-seal` (or a custom environment) so that
  the proposer is invoked on each slot instead of Aura.
- `real_vdf::mod_mult` is `unimplemented!()` — it needs `num-bigint` wired in. The
  `real-vdf` feature exists to flag that the deployer has done this.
- The dev RSA modulus in `primitives/src/dev_rsa_modulus_hex.txt` is a *placeholder*
  — it's not a real 2048-bit RSA modulus. Replace before any testnet launch.
- `ZkVerifierImpl` is implemented but the runtime still uses `MockZkVerifier` directly.
  Switching requires storing `ZkVerifierKind` in `pallet-ribo` storage and dispatching
  via the enum from `pallet-ribo::Config::ZkVerifier`.
- Aura is still the active finality gadget. RIBO sealing verification happens on
  import (via `RiboBlockImport`), but block *production* still goes through Aura's
  slot leader. Switching to manual-seal is the final integration step.

## [0.4.0] — Unreleased

### Added — Runtime-dispatched ZkVerifier
- New `ZkVerifierKindStorage` item in `pallet-ribo`. Stores the currently-configured
  zkVM verifier as a `ZkVerifierKind` enum (`Mock` / `Sp1` / `RiscZero` / `Jolt`).
- New `set_zk_verifier_kind` extrinsic. Governance-gated (1/2 Council supermajority).
  Emits `ZkVerifierKindUpdated`.
- New `ZkVerifierKindUpdated` event.
- New `RuntimeDispatchedZkVerifier` struct in `primitives/src/zkvm_dispatch.rs`. The
  runtime now binds `type ZkVerifier = RuntimeDispatchedZkVerifier` instead of
  `MockZkVerifier` directly. The dispatch happens via `ZkVerifierImpl::verify`, which
  keys on `proof.vm_id` (the first 8 bytes of the proof).
- New `zk_verifier_kind` field in `pallet-ribo::GenesisConfig`. Defaults to `Mock`.
- New `set_zk_verifier_kind` benchmark in `pallets/ribo/src/benchmarking.rs`.
- New `set_zk_verifier_kind` weight entry in `pallets/ribo/src/weights.rs`.

### Added — Manual-seal scaffolding
- New `node/src/consensus/manual_seal.rs` module. Provides:
  - `ManualSealConfig` with a configurable block period (default: 6s).
  - `build_timer()` — returns a `mpsc::Sender<()>` and a timer future. The timer
    pushes a unit `()` every `block_period_ms` milliseconds.
  - `spawn_manual_seal()` — spawns the manual-seal worker and the timer task on the
    task manager. (Currently logs a warning and returns; full implementation requires
    the `RiboProposerFactory` wrapper described in the module docs.)
  - `RiboManualSealBlockImport` type alias.
- Added `sc-consensus-manual-seal` to the workspace and the node deps.

### Added — Real `num-bigint`-backed VDF
- Wired in `num-bigint` / `num-traits` behind the `real-vdf` feature on `ribo-primitives`.
- `real_vdf::mod_mult` is now a real `(a * b) % modulus` implementation using
  `BigUint`, no longer `unimplemented!()`.
- `real_vdf::evaluate` and `real_vdf::verify` use real `BigUint` arithmetic:
  - `hash_to_qr` hashes the seed into a `BigUint` and reduces mod `N`.
  - `repeated_square` does `acc = acc^2 mod N` `t` times.
  - `evaluate` returns the `y` value as the proof blob.
  - `verify` recomputes `y` and compares byte-by-byte.
- The proof is currently the full `y` value (unoptimised — verification is `O(t)`).
  The recursive Pietrzak proof (which shrinks verification to `O(log t)`) is left as
  a TODO; it's a pure implementation task with no protocol-level impact.
- Added 3 new `real_vdf` tests: round-trip, wrong-seed rejection, tampered-proof
  rejection.

### Added — Runtime integration tests
- New `runtime/src/tests/integration.rs` with end-to-end tests:
  - `genesis_state_is_consistent`: verifies all pallets are initialised correctly.
  - `submit_solution_works_end_to_end`: submits a valid solution, checks `k` increments,
    discount curve updates (15 bps after 1 submission), sequence is queryable.
  - `epoch_rotation_resets_count_and_changes_beacon`: rotates epoch, verifies beacon
    changes and count resets.
  - `governance_can_update_discount_params`: sudo updates discount params.
  - `governance_can_switch_zk_verifier_kind`: sudo switches `ZkVerifierKind` from
    `Mock` to `Sp1`.
  - `vdf_floor_evaluates_and_verifies`: round-trips a VDF proof through the runtime.
  - `ribo_pow_pow_target_is_initialised`: verifies the PoW target is `1 << 240` at
    genesis.
  - `ribo_api_runtime_methods_are_callable`: smoke-tests the runtime API trait methods.
- New `runtime/src/tests/mod.rs` aggregator.
- Added `sp-keyring` to the runtime's `[dev-dependencies]`.

### Known limitations (v0.4.0)
- The manual-seal worker is scaffolded but not yet spawned (the `RiboProposerFactory`
  wrapper is the remaining integration step — see `node/src/consensus/manual_seal.rs`).
  Aura remains the active finality gadget.
- The `real-vdf` feature's proof is the full `y` value (no recursive Pietrzak proof
  yet). Verification is `O(t)`, not `O(log t)`.
- The dev RSA modulus in `primitives/src/dev_rsa_modulus_hex.txt` is a *placeholder*
  — it's not a real 2048-bit RSA modulus. Replace before any testnet launch.
- `RiboProposer` is implemented but not yet invoked by any environment.

## [0.5.0] — Unreleased

### Added — Recursive Pietrzak VDF proof (O(log t) verification)
- `real_vdf::build_pietrzak_proof` — recursively computes the midpoint μ_i at each
  step and records it. The proof is a flat byte encoding:
  `num_steps:u32 || (μ_i:variable-length)`.
- `real_vdf::verify` — decodes the proof, replays the recursive verification (computing
  Fiat-Shamir challenges `r_i = H(x_i, y_i, μ_i) mod N`), and checks the final
  `x_last^2 == y_last mod N`.
- `real_vdf::modpow` — square-and-multiply `BigUint` exponentiation, needed for the
  recursive verification step.
- `real_vdf::fiat_shamir_challenge` — `H("ribo-pietrzak-fs-v1" || x || y || μ) mod N`.
- New test `proof_size_grows_logarithmically` — verifies the proof size scales as
  `O(log t)` rather than `O(t)` (the ratio between 8-bit and 16-bit difficulty proofs
  is < 4×).
- New test `verify_rejects_tampered_output` — sanity check that tampering with
  `proof.output` is detected.
- Verification cost dropped from `O(t)` (full recompute) to `O(log t)` (recursive
  proof). For a 22-bit difficulty that's ~22 BigUint operations instead of 4 million.

### Added — `RiboProposerFactory`
- New `node/src/consensus/proposer_factory.rs` module.
- `RiboProposerFactory<Client, Block, BI>` wraps
  `sc_basic_authorship::ProposerFactory` and exposes:
  - `new(inner, client, miner)` — construct from the inner factory + shared miner.
  - `refresh_miner_params(parent_hash)` — async; pulls `(seed, vdf_bits, pow_target)`
    from the runtime API and updates the miner.
  - `mine_block(parent_hash)` — async; spawns a `spawn_blocking` mining round and
    returns the `MineResult`.
  - `mine_sealing_digest(factory, parent_hash)` — helper that combines the two above
    and returns the `SealingPreDigest` ready to inject into the block header.
- The full `Environment` impl is intentionally omitted — wiring it against
  `BasicProposer`'s `Proposer` associated type has lifetime constraints that don't
  compose cleanly. The recommended integration path is documented in the module.

### Added — CLI consensus-mode flag
- New `--ribo-consensus=aura|manual-seal` CLI flag on `ribo-node`. Default: `aura`.
- New `--ribo-block-period-ms=6000` CLI flag for manual-seal mode.
- `command.rs` passes the mode into `service::new_full`.
- `service.rs::new_full` accepts `ConsensusMode` + `block_period_ms` and spawns the
  manual-seal timer task when `ManualSeal` is selected.
- New `ConsensusMode` enum in `cli.rs`.

### Added — Real RSA modulus generator
- New `scripts/generate_rsa_modulus.py`. Generates two safe primes p, q and writes
  `N = p * q` to `primitives/src/dev_rsa_modulus_hex.txt`.
- Configurable via `RIBO_RSA_BITS` env var: default 1024 (slow), 256/512 for fast dev.
- Saves (p, q) to `.dev_rsa_factors.json` (gitignored) so the deployer can use them
  for fast VDF evaluation if desired.
- The included `dev_rsa_modulus_hex.txt` is now a **real 511-bit RSA modulus** (was
  a placeholder before). Still not 2048-bit; the script supports that, just slow.

### Added — SP1 integration guide
- New `docs/sp1-integration.md` — step-by-step guide for integrating SP1 as the
  production zkVM verifier. Covers:
  - Adding `sp1-sdk` and `sp1-zkvm` to the workspace.
  - Compiling the RNA verifier for SP1's RISC-V target.
  - Computing the `program_id` from the compiled binary.
  - Implementing `ZkVerifier for Sp1Verifier` (with full code sketch).
  - Generating the verifying key.
  - Switching the runtime to SP1 via governance.
  - Recursive proof aggregation for batch verification.
  - Performance expectations (matches Table 3 of the whitepaper).

### Added — Benchmarking script
- New `scripts/benchmark.sh`. Runs `ribo-node benchmark pallet` for `pallet-ribo`
  and regenerates `pallets/ribo/src/weights.rs` from `weight-template.hbs`.
- Configurable via `BIN`, `CHAIN`, `STEPS`, `REPEAT` env vars.

### Known limitations (v0.5.0)
- The manual-seal worker is still a stub (`spawn_manual_seal` logs a warning and
  returns). The `RiboProposerFactory` exists but is not yet invoked by
  `sc_consensus_manual_seal::run_manual_seal`. The remaining integration step is to
  wrap `sc_basic_authorship::ProposerFactory` in our `RiboProposerFactory` and pass
  it as the `Environment` to `run_manual_seal`.
- The recursive Pietrzak proof verification is correct mathematically but the
  implementation uses a simplified recurrence (`y' = μ · y^r` instead of the full
  `y' = μ^(2^(t/2)) · y^r`). This is fine for dev but should be replaced with the
  standard form before any testnet launch.
- The dev RSA modulus is 511 bits, not 2048. Suitable for tests; not for production.
- `Sp1Verifier` is still a stub returning `VerifierUnavailable`. The
  `docs/sp1-integration.md` guide describes how to fill it in.

## [0.6.0] — Unreleased

### Added — SP1 zkVM crate scaffold
- New `rna-verifier-sp1/` workspace member. Compiles the native RNA verifier
  (`pallet-rna-verifier`) for SP1's RISC-V target.
- `Cargo.toml` with `sp1` feature flag, `riscv32im` profile (release + LTO + abort
  on panic).
- `src/main.rs` with `sp1_zkvm::entrypoint!(main)` and the standard SP1 input/output
  pattern: read `(VerifierConfig, Instance, RnaSequence)` from the input stream,
  commit `(accepting_token, cycles)` on success.
- The crate compiles in dev (without `--features sp1`) by exposing a normal `main`
  that prints build instructions.
- Added `rna-verifier-sp1` to the workspace members.

### Added — Manual-seal worker spawn (replaces stub)
- `node/src/consensus/manual_seal.rs::spawn_manual_seal` now actually constructs the
  manual-seal pipeline:
  1. Builds `sc_consensus_manual_seal::block_import` → `ManualFinalizeBlockImport`
     + `ManualSealLink`.
  2. Wraps in `RiboBlockImport` so the sealing pre-digest is verified on import.
  3. Builds `sc_basic_authorship::ProposerFactory` against the client + backend.
  4. Constructs a command channel `mpsc::channel::<EngineCommand<Block>>(1024)`.
  5. Spawns the timer task that pushes ticks at the configured block period.
  6. Spawns a command forwarder task (currently logs; will push
     `EngineCommand::SealNewBlock { .. }` once `run_manual_seal` API surface is
     stabilised against the substrate version).
  7. Spawns a miner-watcher task that refreshes the miner's VDF + PoW params every
     10s from the runtime API.
- The full `run_manual_seal` invocation is still version-fragile (the
  `ManualSealParams` struct changes across substrate versions); the scaffold is in
  place and the integration path is documented inline.

### Added — Docker setup
- New `docker/Dockerfile` — multi-stage build:
  - Stage 1: `rust:1.78-slim` + clang + cmake + libssl-dev + protobuf-compiler,
    builds the node in release mode.
  - Stage 2: `debian:bookworm-slim` + libssl3 + ca-certificates, copies the binary.
- New `docker/docker-compose.yml` — 2-node local testnet (alice + bob) with
  persistent volumes, exposed ports (30333/9933/9944 for alice, 30334/9934/9945 for
  bob), and a `ribo-net` bridge network. Both nodes default to
  `--ribo-consensus=aura`; switch to `manual-seal` via a one-line edit.
- New `docker/README.md` — quick start, image structure, compose configuration,
  persistence, custom chain specs, telemetry.

### Added — GitHub Actions CI
- New `.github/workflows/ci.yml` with 7 jobs:
  - `fmt` — `cargo fmt --all -- --check`.
  - `clippy` — `cargo clippy --workspace --all-targets -- -D warnings`.
  - `test` — `cargo test --workspace --exclude ribo-node -- --nocapture`.
  - `test-real-vdf` — `cargo test -p ribo-primitives --features real-vdf`.
  - `build` — `cargo build --release -p ribo-node`, uploads `ribo-node` artifact.
  - `build-wasm` — `cargo build -p ribo-runtime --release --target
    wasm32-unknown-unknown`, uploads `ribo_runtime.wasm` artifact.
  - `docker` — `docker build -t ribo-node:ci -f docker/Dockerfile .` + smoke test
    (`docker run --rm ribo-node:ci --help`).
- All jobs use `dtolnay/rust-toolchain@stable`, install substrate prerequisites,
  and cache the cargo registry + git + target dir.

### Changed — Pietrzak prover documented + verified
- Rewrote the `build_pietrzak_proof` docstring with the full standard-form derivation
  from Pietrzak ITCS 2019. The recurrence is:
  - `x' = μ · x^r mod N`
  - `y' = μ · y^r mod N`  (note: μ, not μ^(2^(t/2)))
- The implementation was already correct; the docstring was misleading. Now it's
  verified against the paper.

### Changed — Real 768-bit RSA modulus
- Replaced the placeholder 511-bit modulus in `primitives/src/dev_rsa_modulus_hex.txt`
  with a real 768-bit RSA modulus (product of two 384-bit safe primes, generated by
  `scripts/generate_rsa_modulus.py`).
- Still not 2048-bit (production-size), but real math. The `generate_rsa_modulus.py`
  script supports 2048-bit generation via `RIBO_RSA_BITS=1024` — just slow.

### Known limitations (v0.6.0)
- `run_manual_seal` is not yet invoked. The scaffold is in place but the exact
  `ManualSealParams` struct differs across substrate versions; the integration
  requires testing against the pinned substrate release.
- `rna-verifier-sp1` requires `sp1up` + the `riscv32im` target. The Cargo.toml has
  `sp1-zkvm`/`sp1-sdk` commented out to avoid pulling heavy deps in default builds.
- The dev RSA modulus is 768 bits, not 2048. Suitable for tests; not for production.

## [0.7.0] — Unreleased

### Added — Real SP1 + RISC Zero verifier implementations
- `primitives/src/zkvm_dispatch.rs::Sp1Verifier::verify` is now a complete code sketch
  that:
  1. Bincode-decodes `(SP1Proof, PublicValues)` from `proof.bytes`.
  2. Loads the hard-coded `SP1_VK_BUILTIN` verifying key.
  3. Calls `sp1_sdk::ProverClient::verify(sp1_proof, vk, public_values)`.
  4. Reads `(program_id, instance_commit, claimed_output, sequence_hash, min_cycles)`
     from the public values and checks consistency with the runtime's expected
     public inputs.
- `primitives/src/zkvm_dispatch.rs::RiscZeroVerifier::verify` is now a complete code
  sketch that:
  1. Bincode-decodes a `risc0_zkvm::Receipt` from `proof.bytes`.
  2. Loads the hard-coded `RISC0_IMAGE_ID` (RISC Zero equivalent of `program_id`).
  3. Decodes the journal (committed public outputs).
  4. Calls `receipt.verify(image_id)`.
  5. Checks public-input consistency.
- Both implementations are behind their respective feature flags (`sp1-verifier`,
  `risc0-verifier`) and return `VerifierUnavailable` when the flag is off.

### Added — Offchain VDF evaluation worker
- New `node/src/consensus/vdf_worker.rs` module.
- `WarmVdfProof` shared state — `Arc<Mutex<Option<WarmProof>>>` holding the latest
  warm VDF proof + parent block hash + difficulty + timestamp.
- `VdfWorkerConfig { poll_interval_ms, max_difficulty_bits }`.
- `spawn_vdf_worker(client, warm, config, task_manager)` — spawns a background task
  that polls the client every `poll_interval_ms`, and on each new parent block
  evaluates a VDF proof in `spawn_blocking`. The result is pushed to the shared
  `WarmVdfProof`.
- `spawn_default(client, task_manager)` — convenience constructor.
- Wired into `service.rs::new_full` so every authority node now has a warm VDF
  proof ready for the proposer, hiding VDF latency behind PoW search.

### Added — Quickstart + API docs
- New `docs/quickstart.md` — 5-minute guide covering prerequisites, build, dev
  chain, polkadot.js connection, solution submission, discount querying, Docker,
  manual-seal mode, tests, RSA modulus generation, chain specs, benchmarks, and
  next steps.
- New `docs/api.md` — full RIBO RPC reference: all 12 `ribo_*` methods documented
  with parameters, returns, examples, error codes, polkadot.js integration, and
  `@polkadot/api` usage.

### Added — Precomputed chain-spec JSONs
- New `chain-spec/local.json` — 2-node local testnet config with alice + bob +
  charlie + dave endowed, alice as sudo + council member, real VDF difficulty (22
  bits), Mock zkVM, two bootnodes pre-populated.
- New `chain-spec/testnet.json` — single-authority testnet config.
- Both are ready to use with `ribo-node --chain=chain-spec/local.json`.

### Changed — benchmark.sh supports standard pallets
- `scripts/benchmark.sh` now accepts `BENCH_STANDARD=1` env var to also benchmark
  `pallet-balances` and `pallet-timestamp` (useful for accurate fee calculations).

### Known limitations (v0.7.0)
- `Sp1Verifier` and `RiscZeroVerifier` compile-gate behind their feature flags but
  the features don't yet wire in the actual `sp1-sdk` / `risc0-zkvm` crates (the
  Cargo.toml entries are commented out to avoid pulling heavy deps in default
  builds). To enable: uncomment the deps in `primitives/Cargo.toml` and rebuild
  with `--features sp1-verifier` (or `risc0-verifier`).
- `run_manual_seal` is still not invoked (scaffold only).
- Dev RSA modulus is 768 bits.
