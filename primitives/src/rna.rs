//! RNA sequence primitives.
//!
//! The RIBO useful-work layer targets multi-state RNA inverse design. A discovered solution
//! is a single nucleotide sequence `s ∈ Σ` (Σ = {A, C, G, U}) that folds to a target set of
//! secondary structures under a range of physical conditions while avoiding anti-target
//! configurations.
//!
//! We represent sequences as packed 2-bit encodings (A=00, C=01, G=10, U=11) for compact
//! on-chain storage. Each sequence also carries its SHA-256 commitment used as the public
//! input to the zkVM proof.

use codec::{Decode, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
#[cfg(feature = "std")]
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sp_core::{H256, RuntimeDebug};
use sp_std::prelude::*;

/// A single RNA nucleotide base.
#[derive(Clone, Copy, PartialEq, Eq, Encode, Decode, MaxEncodedLen, TypeInfo, RuntimeDebug)]
#[cfg_attr(feature = "std", derive(Serialize, Deserialize))]
#[repr(u8)]
pub enum RnaBase {
    /// Adenine
    A = 0,
    /// Cytosine
    C = 1,
    /// Guanine
    G = 2,
    /// Uracil
    U = 3,
}

impl TryFrom<u8> for RnaBase {
    type Error = ();
    fn try_from(byte: u8) -> Result<Self, ()> {
        Ok(match byte & 0b11 {
            0 => RnaBase::A,
            1 => RnaBase::C,
            2 => RnaBase::G,
            3 => RnaBase::U,
            _ => return Err(()),
        })
    }
}

impl From<RnaBase> for u8 {
    fn from(b: RnaBase) -> Self {
        b as u8
    }
}

impl RnaBase {
    /// ASCII representation, useful for human-readable debugging and off-chain display.
    pub fn as_ascii(self) -> u8 {
        match self {
            RnaBase::A => b'A',
            RnaBase::C => b'C',
            RnaBase::G => b'G',
            RnaBase::U => b'U',
        }
    }
}

/// Maximum sequence length we are willing to store on-chain.
///
/// Typical RNA design problems target sequences of 50–400 nt; we allow up to 1024 to
/// accommodate longer structural RNAs (e.g. ribozymes, riboswitches).
pub const MAX_RNA_SEQUENCE_LEN: u32 = 1_024;

/// An RNA sequence, stored as a 2-bit packed byte vector.
///
/// Invariants:
/// - `packed.len() == (length + 3) / 4`
/// - bits beyond `2 * length` in the final byte are zero
#[derive(Clone, PartialEq, Eq, Default, Encode, Decode, MaxEncodedLen, TypeInfo, RuntimeDebug)]
#[cfg_attr(feature = "std", derive(Serialize, Deserialize))]
pub struct RnaSequence {
    /// Nucleotide count.
    pub length: u16,
    /// 2-bit packed bases, little-endian within each byte (base 0 = bits 0..1).
    pub packed: sp_std::vec::Vec<u8>,
}

impl RnaSequence {
    /// Build a sequence from an iterator of bases. Returns `None` if the length exceeds
    /// `MAX_RNA_SEQUENCE_LEN`.
    pub fn from_bases<I: IntoIterator<Item = RnaBase>>(bases: I) -> Option<Self> {
        let bases: sp_std::vec::Vec<RnaBase> = bases.into_iter().collect();
        let length = bases.len();
        if length as u32 > MAX_RNA_SEQUENCE_LEN {
            return None;
        }
        let mut packed = sp_std::vec::Vec::with_capacity((length + 3) / 4);
        let mut current: u8 = 0;
        let mut bits: u8 = 0;
        for b in bases {
            current |= (u8::from(b) & 0b11) << bits;
            bits += 2;
            if bits == 8 {
                packed.push(current);
                current = 0;
                bits = 0;
            }
        }
        if bits != 0 {
            packed.push(current);
        }
        Some(Self {
            length: length as u16,
            packed,
        })
    }

    /// Decode from an ASCII string of `A/C/G/U`.
    #[cfg(feature = "std")]
    pub fn from_ascii(s: &str) -> Option<Self> {
        let bases = s.bytes().filter_map(|b| match b {
            b'A' | b'a' => Some(RnaBase::A),
            b'C' | b'c' => Some(RnaBase::C),
            b'G' | b'g' => Some(RnaBase::G),
            b'U' | b'u' | b'T' | b't' => Some(RnaBase::U),
            _ => None,
        });
        Self::from_bases(bases)
    }

    /// Iterate over the bases.
    pub fn iter_bases(&self) -> impl Iterator<Item = RnaBase> + '_ {
        let total = self.length as usize;
        (0..total).map(move |i| {
            let byte = self.packed[i / 4];
            let shift = (i % 4) * 2;
            RnaBase::try_from((byte >> shift) & 0b11).unwrap_or(RnaBase::A)
        })
    }

    /// SHA-256 commitment `H(w)` used as the public input to the zkVM proof.
    ///
    /// We hash the *ASCII* representation of the sequence (not the packed form) so that
    /// off-chain verifiers and biologists can reproduce the hash without knowing our
    /// packing convention.
    pub fn commitment(&self) -> H256 {
        let mut sha = Sha256::new();
        sha.update(b"ribo-rna-v1");
        sha.update(self.length.to_le_bytes());
        for b in self.iter_bases() {
            sha.update([b.as_ascii()]);
        }
        let out = sha.finalize();
        let mut h = H256::zero();
        h.as_bytes_mut().copy_from_slice(&out);
        h
    }

    /// Number of bases in the sequence.
    pub fn len(&self) -> usize {
        self.length as usize
    }

    /// Whether the sequence is empty.
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_packing() {
        let s = RnaSequence::from_bases([RnaBase::A, RnaBase::C, RnaBase::G, RnaBase::U]).unwrap();
        assert_eq!(s.length, 4);
        assert_eq!(s.packed.len(), 1);
        let decoded: sp_std::vec::Vec<RnaBase> = s.iter_bases().collect();
        assert_eq!(decoded, [RnaBase::A, RnaBase::C, RnaBase::G, RnaBase::U]);
    }

    #[test]
    fn round_trip_odd_length() {
        let s = RnaSequence::from_bases([RnaBase::G, RnaBase::A, RnaBase::C]).unwrap();
        assert_eq!(s.length, 3);
        assert_eq!(s.packed.len(), 1);
        let decoded: sp_std::vec::Vec<RnaBase> = s.iter_bases().collect();
        assert_eq!(decoded, [RnaBase::G, RnaBase::A, RnaBase::C]);
    }

    #[test]
    #[cfg(feature = "std")]
    fn ascii_round_trip() {
        let s = RnaSequence::from_ascii("AUGCAUGC").unwrap();
        assert_eq!(s.len(), 8);
        let decoded: String = s
            .iter_bases()
            .map(|b| b.as_ascii() as char)
            .collect();
        assert_eq!(decoded, "AUGCAUGC");
    }

    #[test]
    fn commitment_deterministic_and_distinct() {
        let a = RnaSequence::from_ascii("AUGCAUGC").unwrap();
        let b = RnaSequence::from_ascii("AUGCAUGU").unwrap();
        assert_eq!(a.commitment(), a.commitment());
        assert_ne!(a.commitment(), b.commitment());
    }
}
