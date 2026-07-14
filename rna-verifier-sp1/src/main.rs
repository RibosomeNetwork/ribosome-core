//! # RIBO RNA Verifier — SP1 zkVM target
//!
//! This crate wraps the native RNA verifier (`pallet-rna-verifier`) for execution
//! inside [SP1][sp1], Succinct Labs' RISC-V zkVM.
//!
//! ## Why a separate crate?
//!
//! The native verifier in `pallets/rna-verifier` is a normal Rust library. To produce
//! a zkVM proof that the verifier was executed correctly, we need to compile it for
//! SP1's RISC-V target (`riscv32im-unknown-none-elf`). That requires a separate
//! `Cargo.toml` with the `sp1-zkvm` dependency and a `#![no_main]` entrypoint.
//!
//! ## Building
//!
//! ```bash
//! # Install SP1 toolchain.
//! curl -L https://sp1.succinct.xyz | bash && source ~/.bashrc && sp1up
//! rustup target add riscv32im-unknown-none-elf
//!
//! # Build the SP1 guest ELF.
//! cargo prove build -p rna-verifier-sp1
//! # Output: elf/riscv32im-unknown-none-elf/rna-verifier-sp1
//!
//! # Compute the program id (hash of the ELF).
//! sha256sum elf/riscv32im-unknown-none-elf/rna-verifier-sp1
//! ```
//!
//! ## Wiring into the runtime
//!
//! 1. Set `pallet-ribo::ProgramId` to the SHA-256 hash of the ELF binary.
//! 2. Implement `ZkVerifier for Sp1Verifier` in `primitives/src/zkvm_dispatch.rs`
//!    (see `docs/sp1-integration.md` for the full code sketch).
//! 3. Switch the runtime's `ZkVerifierKind` to `Sp1` via governance:
//!    `ribo-node runtime-call ribo set_zk_verifier_kind Sp1 --sudo`.
//!
//! ## Program id stability
//!
//! The `program_id` is the hash of the compiled ELF. It changes whenever the verifier
//! source changes — meaning every change to `pallet-rna-verifier` requires a
//! governance update to `ProgramId` on chain.
//!
//! To minimise churn, the verifier algorithm should be frozen before testnet launch.
//! Any change post-launch requires:
//!
//! 1. Recompile the SP1 guest.
//! 2. Recompute the SHA-256 of the ELF.
//! 3. Governance call `set_program_id(new_hash)`.
//! 4. Governance call `set_zk_verifier_kind(Sp1)` (no-op if already `Sp1`).
//!
//! [sp1]: https://github.com/succinctlabs/sp1

#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(feature = "sp1", no_main)]

// When the `sp1` feature is enabled, this crate is compiled for SP1's RISC-V target.
// We use `sp1_zkvm::entrypoint!` to declare the entry point. When the feature is
// disabled (e.g. for `cargo test`), we expose a normal `main` so the crate compiles
// in standard Rust environments.

#[cfg(feature = "sp1")]
sp1_zkvm::entrypoint!(main);

#[cfg(feature = "sp1")]
pub fn main() {
    use pallet_rna_verifier::algorithm::{verify, Instance, VerifierConfig};
    use ribo_primitives::rna::RnaSequence;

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
        _ => {
            // Reject: commit a zero hash so the verifier can detect failure.
            let zero = sp_core::H256::zero();
            sp1_zkvm::io::commit(&zero);
            sp1_zkvm::io::commit(&0u64);
        }
    }
}

// When NOT building for SP1, expose a normal `main` so `cargo build` works in dev.
#[cfg(not(feature = "sp1"))]
fn main() {
    println!("rna-verifier-sp1: build with --features sp1 to compile the SP1 guest");
    println!("See docs/sp1-integration.md for the full build flow.");
}
