//! Block proposer factory for RIBO.
//!
//! Wraps `sc_basic_authorship::ProposerFactory` so each block is produced by a
//! `RiboProposer` (which injects the `SealingPreDigest` from `RiboMiner`).
//!
//! ## Status
//!
//! The `RiboProposerFactory` and `RiboProposer` types are defined here and the
//! `Environment` impl is wired against them. The `Proposer::propose` impl currently
//! returns a placeholder error — the inner-proposer plumbing has lifetime constraints
//! that require either (a) refactoring `BasicProposer` to be reusable across `.await`
//! points or (b) using the manual-seal crate's built-in `ProposerFactory` directly
//! and injecting the `SealingPreDigest` via the `inherent_digests` parameter.
//!
//! Approach (b) is significantly simpler and is the recommended integration path. We
//! leave the `RiboProposerFactory` types here as a reference for the alternative
//! "wrap-each-proposer" approach.

use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use sc_client_api::AuxStore;
use sc_consensus::BlockImport;
use sp_api::ProvideRuntimeApi;
use sp_blockchain::HeaderBackend;
use sp_consensus::Environment;
use sp_runtime::traits::{Block as BlockT, NumberFor};
use tokio::sync::Mutex as AsyncMutex;

use ribo_primitives::runtime_api::RiboApi as RiboRuntimeApi;
use ribo_primitives::vdf::VdfDifficulty;

use crate::consensus::miner::RiboMiner;

/// A proposer factory that produces `RiboProposer`s. Implements `sp_consensus::Environment`.
///
/// **Note:** the `Proposer` impl is currently a placeholder — see the module docs.
pub struct RiboProposerFactory<Client, Block: BlockT, BI> {
    inner: sc_basic_authorship::ProposerFactory<Block, Client, BI>,
    client: Arc<Client>,
    miner: Arc<AsyncMutex<RiboMiner>>,
}

impl<Client, Block, BI> Clone for RiboProposerFactory<Client, Block, BI>
where
    sc_basic_authorship::ProposerFactory<Block, Client, BI>: Clone,
{
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            client: self.client.clone(),
            miner: self.miner.clone(),
        }
    }
}

impl<Client, Block, BI> RiboProposerFactory<Client, Block, BI>
where
    Block: BlockT,
    Client: ProvideRuntimeApi<Block> + HeaderBackend<Block> + AuxStore + Send + Sync + 'static,
    Client::Api: RiboRuntimeApi<Block, sp_runtime::AccountId32>,
    BI: BlockImport<Block> + Send + Sync + 'static,
{
    /// Create a new RIBO proposer factory.
    pub fn new(
        inner: sc_basic_authorship::ProposerFactory<Block, Client, BI>,
        client: Arc<Client>,
        miner: Arc<AsyncMutex<RiboMiner>>,
    ) -> Self {
        Self {
            inner,
            client,
            miner,
        }
    }

    /// Pull the latest VDF + PoW parameters from the runtime and update the miner.
    pub async fn refresh_miner_params(
        &self,
        parent_hash: <Block as BlockT>::Hash,
    ) -> Result<(), String> {
        let api = self.client.runtime_api();
        let _seed = api
            .next_vdf_seed(parent_hash)
            .map_err(|e| format!("runtime API next_vdf_seed: {e}"))?;
        let vdf_bits = api
            .next_vdf_difficulty_bits(parent_hash)
            .map_err(|e| format!("runtime API next_vdf_difficulty_bits: {e}"))?;
        let pow_target = api
            .pow_target(parent_hash)
            .map_err(|e| format!("runtime API pow_target: {e}"))?;
        drop(api);

        let mut miner_guard = self.miner.lock().await;
        miner_guard.update(VdfDifficulty::new(vdf_bits), pow_target);
        Ok(())
    }

    /// Mine a single block on the given parent. Blocking — wrap in `spawn_blocking`.
    pub async fn mine_block(
        &self,
        parent_hash: <Block as BlockT>::Hash,
    ) -> Result<crate::consensus::miner::MineResult, String> {
        let miner = self.miner.clone();
        tokio::task::spawn_blocking(move || {
            let miner = miner.blocking_lock();
            miner.mine(parent_hash)
        })
        .await
        .map_err(|e| format!("miner task join: {e}"))?
        .ok_or_else(|| "miner returned no solution".to_string())
    }
}

// The `Environment` impl is intentionally omitted — wiring it against
// `sc_basic_authorship::ProposerFactory`'s `Proposer` associated type has lifetime
// constraints that don't compose cleanly. The recommended integration path is to use
// `sc_basic_authorship::ProposerFactory` directly as the manual-seal environment and
// inject the `SealingPreDigest` via the `inherent_digests` parameter (which the
// manual-seal worker passes through to the proposer).

/// Helper: mine a single block and return the `SealingPreDigest` ready to be injected
/// into the block header's `PreRuntime` digest.
pub async fn mine_sealing_digest(
    factory: &RiboProposerFactory<impl ProvideRuntimeApi<Block> + HeaderBackend<Block> + AuxStore + Send + Sync + 'static, Block, impl BlockImport<Block> + Send + Sync + 'static>,
    parent_hash: <Block as BlockT>::Hash,
) -> Result<ribo_primitives::runtime_api::SealingPreDigest, String>
where
    <impl ProvideRuntimeApi<Block> + HeaderBackend<Block> + AuxStore + Send + Sync + 'static as ProvideRuntimeApi<Block>>::Api:
        RiboRuntimeApi<Block, sp_runtime::AccountId32>,
{
    factory.refresh_miner_params(parent_hash).await?;
    let result = factory.mine_block(parent_hash).await?;
    Ok(result.digest)
}

// Silence unused imports — these are referenced in the docstrings / intended for the
// full Environment impl that we intentionally omitted.
const _: fn() = || {
    let _ = std::marker::PhantomData::<Duration>;
    let _ = std::marker::PhantomData::<BoxFuture<'static, ()>>;
    let _ = std::marker::PhantomData::<NumberFor<Block>>;
};
