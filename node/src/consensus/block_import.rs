//! Custom `BlockImport` wrapper that verifies the RIBO sealing pre-digest before
//! passing the block down to the underlying importer (Aura / Grandpa / etc.).
//!
//! The wrapper extracts the `SealingPreDigest` from the block header's digest, calls
//! the runtime's `verify_sealing` API, and returns `ImportResult::KnownBad` if
//! verification fails.

use codec::{Decode, Encode};
use ribo_primitives::runtime_api::{SealingPreDigest, VerifySealingError};
use ribo_primitives::vdf::VdfProof;
use sc_consensus::{BlockImport, ImportResult};
use sp_api::{ApiRef, ProvideRuntimeApi};
use sp_runtime::traits::{Block as BlockT, NumberFor};

/// The consensus engine id under which we put our `SealingPreDigest` in the header's
/// `PreRuntime` digest.
pub const RIBO_ENGINE_ID: sp_runtime::ConsensusEngineId = *b"RIBO";

/// A `BlockImport` wrapper that verifies the RIBO sealing pre-digest via the runtime
/// API before forwarding the block to the inner importer.
pub struct RiboBlockImport<Inner, Client> {
    inner: Inner,
    client: std::sync::Arc<Client>,
}

impl<Inner, Client> RiboBlockImport<Inner, Client> {
    /// Create a new wrapper.
    pub fn new(inner: Inner, client: std::sync::Arc<Client>) -> Self {
        Self { inner, client }
    }

    /// Borrow the inner importer.
    pub fn inner(&self) -> &Inner {
        &self.inner
    }

    /// Consume self and return the inner importer.
    pub fn into_inner(self) -> Inner {
        self.inner
    }
}

impl<Inner, Client, Block> BlockImport<Block> for RiboBlockImport<Inner, Client>
where
    Inner: BlockImport<Block> + Send + Sync,
    Inner::Error: std::fmt::Debug + Into<sp_consensus::Error>,
    Client: ProvideRuntimeApi<Block> + Send + Sync + 'static,
    Client::Api: ribo_primitives::runtime_api::RiboApi<Block, sp_runtime::AccountId32>,
    Block: BlockT,
    <Block as BlockT>::Header: Send + Sync + 'static,
{
    type Error = Inner::Error;

    fn check_block(
        &mut self,
        block: sc_consensus::BlockCheckParams<Block>,
    ) -> Result<ImportResult, Self::Error> {
        self.inner.check_block(block)
    }

    fn import_block(
        &mut self,
        mut block: sc_consensus::BlockImportParams<Block>,
        cache: std::sync::Arc<tokio::sync::Mutex<sc_consensus::Cache>>,
    ) -> Result<ImportResult, Self::Error> {
        let parent_hash = *block.header.parent_hash();

        // Try to extract our sealing digest from the header's pre-runtime digest.
        if let Some(digest) = extract_sealing_digest(&block.header) {
            log::debug!(
                target: "ribo-consensus",
                "RIBO sealing digest found for block #{}, sequencer={:?}",
                NumberFor::<Block>::from(*block.header.number()),
                digest.sequencer
            );

            // Call into the runtime to verify the digest.
            let api = self.client.runtime_api();
            match api.verify_sealing(parent_hash, digest.clone()) {
                Ok(Ok(())) => {
                    log::debug!(
                        target: "ribo-consensus",
                        "RIBO sealing verified for block #{}",
                        NumberFor::<Block>::from(*block.header.number())
                    );
                    // Record the sequencer in the post-runtime digest so
                    // `pallet_ribo_pow::distribute_reward` can find it on the next block.
                    let encoded = digest.encode();
                    block
                        .header
                        .digest_mut()
                        .push(sp_runtime::generic::DigestItem::Consensus(
                            RIBO_ENGINE_ID,
                            encoded,
                        ));
                }
                Ok(Err(e)) => {
                    log::warn!(
                        target: "ribo-consensus",
                        "RIBO sealing REJECTED for block #{}: {:?}",
                        NumberFor::<Block>::from(*block.header.number()),
                        e
                    );
                    return Ok(ImportResult::KnownBad);
                }
                Err(e) => {
                    log::error!(
                        target: "ribo-consensus",
                        "RIBO sealing runtime API error for block #{}: {}",
                        NumberFor::<Block>::from(*block.header.number()),
                        e
                    );
                    // Fail-closed: treat API errors as verification failures.
                    return Ok(ImportResult::KnownBad);
                }
            }
        }

        self.inner.import_block(block, cache)
    }
}

/// Try to extract our `SealingPreDigest` from a block header's pre-runtime digest.
fn extract_sealing_digest<H>(header: &H) -> Option<SealingPreDigest>
where
    H: sp_runtime::traits::Header,
{
    for digest in header.digest().logs() {
        if let sp_runtime::generic::DigestItem::PreRuntime(id, data) = digest {
            if *id == RIBO_ENGINE_ID {
                if let Ok(parsed) = SealingPreDigest::decode(&mut &data[..]) {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

/// Convert a `pallet_ribo_pow::SealingPreDigest` (runtime-internal, uses `AccountId32`)
/// into the primitives version (uses `[u8; 32]`).
///
/// The two types are kept separate so that the runtime API doesn't have to know about
/// `AccountId32` (which is a `sp-runtime` type that doesn't always play nicely with the
/// runtime API macros).
pub fn convert_digest(
    pallet: &pallet_ribo_pow::SealingPreDigest,
) -> SealingPreDigest {
    let sequencer_bytes: [u8; 32] = pallet.sequencer.clone().into();
    SealingPreDigest {
        vdf: pallet.vdf.clone(),
        pow_hash: pallet.pow_hash,
        sequencer: sequencer_bytes,
    }
}

// Silence unused-import warnings for VdfProof — it's re-exported through SealingPreDigest
// at the type level.
const _: fn() = || {
    let _ = std::marker::PhantomData::<VdfProof>;
};

// Bring ApiRef into scope — referenced in the bound `ApiRef<'_, Block>`.
#[allow(dead_code)]
type _ApiRef<'a, B> = ApiRef<'a, B>;
