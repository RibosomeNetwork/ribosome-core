# RNA Verifier Program

This document specifies the deterministic checking program that runs inside the zkVM to
verify a proposed RNA inverse-design solution. It is the `Exec(pid, x, w) → y` function
referenced in the NP relation `R` (§3 of the whitepaper).

> ⚠️ **Status:** this codebase ships with a *mock* verifier (`MockZkVerifier`) that does
> not implement the real RNA checking program. A real deployment must:
>
> 1. Implement the program below in a zkVM-compatible language (RISC-V for SP1 / RISC
>    Zero; Cairo for Starkware; …).
> 2. Compile it and publish the binary.
> 3. Set `ProgramId` to the hash of the compiled binary.
> 4. Wire the corresponding `ZkVerifier` implementation into the runtime.

## 1. Inputs

| Name | Type | Source |
|---|---|---|
| `pid` | `H256` | Hash of the compiled verifier binary. |
| `x` | `Instance` | Target structures `σ`, anti-targets `τ`, physical conditions `P`, and the epoch beacon `b`. |
| `w` | `RnaSequence` | The discovered plaintext sequence (private to the prover, published alongside the proof). |
| `c_min` | `u64` | Minimum cycle bound the proof must satisfy. |

```rust
struct Instance {
    targets: Vec<TargetStructure>,    // σ
    anti_targets: Vec<AntiTarget>,    // τ
    physical_conditions: Vec<PhysicalConditions>,  // P
    beacon: H256,
}

struct TargetStructure {
    structure: SecondaryStructure,
    conditions_index: usize,
}

struct AntiTarget {
    structure: SecondaryStructure,
    conditions_index: usize,
}

struct PhysicalConditions {
    temperature_k: u32,        // integer-encoded Kelvin
    sodium_mM: u32,            // integer-encoded millimolar
    magnesium_mM: u32,
}
```

## 2. Outputs

| Name | Type | Description |
|---|---|---|
| `y` | `H256` | The accepting token. Equals `H("accept" || pid || x || w)` if all checks pass; `H("reject" || …)` otherwise. |
| `consumed_w` | `u64` | Number of cycles consumed by the verifier. Must be ≥ `c_min`. |

## 3. Algorithm

The verifier performs the following checks in order. **All arithmetic is integer** to
avoid floating-point inconsistencies across zkVM implementations.

### 3.1 MFE alignment (Zuker-Stiegler)

For each target structure `σ_i` with physical conditions `P_i`:

1. Compute the MFE structure of `w` under `P_i` using the Zuker-Stiegler dynamic
   programming recurrence (Zuker & Stiegler, NAR 1981).
2. Assert the computed MFE structure equals `σ_i.structure`.

If any target fails, return `Reject`.

### 3.2 Partition function (McCaskill)

For each target structure `σ_i`:

1. Compute the partition function `Z = Σ_s exp(-E(s, P_i) / RT)` using the McCaskill
   dynamic programming algorithm (McCaskill, Biopolymers 1990).
2. Compute the probability `P(σ_i | w, P_i) = exp(-E(σ_i, P_i) / RT) / Z`.
3. Assert `P(σ_i | w, P_i) ≥ 0.5`.

If any target fails, return `Reject`.

### 3.3 Anti-target exclusion

For each anti-target `τ_i` with physical conditions `P_i`:

1. Compute the MFE structure of `w` under `P_i` (re-using the DP from 3.1 if the
   conditions match).
2. Assert the computed MFE structure does *not* equal `τ_i.structure`.

If any anti-target matches, return `Reject`.

### 3.4 Accept

If all checks pass, emit `y = H("accept" || pid || x || w)` and the consumed cycle count.

## 4. Integer arithmetic conventions

To ensure deterministic behaviour across zkVMs:

- **Energy** is stored in units of `0.01 kcal/mol` (i.e. integer `E_int = round(E_kcal_per_mol * 100)`).
- **Temperature** is stored in units of `0.1 K`.
- **Gas constant** `R` is stored as `R_int = 1987` (units of `cal/(mol·K)` × 10, i.e. `1.987 cal/(mol·K)`).
- **Probability comparisons** use fixed-point arithmetic with `1_000_000` representing
  `1.0`. So `P ≥ 0.5` becomes `P_fixed ≥ 500_000`.

## 5. Reference implementation

A native (non-zkVM) reference implementation of the verifier is provided in
`primitives/src/rna.rs` as the `RnaSequence::commitment` helper. This is *not* the verifier
itself — it only computes the public commitment `H(w)` — but it shares the integer
arithmetic conventions described above.

A complete native reference for the Zuker-Stiegler and McCaskill algorithms can be found
in the ViennaRNA package: https://www.tbi.univie.ac.at/RNA/

## 6. Cycle budget

The proof must consume at least `c_min` cycles. The default `c_min` is `1e8` (100 million
cycles), which corresponds to roughly 5–30 minutes of prover time on general-purpose
hardware (Table 3 of the paper).

This cycle budget is the *secondary* defence against Sybil-amplified discount attacks
(§6.3): even an attacker with a perfect RNA-solving oracle must spend real resources
generating proofs to drive up `k`.

## 7. Program id

The `program_id` is the SHA-256 hash of the compiled verifier binary. It is set at genesis
and updateable via governance (`set_program_id`).

```bash
sha256sum rna-verifier.bin
# → 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08  rna-verifier.bin
```

The resulting hash is registered on-chain via the `ProgramId` storage item in
`pallet-ribo`.
