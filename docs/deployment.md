# RIBO Deployment Guide

This document describes the deployment plan for the RIBO blockchain, including the
**zero-discount launch** philosophy, the upgrade path, and the operational calibration
process.

## 1. Zero-discount launch (§9)

> A core design philosophy of this system is that no game theoretic or cryptographic
> assumptions should be made that could undermine the security of the underlying ledger.

RIBO launches with `δ_max = 0`. This means:

- Useful work submissions are accepted, verified inside the zkVM, and stored on-chain.
- The discount to the sequential work baseline is **zero**.
- Ledger security is *identical* to a vanilla VDF + PoW chain.
- The protocol can be exercised end-to-end (the biological commons is populated) without
  taking on any consensus risk.

The genesis config reflects this:

```rust
DiscountParams {
    max_discount_bps: 0,        // 0 % at launch
    alpha_bps: 15,              // 0.0015 — kept ready for ratcheting up
    k_sat: 10_000,
    key_contribution_bps: 100,  // 1 %
}
```

## 2. Upgrade path

`δ_max` is governance-updatable via `set_discount_params`. The intended upgrade path is:

1. **Launch (T₀)** — `δ_max = 0`. Observe submission behaviour for `~4` epochs (~1 month
   each).
2. **Ratchet 1 (T₀ + 4 epochs)** — `δ_max = 500` (5 %). Run `try-runtime` against a
   snapshot of the live state.
3. **Ratchet 2 (T₀ + 8 epochs)** — `δ_max = 1000` (10 %).
4. **Ratchet 3 (T₀ + 12 epochs)** — `δ_max = 1500` (15 %, the long-run target).

Each ratchet is preceded by:

- A `try-runtime` check.
- A community vote.
- A 1-week timelock (via governance pallet, not yet wired up).

If flaws in the discount process are discovered, the change can be reverted.

## 3. Pre-launch checklist

Before deploying to a public testnet:

- [ ] Replace `MockZkVerifier` with an audited zkVM (SP1 / RISC Zero) and register a real
      RNA verifier circuit.
- [ ] Replace the dev-mode VDF (`primitives/src/vdf.rs`) with an audited class-group VDF
      (e.g. `chia_vdf` / `rusk-vdf`).
- [ ] Set `ProgramId` to the hash of the compiled, audited RNA verifier binary.
- [ ] Audit `pallet-ribo-pow::verify_sealing` end-to-end against the chosen PoW header
      format.
- [ ] Set up block explorers (polkadot.js / Sidekick / statescan).
- [ ] Boot a sequencer set with diverse geographic and hardware distribution.
- [ ] Run `try-runtime` on the genesis state.
- [ ] Publish the chain spec raw JSON and the wasm runtime blob.
- [ ] Set up telemetry (`--telemetry-url 'wss://telemetry.polkadot.io/submit/ 0'`).

## 4. Operational calibration

### 4.1 VDF difficulty

The VDF difficulty is retargeted every `RetargetWindow = 32` blocks to keep the block time
near the 5-minute target. The retarget algorithm is a simple bounded step:

- If `observed_block_time > target × 1.25` → decrease difficulty by 1 bit.
- If `observed_block_time < target × 0.75` → increase difficulty by 1 bit.
- Difficulty is clamped to `[16, 32]` bits.

### 4.2 PoW difficulty

The PoW target is similarly retargeted, but in addition to the time-based retarget, it is
*loosened* each block by the discount factor `δ(k_e)`.

### 4.3 Submission throughput

Expected throughput (Table 3 of the paper):

- Native verification time: 10–300 ms per RNA structure.
- zkVM prover overhead: `10³–10⁴` cycle multiplier.
- Proof generation window: 5–30 minutes on general-purpose solver hardware.
- Node validation speed: <5 ms per submission (recursive proof pipelining).

Because proof generation takes minutes while validation takes milliseconds, the network
evaluates useful work on an *epoch* scale rather than a per-block basis. Slow verification
of individual solutions will not impede node propagation of the block or cause excessive
forks in the ledger.

## 5. Monitoring

Key metrics to watch post-launch:

| Metric | Source | Healthy range |
|---|---|---|
| `ribo_epoch_solution_count` | `pallet-ribo` storage | 0–10,000 per epoch |
| `ribo_submitter_contribution` distribution | `pallet-ribo` storage | HHI < 1500 (no single submitter > 25 %) |
| `vdf_observed_block_time` | `pallet-vdf-floor` events | 4–6 min |
| `pow_retarget_frequency` | `pallet-ribo-pow` events | every 32 blocks |
| `discount_bps` | `pallet-ribo::current_discount_bps()` | 0 at launch; ratcheted up post-launch |
| `sequencer_share_bps` | `pallet-ribo-pow` events | 10,000 − `discount_bps` |

## 6. Recovery procedures

### 6.1 Reverting the discount

If a flaw is discovered in the discount process:

1. Governance calls `set_discount_params` with `max_discount_bps = 0`.
2. The next block's `pallet-ribo-pow::on_initialize` re-tightens the PoW target.
3. No state migration is required.

### 6.2 Replacing the RNA verifier

If a bug is discovered in the canonical RNA verifier:

1. Compile a new verifier binary.
2. Compute its hash.
3. Governance calls `set_program_id` with the new hash.
4. Submissions against the old verifier are rejected from the next block onward.

The historical biological commons (already-stored sequences) is *not* affected.

### 6.3 Replacing the zkVM

If a soundness flaw is discovered in the configured zkVM:

1. Implement and audit a new `ZkVerifier`.
2. Upgrade the runtime to wire in the new verifier.
3. Submissions using the old zkVM's proof format are rejected from the next block onward.

This is the most disruptive recovery procedure and should be avoided if possible.
