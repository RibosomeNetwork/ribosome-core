# SP1 zkVM Integration Guide

This document describes how to integrate [SP1][sp1] (Succinct Labs' RISC-V zkVM) as the
zkVM verifier for RIBO's useful-work layer.

[sp1]: https://github.com/succinctlabs/sp1

## 1. Overview

RIBO is zkVM-agnostic. The runtime dispatches to whichever `ZkVerifierKind` is configured
in `pallet-ribo::ZkVerifierKindStorage`. SP1 is the recommended zkVM for production because:

- It targets RISC-V, so the RNA verifier program (already written in Rust — see
  `pallets/rna-verifier`) can be compiled directly to SP1's RISC-V target with minimal
  changes.
- It has a small, audited verifier (~1 ms native verification).
- It supports recursive proof aggregation, which is important for batching multiple
  RNA submissions into a single proof.

## 2. Prerequisites

- Rust nightly (SP1 requires the `riscv32im` target)
- `sp1-cli`: `curl -L https://sp1.succinct.xyz | bash && source ~/.bashrc && sp1up`
- The RISC-V target: `rustup target add riscv32im-unknown-none-elf`

## 3. Integration steps

### 3.1. Add SP1 to the workspace

Add to `Cargo.toml` (workspace):

```toml
[workspace.dependencies]
sp1-sdk = "1.0"
sp1-zkvm = "1.0"
```

Add to `primitives/Cargo.toml`:

```toml
[dependencies]
sp1-sdk = { workspace = true, optional = true }

[features]
sp1-verifier = ["dep:sp1-sdk"]
```

### 3.2. Compile the RNA verifier for SP1

Create a new crate `rna-verifier-sp1/` that wraps the `pallet-rna-verifier` algorithm:

```toml
# rna-verifier-sp1/Cargo.toml
[package]
name = "rna-verifier-sp1"
version = "0.1.0"
edition = "2021"

[dependencies]
sp1-zkvm = "1.0"
ribo-primitives = { path = "../primitives" }
pallet-rna-verifier = { path = "../pallets/rna-verifier" }

[features]
sp1 = []
```

```rust
// rna-verifier-sp1/src/main.rs
#![no_main]
sp1_zkvm::entrypoint!(main);

use ribo_primitives::rna::RnaSequence;
use pallet_rna_verifier::algorithm::{verify, Instance, VerifierConfig};

pub fn main() {
    // Read inputs from the SP1 input stream.
    let cfg: VerifierConfig = sp1_zkvm::io::read();
    let instance: Instance = sp1_zkvm::io::read();
    let seq: RnaSequence = sp1_zkvm::io::read();

    let result = verify(&cfg, &instance, &seq);

    // Commit the public outputs.
    match result {
        pallet_rna_verifier::algorithm::VerifierResult::Accept { y, cycles } => {
            sp1_zkvm::io::commit(&y);
            sp1_zkvm::io::commit(&cycles);
        }
        _ => panic!("RNA verifier rejected"),
    }
}
```

Build with:

```bash
cd rna-verifier-sp1
cargo prove build
```

This produces `elf/riscv32im-unknown-none-elf/rna-verifier-sp1`.

### 3.3. Compute the program id

```bash
sha256sum elf/riscv32im-unknown-none-elf/rna-verifier-sp1
# → <64 hex chars>  rna-verifier-sp1
```

This hash is the `program_id` that should be set in `pallet-ribo::ProgramId` storage.

### 3.4. Implement the SP1 verifier

Update `primitives/src/zkvm_dispatch.rs`:

```rust
#[cfg(feature = "sp1-verifier")]
impl ZkVerifier for Sp1Verifier {
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError> {
        use sp1_sdk::{ProverClient, SP1VerifyingKey};

        // Decode the proof bytes. SP1 proofs are a tuple `(proof, public_values)`.
        let (sp1_proof, public_values): (sp1_sdk::SP1Proof, sp1_sdk::public_values::PublicValues) =
            bincode::deserialize(&proof.bytes)
                .map_err(|_| ZkVerifierError::MalformedProof)?;

        // Load the verification key for the canonical RNA verifier binary.
        // The VK is hard-coded at compile time (or fetched from a known location).
        let vk: SP1VerifyingKey = SP1_VK_BUILTIN.clone();

        // Verify the proof.
        let client = ProverClient::new();
        client
            .verify(&sp1_proof, &vk, &public_values)
            .map_err(|_| ZkVerifierError::VerificationFailed)?;

        // Check the public inputs match what the runtime expects.
        let program_id: sp_core::H256 = public_values.read();
        let instance_commit: sp_core::H256 = public_values.read();
        let claimed_output: sp_core::H256 = public_values.read();
        let sequence_hash: sp_core::H256 = public_values.read();
        let min_cycles: u64 = public_values.read();

        if program_id != inputs.program_id
            || instance_commit != inputs.instance_commit
            || claimed_output != inputs.claimed_output
            || sequence_hash != inputs.sequence_hash
            || min_cycles != inputs.min_cycles
        {
            return Err(ZkVerifierError::PublicInputMismatch);
        }

        Ok(())
    }
}
```

### 3.5. Generate the verifying key

The verifying key (VK) is a fixed-size cryptographic object derived from the program. It
should be embedded in the runtime as a `const`:

```rust
// In primitives/src/zkvm_dispatch.rs
#[cfg(feature = "sp1-verifier")]
const SP1_VK_BUILTIN: sp1_sdk::SP1VerifyingKey = /* ... */;
```

To generate the VK:

```bash
cd rna-verifier-sp1
cargo prove build
cargo run --bin generate-vk > src/vk.rs
```

### 3.6. Switch the runtime to SP1

Once the verifier is compiled in (with `--features sp1-verifier`), governance can switch
the runtime's configured zkVM:

```bash
ribo-node runtime-call ribo set_zk_verifier_kind Sp1 --sudo
```

Subsequent `submit_solution` calls must use SP1 proofs (with `proof.vm_id = *b"sp1-v1__"`).

### 3.7. Build the runtime with SP1

SP1 is heavy (the verifier library is ~50 MB). The runtime wasm blob itself doesn't need
to include SP1 — verification happens in the *client* (`RiboBlockImport` extension or an
offchain worker), not in the runtime. This keeps the wasm blob small.

To wire this:

1. The runtime's `RuntimeDispatchedZkVerifier::verify` checks `ZkVerifierKindStorage`:
   - If `Mock`, dispatch to `MockZkVerifier::verify` (works in-wasm).
   - If `Sp1`, return `VerifierUnavailable` (the runtime can't verify SP1 proofs).
2. The client's `RiboBlockImport` extension checks the same storage:
   - If `Sp1`, call the native SP1 verifier (which is linked into the client binary).
   - If `Mock`, fall through to the runtime's `verify_sealing` (which dispatches to the
     mock verifier).

This separation keeps the runtime lean while still allowing real verification on the
client side.

## 4. Proof format

SP1 proofs are encoded as a length-prefixed bincode blob:

```text
proof.vm_id = *b"sp1-v1__"   // 8 bytes
proof.bytes = bincode(SP1Proof, PublicValues)
```

The `PublicValues` stream contains, in order:

1. `program_id: H256`
2. `instance_commit: H256`
3. `claimed_output: H256`
4. `sequence_hash: H256`
5. `min_cycles: u64`

## 5. Performance expectations

| Component | Performance |
|---|---|
| Native RNA verifier (Rust) | 10–300 ms per structure |
| SP1 prover overhead | 10³–10⁴ cycle multiplier |
| SP1 proof generation | 5–30 min on general-purpose hardware |
| SP1 verification | <5 ms (recursive proof pipelining) |

These match Table 3 of the whitepaper.

## 6. Recursive proof aggregation

For batch verification (multiple submissions per epoch), use SP1's recursive aggregation:

1. Each submission produces a "leaf" SP1 proof.
2. A "aggregator" program (compiled separately) verifies N leaf proofs and produces a
   single "root" proof.
3. The runtime verifies only the root proof.

This reduces per-submission verification cost from O(N) to O(log N) (plus one root
verification).

## 7. Status

This document describes the *intended* integration. The actual `Sp1Verifier` stub in
`primitives/src/zkvm_dispatch.rs` returns `VerifierUnavailable` until the deployer follows
the steps above.

Steps 3.1–3.5 are pure scaffolding (Cargo features + a new crate + a build script). Step
3.4 is the only non-trivial code (~100 LOC). The total integration effort is estimated at
1–2 days for a Rust developer familiar with SP1.

## 8. Alternative zkVMs

The same integration pattern applies to:

- **RISC Zero** — replace `sp1-sdk` with `risc0-zkvm`, use `risc0-zkvm::Receipt::verify`.
- **Jolt** — replace `sp1-sdk` with `jolt-core`, use `jolt::verify`.

The runtime's `ZkVerifierKind` enum supports all three; switching is a governance call
away.
