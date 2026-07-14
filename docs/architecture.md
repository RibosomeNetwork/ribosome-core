# RIBO Architecture

This document describes the end-to-end architecture of the RIBO blockchain, the data
flow between its components, and how the protocol's cryptographic guarantees are enforced.

## 1. High-level overview

```
            ┌─────────────────────────────────────────────────────────────┐
            │                      RIBO Node (Rust)                       │
            │                                                             │
            │  ┌──────────┐  ┌──────────────────┐  ┌──────────────────┐  │
            │  │  P2P     │  │   Consensus      │  │   RPC / WS      │  │
            │  │  gossip  │◀▶│   Aura + RIBO-   │◀▶│   polkadot.js   │  │
            │  │          │  │   PoW + VDF      │  │                 │  │
            │  └────┬─────┘  └────────┬─────────┘  └─────────────────┘  │
            │       │                 │                                  │
            │       ▼                 ▼                                  │
            │  ┌──────────────────────────────────────────────────────┐ │
            │  │                    Runtime (Wasm)                    │ │
            │  │                                                       │ │
            │  │  System │ Timestamp │ Balances │ Sudo │ Authorship   │ │
            │  │  TxPayment │ Aura │ RandomnessCollectiveFlip         │ │
            │  │                                                       │ │
            │  │  ┌────────────────┐ ┌──────────────┐ ┌────────────┐ │ │
            │  │  │  pallet-ribo   │ │ pallet-vdf-  │ │ pallet-    │ │ │
            │  │  │  (useful work) │ │ floor        │ │ ribo-pow   │ │ │
            │  │  │                │ │ (baseline)   │ │ (consensus)│ │ │
            │  │  └────────────────┘ └──────────────┘ └────────────┘ │ │
            │  └──────────────────────────────────────────────────────┘ │
            └─────────────────────────────────────────────────────────────┘
```

## 2. The BC-UPoW protocol stack

RIBO implements the *Bounded-Composition Useful Proof-of-Work* (BC-UPoW) framework. The
protocol has three layers, each with a well-defined job:

### 2.1 Sequential-cost floor (`Π_floor`)

Implemented in **`pallet-vdf-floor`**. This is the *only* layer that provides consensus
security. It is realised with a Wesolowski class-group VDF: the sequencer must evaluate
`y = seed^(2^t)` for `t = 22` by default (so ~4 million sequential squarings). The seed is
the parent block hash; the proof is verified by every node.

The difficulty `t` is retargeted each `RetargetWindow` blocks to keep the block time near
the 5-minute target.

### 2.2 Useful work layer (`Π_verify`)

Implemented in **`pallet-ribo`**. Solvers run an *off-chain* search for RNA sequences that
satisfy a target set of secondary structures under a range of physical conditions (Zuker-
Stiegler MFE + McCaskill partition function, with anti-target exclusion).

For each accepted solution, the solver:

1. Generates a succinct zkVM proof that the deterministic RNA verifier accepted the
   solution. The proof is bound to:
   - `program_id` — hash of the canonical RNA verifier binary.
   - `instance_commit` — hash of the target structures + anti-targets + states.
   - `claimed_output` — accepting token.
   - `sequence_hash` — `H(w_plaintext)` exposed as a **public input**.
   - `min_cycles` — the minimum cycle bound `c_min` the proof must satisfy.
2. Packages the proof + plaintext sequence + epoch beacon + signature into a
   `RiboSubmission` (Table 1 of the paper).
3. Broadcasts it to the network via the `submit_solution` extrinsic.

The runtime validates:

- The submission's signature.
- The submission's epoch + beacon binding (prevents stockpiling).
- The `program_id` matches the configured canonical verifier.
- `H(discovered_seq) == sequence_hash` (cryptographic binding of the plaintext).
- The zkVM proof against the public inputs (via the configured `ZkVerifier`).
- The per-key contribution cap (prevents Sybil-amplified discount).

If all checks pass, the plaintext sequence is appended to the public ledger (the
biological commons) and the epoch's submission counter `k` is incremented.

### 2.3 Bounded discount composition

Implemented in **`pallet-ribo-pow`**. Each block:

1. Reads the current epoch's submission count `k_e` from `pallet-ribo`.
2. Computes the discount factor `δ(k_e) = min(δ_max, α · √k_e)` in basis points.
3. Computes the effective PoW target: `T_eff = T_base · 10_000 / (10_000 − δ(k_e))`.
   This *loosens* the PoW difficulty in proportion to the discount, but the VDF
   difficulty is unchanged.
4. Verifies the block's sealing pre-digest (VDF proof + PoW hash).

The block reward is split:

- Sequencer receives `(1 − δ(k_e)) · R`.
- Useful-work contributors share `δ(k_e) · R`, weighted by each contributor's *marginal*
  contribution `Δδ_j = α · (√j − √(j − 1))`.

