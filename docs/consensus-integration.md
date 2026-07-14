# RIBO Consensus Integration

This document describes how the RIBO PoW + VDF consensus pipeline is wired into the
Substrate node.

## 1. Overview

```
   ┌────────────────────────────────────────────────────────────────────────┐
   │ Sequencer (off-chain)                                                  │
   │                                                                        │
   │  ┌──────────────────┐    ┌─────────────────────┐                     │
   │  │ RiboMiner        │    │ sc_basic_authorship │                     │
   │  │  - evaluate VDF  │───▶│   Proposer          │── block ─┐          │
   │  │  - search PoW    │    │                     │          │          │
   │  └──────────────────┘    └─────────────────────┘          │          │
   └───────────────────────────────────────────────────────────┼──────────┘
                                                                 │
   ┌────────────────────────────────────────────────────────────▼──────────┐
   │ Validator (full node)                                                  │
   │                                                                        │
   │  ┌────────────────────────┐    ┌──────────────────────────────────┐  │
   │  │ RiboBlockImport        │───▶│ Underlying Aura import queue     │  │
   │  │  - extract digest      │    │  - execute block                 │  │
   │  │  - call verify_sealing │    │  - finalise                      │  │
   │  └────────────────────────┘    └──────────────────────────────────┘  │
   └────────────────────────────────────────────────────────────────────────┘
```

## 2. Components

### 2.1 `RiboBlockImport` (node/src/consensus/block_import.rs)

A wrapper around any underlying `BlockImport` implementation (here: the Aura import
queue's block-import). For each incoming block:

1. Decode the `PreRuntime` digest log with engine id `*b"RIBO"` into a
   `SealingPreDigest` (VDF proof + PoW hash + sequencer account).
2. Call `runtime_api.verify_sealing(digest)` (TODO: wire in) which routes to
   `pallet_ribo_pow::Pallet::verify_sealing`. This recomputes:
   - VDF verification against `pallet_vdf_floor`'s current seed + difficulty.
   - PoW hash `<` effective target (where "effective" already incorporates
     `δ(k_e)` thanks to `pallet_ribo_pow::Hooks::on_initialize`).
3. If verification fails, return `ImportResult::KnownBad` (rejected).
4. Otherwise, forward the block to the inner importer.

> ⚠️ **Current state:** the wrapper extracts and logs the digest but does not yet reject
> on verification failure. The runtime API call needs to be wired in (see §4 below).

### 2.2 `RiboMiner` (node/src/consensus/miner.rs)

A blocking PoW + VDF mining task. Steps:

1. Receive the parent block hash + current VDF difficulty + current effective PoW target.
2. Evaluate the VDF: `evaluate_vdf(parent_hash, vdf_difficulty)` — produces a `VdfProof`.
3. Brute-force search for a Keccak-256 nonce `n` such that
   `Keccak256(parent_hash || vdf.output || n) < pow_target`. Iterates up to
   `max_pow_iterations = 1_000_000` nonces per VDF proof.
4. On success, return a `MineResult` containing the `SealingPreDigest` ready for the
   proposer to embed in the next block's `PreRuntime` digest.

The miner is spawned in `service.rs::new_full` when `config.role.is_authority()` is
true. It is currently spawned but its results are not yet fed into the proposer.

### 2.3 `EpochRotationInherentDataProvider` (node/src/consensus/inherent.rs)

Signals `pallet-ribo::rotate_epoch` to fire as an inherent extrinsic at each epoch
boundary. Logic:

```text
should_rotate = force.unwrap_or(block_number % epoch_length == 0)
```

The provider puts `flag: bool` under `RIBO_EPOCH_INHERENT_ID = *b"riboepoh"` in the
inherent data. The runtime's `ProvideInherent::create_inherent` reads this flag and
emits a `Call::rotate_epoch {}` extrinsic if set.

## 3. Effective PoW target derivation

Each block, `pallet_ribo_pow::Hooks::on_initialize` runs:

```rust
let base = PowTarget::<T>::get();
let effective_bps = apply_discount(
    &Ribo::discount_params(),
    Ribo::epoch_solution_count(Ribo::current_epoch()),
);
let scaled = base.saturating_mul(U256::from(10_000))
    / U256::from(effective_bps as u64);
PowTarget::<T>::put(scaled);
```

`effective_bps = 10_000 − δ(k_e)`, so:

- At launch (`δ_max = 0`): `effective_bps = 10_000` → `scaled = base`. No discount.
- At the 15 % target with `k_e = k_sat`: `effective_bps = 8_500` → `scaled = base × 10_000 / 8_500 ≈ base × 1.176`. PoW is ~17.6 % easier.

The VDF difficulty is *not* loosened — the sequencer always evaluates the full
`2^t` sequential squarings. Only the PoW target is loosened.

## 4. Remaining integration work

The consensus pipeline is structurally complete but has two TODOs before it produces real
RIBO-secured blocks:

### 4.1 Wire `verify_sealing` into `RiboBlockImport`

Add a runtime API method `verify_sealing(block_hash, SealingPreDigest) -> Result<(), ...>`
in `primitives/src/runtime_api.rs`, implement it in the runtime's `impl_runtime_apis!`
block as a thin wrapper around `pallet_ribo_pow::Pallet::<Runtime>::verify_sealing`,
and call it from `RiboBlockImport::import_block` before forwarding.

### 4.2 Feed miner results into the proposer

Replace `sc_basic_authorship::Proposer`'s default block-building flow with a custom
proposer that:

1. Spawns a `RiboMiner` task on each parent block.
2. Awaits the `MineResult`.
3. Embeds the `SealingPreDigest` in the block's `PreRuntime` digest (under
   `RIBO_ENGINE_ID = *b"RIBO"`).
4. Builds the rest of the block as usual (inherents + extrinsics).

This is the standard Substrate "manual sealing" pattern; see the
`sc-consensus-manual-seal` crate for a reference implementation.

## 5. Aura as a stop-gap

Until §4.2 is complete, Aura provides block finality in dev / local testnet. The
`RiboBlockImport` wrapper sits *in front of* the Aura import queue, so once §4.1 is wired
in, RIBO verification happens automatically on every imported block — Aura just produces
the blocks themselves.

When the manual-seal proposer is ready, Aura can be removed and the chain will be secured
purely by VDF + PoW + the bounded discount.
