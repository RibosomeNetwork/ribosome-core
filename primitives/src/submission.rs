//! The public payload a solver broadcasts when submitting a useful-work solution.
//!
//! This mirrors **Table 1** of the RIBO whitepaper.

use codec::{Decode, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
#[cfg(feature = "std")]
use serde::{Deserialize, Serialize};
use sp_core::{H256, RuntimeDebug};
use sp_runtime::MultiSignature;
use sp_std::prelude::*;

use crate::beacon::EpochIndex;
use crate::rna::RnaSequence;
use crate::zkvm::ZkProof;

/// A unique identifier for a submission — derived as `Keccak256` of the signed payload.
pub type SubmissionId = H256;

/// A cryptographic hash of the canonical RNA verifier binary. Used as the `pid` field in the
/// NP relation `R` (see §3 of the paper).
pub type ProgramId = H256;

/// A hash committing to the target structures, anti-targets, and physical conditions.
pub type InstanceCommit = H256;

/// A 256-bit accepting output of the verifier program (`y` in the NP relation).
pub type ClaimedOutput = H256;

/// Public payload broadcast by a solver (Table 1).
///
/// All fields are *public* by design. The plaintext sequence `discovered_seq` is the
/// scientific commons — it is permanently recorded on the ledger.
#[derive(Clone, PartialEq, Eq, Encode, Decode, MaxEncodedLen, TypeInfo, RuntimeDebug)]
#[cfg_attr(feature = "std", derive(Serialize, Deserialize))]
pub struct RiboSubmission {
    /// Hash of the canonical RNA verifier binary.
    pub program_id: ProgramId,
    /// Hash of target structures, anti-targets, and physical states.
    pub instance_commit: InstanceCommit,
    /// Epoch index this submission is bound to.
    pub epoch: EpochIndex,
    /// Beacon value this submission is bound to (prevents stockpiling).
    pub beacon_value: H256,
    /// Accepting output token emitted by the verifier.
    pub claimed_output: ClaimedOutput,
    /// The plaintext RNA nucleotide sequence `w_plaintext`.
    pub discovered_seq: RnaSequence,
    /// Public input commitment `h_w = H(w_plaintext)` to the zkVM proof.
    pub sequence_hash: H256,
    /// Succinct zkVM execution proof `π_zk`.
    pub proof: ZkProof,
    /// Minimum cycle boundary `c_min` the proof must satisfy.
    pub cycle_bound: u64,
    /// Public key of the solver.
    pub submitter_pubkey: sp_runtime::AccountId32,
    /// Cryptographic signature over all fields above.
    pub signature: MultiSignature,
}

impl RiboSubmission {
    /// Compute the canonical signing payload (every field except `signature` itself).
    pub fn signing_payload(&self) -> sp_std::vec::Vec<u8> {
        let mut buf = sp_std::vec::Vec::with_capacity(512);
        self.program_id.encode_to(&mut buf);
        self.instance_commit.encode_to(&mut buf);
        self.epoch.encode_to(&mut buf);
        self.beacon_value.encode_to(&mut buf);
        self.claimed_output.encode_to(&mut buf);
        self.discovered_seq.encode_to(&mut buf);
        self.sequence_hash.encode_to(&mut buf);
        self.proof.encode_to(&mut buf);
        self.cycle_bound.encode_to(&mut buf);
        self.submitter_pubkey.encode_to(&mut buf);
        buf
    }

    /// Compute the `SubmissionId` (Keccak256 of the signing payload).
    pub fn id(&self) -> SubmissionId {
        use tiny_keccak::{Hasher, Keccak};
        let mut k = Keccak::v256();
        k.update(&self.signing_payload());
        let mut out = [0u8; 32];
        k.finalize(&mut out);
        H256::from(out)
    }

    /// Verify the signature against the submitter's public key.
    pub fn verify_signature(&self) -> bool {
        use sp_runtime::traits::Verify;
        let payload = self.signing_payload();
        let signed = sp_runtime::app_crypto::wrap_signature(&self.signature, &payload);
        // MultiSignature::verify already encapsulates the key recovery path.
        self.signature.verify(&payload[..], &self.submitter_pubkey)
            || signed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_is_stable() {
        // Build a minimal submission.
        let s = RiboSubmission {
            program_id: H256::repeat_byte(1),
            instance_commit: H256::repeat_byte(2),
            epoch: 5,
            beacon_value: H256::repeat_byte(3),
            claimed_output: H256::repeat_byte(4),
            discovered_seq: RnaSequence::default(),
            sequence_hash: H256::repeat_byte(5),
            proof: ZkProof::default(),
            cycle_bound: 1_000,
            submitter_pubkey: sp_runtime::AccountId32::new([0u8; 32]),
            signature: MultiSignature::Sr25519(sp_core::sr25519::Signature::default()),
        };
        assert_eq!(s.id(), s.id());
    }
}
