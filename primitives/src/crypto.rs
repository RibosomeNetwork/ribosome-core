//! Cryptographic key types used by RIBO.
//!
//! These are registered with `sp-core`'s `app_crypto` system so that the runtime, the
//! keystore, and the client can all refer to them by name.

use sp_application_crypto::{app_crypto, sr25519, UncheckedFrom};

/// Key type for solvers (useful-work submitters). Discriminator: `ribo/solv`.
pub const RIBO_SOLVER_KEY_TYPE: sp_application_crypto::KeyTypeId = sp_application_crypto::KeyTypeId(*b"riso");

/// Key type for sequencers (VDF/PoW miners). Discriminator: `ribo/seq`.
pub const RIBO_SEQUENCER_KEY_TYPE: sp_application_crypto::KeyTypeId = sp_application_crypto::KeyTypeId(*b"riseq");

app_crypto!(sr25519, RIBO_SOLVER_KEY_TYPE);

/// An unsigned solver signature, suitable for `MultiSignature`.
pub type SolverSignature = sr25519::Signature;

/// A solver public key.
pub type SolverPublic = sr25519::Public;

/// A solver pair (private key + public key). Stored in the keystore.
pub type SolverPair = sr25519::Pair;

/// Helper trait so other modules can refer to solver keys generically.
pub trait SolverKey: sp_application_crypto::AppCrypto {
    const ID: sp_application_crypto::KeyTypeId;
}

impl SolverKey for sr25519::AppPublic {
    const ID: sp_application_crypto::KeyTypeId = RIBO_SOLVER_KEY_TYPE;
}

/// (mock) Generate a `SolverPublic` from a byte slice — useful for tests only.
pub fn solver_public_from_bytes(b: &[u8]) -> SolverPublic {
    let arr: [u8; 32] = b.try_into().unwrap_or([0u8; 32]);
    SolverPublic::unchecked_from(arr)
}
