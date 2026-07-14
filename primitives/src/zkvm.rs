//! Pluggable zkVM verifier abstraction.
//!
//! RIBO is *zkVM-agnostic* by design: the protocol only depends on the existence of a
//! succinct verification relation `R` (see §3 of the paper). The concrete circuit is
//! implemented against a specific zkVM (SP1, RISC Zero, Jolt, …) and registered against this
//! trait at runtime / genesis.
//!
//! In this reference implementation the verifier is *mocked* — the trait method simply
//! checks structural well-formedness of the proof and re-hashes the public inputs. A real
//! deployment must supply a verified circuit, audited proofs, and a real `verify` path.

use codec::{Decode, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
#[cfg(feature = "std")]
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sp_core::{H256, RuntimeDebug};
use sp_std::prelude::*;

/// Public inputs to the zkVM proof.
///
/// These are the *only* values the verifier inspects from inside the circuit; everything
/// else is private to the prover.
#[derive(Clone, Copy, PartialEq, Eq, Default, Encode, Decode, MaxEncodedLen, TypeInfo, RuntimeDebug)]
#[cfg_attr(feature = "std", derive(Serialize, Deserialize))]
pub struct ZkPublicInputs {
    /// Hash of the canonical RNA verifier binary (`pid`).
    pub program_id: H256,
    /// Instance + randomness beacon (`x`).
    pub instance_commit: H256,
    /// Accepting state (`y`).
    pub claimed_output: H256,
    /// Sequence commitment `h_w = H(w_plaintext)`.
    pub sequence_hash: H256,
    /// Minimum cycle boundary (`c_min`).
    pub min_cycles: u64,
}

/// A zkVM proof blob. Bytes are opaque to the runtime; they are passed verbatim to the
/// configured `ZkVerifier`.
#[derive(Clone, PartialEq, Eq, Default, Encode, Decode, MaxEncodedLen, TypeInfo, RuntimeDebug)]
#[cfg_attr(feature = "std", derive(Serialize, Deserialize))]
pub struct ZkProof {
    /// Identifier of the zkVM that produced this proof (e.g. `b"sp1-v1"`).
    pub vm_id: [u8; 8],
    /// Variable-length proof bytes.
    pub bytes: sp_std::vec::Vec<u8>,
}

/// Error returned by a `ZkVerifier` implementation.
#[derive(Clone, Copy, PartialEq, Eq, Encode, Decode, MaxEncodedLen, TypeInfo, RuntimeDebug)]
pub enum ZkVerifierError {
    /// The proof bytes are malformed.
    MalformedProof,
    /// The proof is for a different VM than the one expected.
    WrongVm,
    /// The public inputs do not match the proof's declared public inputs.
    PublicInputMismatch,
    /// The cycle bound declared by the proof is below the protocol minimum.
    CycleBoundTooLow,
    /// The verifier rejected the proof (cryptographic failure).
    VerificationFailed,
    /// The configured verifier is unavailable (e.g. the genesis-configured VM has no
    /// implementation linked into this binary).
    VerifierUnavailable,
}

/// A pluggable zkVM verifier.
///
/// The runtime calls `ZkVerifier::verify` with the proof and the public inputs. The verifier
/// is responsible for:
///
/// 1. Checking structural well-formedness of the proof.
/// 2. Recomputing the public inputs from the proof's declared public inputs and asserting
///    they match.
/// 3. Running the zkVM's native verifier (e.g. `sp1-sdk`'s `verify` for SP1 proofs).
/// 4. Asserting the cycle bound declared inside the proof is ≥ `c_min`.
pub trait ZkVerifier {
    /// Verify a proof against the public inputs.
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError>;
}

/// A *mock* verifier that always succeeds provided the proof is non-empty and the public
/// inputs hash to the same value as the proof's first 32 bytes.
///
/// **DO NOT USE IN PRODUCTION.** This exists solely so the runtime can be exercised in
/// dev / test environments without a real zkVM circuit.
pub struct MockZkVerifier;

impl ZkVerifier for MockZkVerifier {
    fn verify(proof: &ZkProof, inputs: &ZkPublicInputs) -> Result<(), ZkVerifierError> {
        if proof.bytes.len() < 32 {
            return Err(ZkVerifierError::MalformedProof);
        }
        // Reconstruct the public-input commitment and compare against the prefix of the
        // proof bytes. In a real circuit this is enforced cryptographically.
        let mut sha = Sha256::new();
        sha.update(b"ribo-zkvm-mock-v1");
        sha.update(inputs.program_id.as_ref());
        sha.update(inputs.instance_commit.as_ref());
        sha.update(inputs.claimed_output.as_ref());
        sha.update(inputs.sequence_hash.as_ref());
        sha.update(inputs.min_cycles.to_le_bytes());
        let expected = sha.finalize();
        if proof.bytes[..32] != expected[..] {
            return Err(ZkVerifierError::PublicInputMismatch);
        }
        // The "cycle bound" is encoded as a u64 LE at offset 32..40.
        if proof.bytes.len() < 40 {
            return Err(ZkVerifierError::MalformedProof);
        }
        let mut buf = [0u8; 8];
        buf.copy_from_slice(&proof.bytes[32..40]);
        let claimed_cycles = u64::from_le_bytes(buf);
        if claimed_cycles < inputs.min_cycles {
            return Err(ZkVerifierError::CycleBoundTooLow);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_proof(inputs: &ZkPublicInputs) -> ZkProof {
        let mut sha = Sha256::new();
        sha.update(b"ribo-zkvm-mock-v1");
        sha.update(inputs.program_id.as_ref());
        sha.update(inputs.instance_commit.as_ref());
        sha.update(inputs.claimed_output.as_ref());
        sha.update(inputs.sequence_hash.as_ref());
        sha.update(inputs.min_cycles.to_le_bytes());
        let h = sha.finalize();
        let mut bytes = vec![0u8; 40];
        bytes[..32].copy_from_slice(&h);
        bytes[32..40].copy_from_slice(&inputs.min_cycles.to_le_bytes());
        ZkProof {
            vm_id: *b"mockv001",
            bytes,
        }
    }

    #[test]
    fn mock_verifier_accepts_well_formed() {
        let inputs = ZkPublicInputs {
            program_id: H256::repeat_byte(1),
            instance_commit: H256::repeat_byte(2),
            claimed_output: H256::repeat_byte(3),
            sequence_hash: H256::repeat_byte(4),
            min_cycles: 1_000_000,
        };
        let proof = fake_proof(&inputs);
        assert!(MockZkVerifier::verify(&proof, &inputs).is_ok());
    }

    #[test]
    fn mock_verifier_rejects_tampered() {
        let inputs = ZkPublicInputs {
            program_id: H256::repeat_byte(1),
            instance_commit: H256::repeat_byte(2),
            claimed_output: H256::repeat_byte(3),
            sequence_hash: H256::repeat_byte(4),
            min_cycles: 1_000_000,
        };
        let mut proof = fake_proof(&inputs);
        proof.bytes[0] ^= 0xff; // tamper
        assert_eq!(
            MockZkVerifier::verify(&proof, &inputs),
            Err(ZkVerifierError::PublicInputMismatch)
        );
    }

    #[test]
    fn mock_verifier_rejects_low_cycle_bound() {
        let inputs = ZkPublicInputs {
            program_id: H256::repeat_byte(1),
            instance_commit: H256::repeat_byte(2),
            claimed_output: H256::repeat_byte(3),
            sequence_hash: H256::repeat_byte(4),
            min_cycles: 1_000_000,
        };
        // Build a proof that claims fewer cycles.
        let mut sha = Sha256::new();
        sha.update(b"ribo-zkvm-mock-v1");
        sha.update(inputs.program_id.as_ref());
        sha.update(inputs.instance_commit.as_ref());
        sha.update(inputs.claimed_output.as_ref());
        sha.update(inputs.sequence_hash.as_ref());
        sha.update(inputs.min_cycles.to_le_bytes());
        let h = sha.finalize();
        let mut bytes = vec![0u8; 40];
        bytes[..32].copy_from_slice(&h);
        let low_cycles = 1u64;
        bytes[32..40].copy_from_slice(&low_cycles.to_le_bytes());
        let proof = ZkProof {
            vm_id: *b"mockv001",
            bytes,
        };
        assert_eq!(
            MockZkVerifier::verify(&proof, &inputs),
            Err(ZkVerifierError::CycleBoundTooLow)
        );
    }
}