## 3. Data flow per block

```
┌──────────────────────────────────────────────────────────────┐
│  Sequencer (off-chain)                                       │
│  ┌────────────────┐   ┌──────────────────┐                  │
│  │  VDF evaluator │   │  PoW hasher      │                  │
│  └───────┬────────┘   └────────┬─────────┘                  │
│          │                     │                             │
│          └──────────┬──────────┘                             │
│                     ▼                                        │
│           ┌────────────────────┐                            │
│           │ SealingPreDigest   │                            │
│           │ {vdf, pow_hash,    │                            │
│           │  sequencer}        │                            │
│           └─────────┬──────────┘                            │
└─────────────────────┼───────────────────────────────────────┘
                      │ broadcast block
                      ▼
┌──────────────────────────────────────────────────────────────┐
│  Validators                                                  │
│  ┌─────────────────────────────────────────────────────────┐ │
│  │  pallet-vdf-floor::verify(vdf)                          │ │
│  │  pallet-ribo-pow::verify_sealing(digest)                │ │
│  │    - check pow_hash < T_eff (discounted)                │ │
│  │  pallet-ribo::on_initialize                             │ │
│  │    - update effective PoW target from δ(k_e)            │ │
│  │  pallet-ribo-pow::distribute_reward(sequencer)          │ │
│  └─────────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────┘
                      ▲
                      │ submit_solution extrinsic (out-of-band)
                      │
┌─────────────────────┴───────────────────────────────────────┐
│  Solver (off-chain)                                          │
│  ┌──────────────────┐  ┌────────────────┐                   │
│  │  RNA search      │  │  zkVM prover   │                   │
│  │  (MFE + partition│─▶│  (SP1 / RISC0) │                   │
│  │   + anti-target) │  │                │                   │
│  └──────────────────┘  └────────┬───────┘                   │
│                                 ▼                            │
│                       ┌────────────────────┐                 │
│                       │ RiboSubmission     │                 │
│                       └─────────┬──────────┘                 │
└─────────────────────────────────┼────────────────────────────┘
                                  │
                                  ▼
                       ledger (public RNA commons)
```

## 4. Storage layout

| Pallet | Storage item | Purpose |
|---|---|---|
| `pallet-ribo` | `CurrentEpoch` | Monotonic epoch counter. |
| `pallet-ribo` | `EpochBeacon` | Current beacon value; binds all submissions in the epoch. |
| `pallet-ribo` | `EpochSolutionCount` | `k_e` per epoch. |
| `pallet-ribo` | `SubmitterContribution` | `(epoch, account) → u32`; enforces the per-key cap. |
| `pallet-ribo` | `SubmittedSequences` | Append-only ledger of all accepted RNA sequences. |
| `pallet-ribo` | `DiscountParamsStorage` | Active discount curve parameters. |
| `pallet-ribo` | `ProgramId` | Hash of the canonical RNA verifier binary. |
| `pallet-vdf-floor` | `CurrentDifficulty` | Active VDF difficulty (bits). |
| `pallet-vdf-floor` | `LastSeed` | The seed the next VDF proof must be evaluated on. |
| `pallet-ribo-pow` | `PowTarget` | Active PoW target threshold. |
| `pallet-ribo-pow` | `MarginalCredit` | Per-account marginal-credit shares for reward distribution. |

## 5. Inherent extrinsics

The consensus layer submits epoch-rotation inherents via `pallet-ribo::rotate_epoch`. This
extrinsic:

1. Increments the epoch counter.
2. Derives a fresh beacon from the last `BeaconWindow = 64` block headers.
3. Resets the per-epoch submission counter to 0.

The beacon binding is the *only* defence against stockpiling attacks: a solution computed
before the beacon was known is invalid, because its `beacon_value` field cannot match.

## 6. Genesis

The genesis config sets:

- `DiscountParams` — defaults to `launch_default()` (`δ_max = 0`). Governance can ratchet
  this up after launch.
- `ProgramId` — the hash of the canonical RNA verifier binary. Set to a placeholder at
  genesis; should be updated to the real verifier's hash before testnet launch.
- `Beacon` — derived as `Beacon::derive(0, &[])` (empty window at genesis).
- `VdfDifficulty` — `DEFAULT_VDF_DIFFICULTY_BITS = 22`.

## 7. Upgrading the discount curve

The `set_discount_params` extrinsic is governance-gated (`T::GovernanceOrigin`). The
intended upgrade path is:

1. **Launch**: `δ_max = 0`. Useful work is recorded but does not affect consensus.
2. **Observation period**: collect several epochs of submission data.
3. **Ratchet up**: governance sets `δ_max = 500` (5 %).
4. **Iterate**: increase `δ_max` in 5 % steps over multiple upgrades until the 15 % target
   is reached.

Each step should be preceded by a `try-runtime` check against a snapshot of the live
state.
