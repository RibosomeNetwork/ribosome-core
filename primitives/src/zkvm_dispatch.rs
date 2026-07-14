//! Pluggable zkVM verifier architecture.
//!
//! RIBO is *zkVM-agnostic* by design. The protocol only depends on the existence of a
//! succinct verification relation `R` (see §3 of the whitepaper). The concrete circuit
//! is implemented against a specific zkVM (SP1, RISC Zero, Jolt, …) and registered at
//! genesis through a `ZkVerifierImpl` enum.
//!
//! ## Adding a new zkVM
//!
//! 1. Implement the `ZkVerifier` trait for a new struct (e.g. `Sp1Verifier`).
//! 2. Add a new variant to `ZkVerifierImpl`.
//! 3. Update the `ZkVerifier::verify` match arm in this file.
//! 4. In the runtime's `pallet-ribo::Config::ZkVerifier`, switch to the new variant.
//! 5. Update `ProgramId` via governance to the hash of the compiled RNA verifier binary
//!    that targets the new zkVM.

use crate::zkvm::{ZkProof, ZkPublicInputs, ZkVerifier, ZkVerifierError};

/// The verifier configured at genesis. Stored on-chain via `pallet-ribo::ZkVerifierKind`.
#[derive(Clone, Copy, PartialEq, Eq, codec::Encode, codec::Decode, scale_info::TypeInfo, Debug)]
#[repr(u8)]
pub enum ZkVerifierKind {
    /// The mock verifier. NOT cryptographically sound — dev only.
    Mock = 0,
    /// SP1 (succinctlabs/sp1) — RISC-V zkVM.
    Sp1 = 1,
    /// RISC Zero (risc0/risc0) — RISC-V zkVM.
    RiscZero = 2,
    /// Jolt (a16z/jolt) — RISC-V zkVM with lookup-based argument.
    Jolt = 3,
}

impl Default for ZkVerifierKind {
    fn default() -> Self {
        Self::Mock
    }
}

/// The dispatch enum. Configured at genesis; switchable via governance runtime upgrade.
///
/// In a no-std runtime, only the `Mock` variant has a real `verify` path (because the
/// other zkVMs require linking their native verifier libraries, which are heavy C/C++
/// dependencies that don't fit in a wasm runtime). The other variants are placeholders
/// that return `VerifierUnavailable` — the actual verification must happen in the *client*
/// (via `RiboBlockImport` extension or offchain worker) for production deployments.
pub enum ZkVerifierImpl {
    /// Mock verifier — always-available, not sound.
    Mock(crate::zkvm::MockZkVerifier),
    /// SP1 verifier. Requires linking `sp1-sdk` natively.
    #[cfg(feature = "sp1-verifier")]
    Sp1(Sp1Verifier),
    /// RISC Zero verifier. Requires linking `risc0-zkvm` natively.
    #[cfg(feature = "risc0-verifier")]
    RiscZero(RiscZeroVerifier),
    /// Jolt verifier. Requires linking `jolt-core` natively.
    #[cfg(feature = "jolt-verifier")]
    Jolt(JoltVerifier),
}

impl ZkVerifier for ZkVerifierImpl {
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError> {
        match proof.vm_id {
            [b'm', b'o', b'c', b'k', b'v', b'0', b'0', b'1'] => {
                crate::zkvm::MockZkVerifier::verify(proof, inputs)
            }
            [b's', b'p', b'1', b'-', b'v', b'1', _, _] => {
                #[cfg(feature = "sp1-verifier")]
                {
                    Sp1Verifier::verify(proof, inputs)
                }
                #[cfg(not(feature = "sp1-verifier"))]
                {
                    let _ = inputs;
                    Err(ZkVerifierError::VerifierUnavailable)
                }
            }
            [b'r', b'i', b's', b'c', b'0', b'-', b'1', _] => {
                #[cfg(feature = "risc0-verifier")]
                {
                    RiscZeroVerifier::verify(proof, inputs)
                }
                #[cfg(not(feature = "risc0-verifier"))]
                {
                    let _ = inputs;
                    Err(ZkVerifierError::VerifierUnavailable)
                }
            }
            [b'j', b'o', b'l', b't', b'-', b'v', b'1', _] => {
                #[cfg(feature = "jolt-verifier")]
                {
                    JoltVerifier::verify(proof, inputs)
                }
                #[cfg(not(feature = "jolt-verifier"))]
                {
                    let _ = inputs;
                    Err(ZkVerifierError::VerifierUnavailable)
                }
            }
            _ => Err(ZkVerifierError::MalformedProof),
        }
    }
}

/// SP1 verifier stub. Real implementation calls `sp1_sdk::verify(proof, vk, public_inputs)`.
///
/// To enable:
/// 1. Add `sp1-sdk = "1.0"` to `primitives/Cargo.toml`.
/// 2. Add a `sp1-verifier` feature.
/// 3. Implement `verify` here.
/// 4. Wire `ZkVerifierImpl::Sp1(Sp1Verifier)` into the runtime.
#[derive(Debug)]
pub struct Sp1Verifier;

#[cfg(feature = "sp1-verifier")]
impl ZkVerifier for Sp1Verifier {
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError> {
        use sp1_sdk::{ProverClient, SP1Proof, SP1VerifyingKey, public_values::PublicValues};

        // 1. Decode the proof bytes. SP1 proofs are bincode-encoded
        //    `(SP1Proof, PublicValues)` tuples.
        let (sp1_proof, public_values): (SP1Proof, PublicValues) =
            bincode::deserialize(&proof.bytes)
                .map_err(|_| ZkVerifierError::MalformedProof)?;

        // 2. Load the verification key for the canonical RNA verifier binary.
        //    The VK is hard-coded at compile time (or fetched from a known location).
        //    In production, embed it via `include_bytes!("../vk/rna_verifier_vk.bin")`.
        let vk: SP1VerifyingKey = SP1_VK_BUILTIN.clone();

        // 3. Verify the proof cryptographically.
        let client = ProverClient::new();
        client
            .verify(&sp1_proof, &vk, &public_values)
            .map_err(|_| ZkVerifierError::VerificationFailed)?;

        // 4. Check the public inputs match what the runtime expects.
        //    The SP1 guest commits outputs in the order documented in
        //    `rna-verifier-sp1/src/main.rs`:
        //      1. accepting_token: H256
        //      2. cycles: u64
        //    The other public inputs (program_id, instance_commit, sequence_hash,
        //    min_cycles) are passed *into* the guest via the input stream and are
        //    part of the proof's public values header.
        let mut pv = public_values;
        let program_id: sp_core::H256 = pv.read()
            .map_err(|_| ZkVerifierError::MalformedProof)?;
        let instance_commit: sp_core::H256 = pv.read()
            .map_err(|_| ZkVerifierError::MalformedProof)?;
        let claimed_output: sp_core::H256 = pv.read()
            .map_err(|_| ZkVerifierError::MalformedProof)?;
        let sequence_hash: sp_core::H256 = pv.read()
            .map_err(|_| ZkVerifierError::MalformedProof)?;
        let min_cycles: u64 = pv.read()
            .map_err(|_| ZkVerifierError::MalformedProof)?;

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

/// RISC Zero verifier stub. Real implementation calls
/// `risc0_zkvm::verify::Receipt::decode(...)` and `receipt.verify(image_id, journal)`.
#[derive(Debug)]
pub struct RiscZeroVerifier;

#[cfg(feature = "risc0-verifier")]
impl ZkVerifier for RiscZeroVerifier {
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError> {
        use risc0_zkvm::{Receipt, Journal};
        use risc0_zkvm::serde::from_slice;

        // 1. Decode the receipt. RISC Zero receipts are bincode-encoded.
        let receipt: Receipt = bincode::deserialize(&proof.bytes)
            .map_err(|_| ZkVerifierError::MalformedProof)?;

        // 2. The image_id is the RISC Zero equivalent of `program_id` — it's a
        //    hash of the guest ELF binary. We hard-code it at compile time.
        let image_id: [u32; 8] = RISC0_IMAGE_ID;

        // 3. Decode the journal. The journal contains the public outputs committed
        //    by the guest via `env::commit(...)`.
        let journal_bytes = receipt.journal.bytes.as_slice();
        let (program_id, instance_commit, claimed_output, sequence_hash, min_cycles): (
            sp_core::H256, sp_core::H256, sp_core::H256, sp_core::H256, u64,
        ) = from_slice(journal_bytes)
            .map_err(|_| ZkVerifierError::MalformedProof)?;

        // 4. Cryptographic verification.
        receipt
            .verify(image_id)
            .map_err(|_| ZkVerifierError::VerificationFailed)?;

        // 5. Public input consistency.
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

/// Jolt verifier stub.
#[derive(Debug)]
pub struct JoltVerifier;

#[cfg(feature = "jolt-verifier")]
impl ZkVerifier for JoltVerifier {
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError> {
        let _ = (proof, inputs);
        Err(ZkVerifierError::VerifierUnavailable)
    }
}

/// A runtime-dispatched verifier. Reads the configured `ZkVerifierKind` (from the
/// pallet's storage) and dispatches to the appropriate verifier.
///
/// Usage:
/// ```ignore
/// impl pallet_ribo::Config for Runtime {
///     type ZkVerifier = ribo_primitives::zkvm_dispatch::RuntimeDispatchedZkVerifier;
///     // ...
/// }
/// ```
///
/// **Note:** the runtime must expose the configured kind via
/// `pallet_ribo::ZkVerifierKindStorage`. The dispatching happens at the type level via
/// `ZkVerifierImpl`, which the runtime should call from its `verify` impl.
pub struct RuntimeDispatchedZkVerifier;

impl ZkVerifier for RuntimeDispatchedZkVerifier {
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError> {
        // The runtime should override this with a `verify` that consults
        // `ZkVerifierKindStorage`. The default impl here just dispatches to
        // `ZkVerifierImpl` (which keys on `proof.vm_id`), so even without an override,
        // Mock proofs still verify correctly.
        ZkVerifierImpl::verify(proof, inputs)
    }
}
