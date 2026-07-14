//! RIBO block proposer.
//!
//! Wraps `sc_basic_authorship::Proposer` to inject the `SealingPreDigest` (VDF proof +
//! PoW hash) produced by `RiboMiner` into each block's `PreRuntime` digest.
//!
//! Lifecycle of a single block proposal:
//!
//! 1. Receive parent block hash + inherent data.
//! 2. Query the runtime for `(seed, difficulty)` via `next_vdf_seed` and
//!    `next_vdf_difficulty_bits`.
//! 3. Update the miner's parameters.
//! 4. Spawn `RiboMiner::mine(parent_hash)` in a blocking task.
//! 5. Wait for `MineResult`.
//! 6. Build the rest of the block via `sc_basic_authorship::Proposer::propose`.
//! 7. Inject the `SealingPreDigest` into the block header's `PreRuntime` digest under
//!    engine id `*b"RIBO"`.
//! 8. Return the block.

use std::sync::Arc;
use std::time::Duration;

use codec::Encode;
use futures::future::FutureExt;
use sc_basic_authorship::Proposer as BasicProposer;
use sc_client_api::AuxStore;
use sc_consensus::BlockImport;
use sp_api::{ApiRef, ProvideRuntimeApi};
use sp_blockchain::HeaderBackend;
use sp_consensus::{BlockOrigin, Proposal};
use sp_core::U256;
use sp_inherents::InherentDataProvider;
use sp_runtime::traits::{Block as BlockT, NumberFor};
use tokio::sync::Mutex as AsyncMutex;

use ribo_primitives::runtime_api::{RiboApi as RiboRuntimeApi, SealingPreDigest as PrimitivesDigest};
use ribo_primitives::vdf::VdfDifficulty;

use crate::consensus::block_import::{convert_digest, RIBO_ENGINE_ID};
use crate::consensus::miner::{MineResult, MinerConfig, RiboMiner};

/// RIBO proposer. Wraps `sc_basic_authorship::Proposer` and injects the
/// `SealingPreDigest` from `RiboMiner`.
pub struct RiboProposer<Client, Block: BlockT, BI> {
    inner: BasicProposer<Block, Client, BI>,
    client: Arc<Client>,
    miner: Arc<AsyncMutex<RiboMiner>>,
}

impl<Client, Block, BI> RiboProposer<Client, Block, BI>
where
    Block: BlockT,
    Client: ProvideRuntimeApi<Block> + HeaderBackend<Block> + AuxStore + Send + Sync + 'static,
    Client::Api: RiboRuntimeApi<Block, sp_runtime::AccountId32>,
    BI: BlockImport<Block> + Send + Sync + 'static,
{
    /// Create a new RIBO proposer.
    pub fn new(
        inner: BasicProposer<Block, Client, BI>,
        client: Arc<Client>,
        miner: Arc<AsyncMutex<RiboMiner>>,
    ) -> Self {
        Self {
            inner,
            client,
            miner,
        }
    }

    /// Propose a block.
    ///
    /// `inherent_providers` is the closure that produces the inherent data providers for
    /// the block (timestamp, epoch rotation, etc.).
    pub async fn propose(
        &mut self,
        parent_hash: <Block as BlockT>::Hash,
        parent_number: NumberFor<Block>,
        inherent_providers: impl sp_inherents::CreateInherentDataProviders<Block, ()> + 'static,
        inherent_digests: sp_runtime::Digest,
        max_duration: Duration,
        block_size_limit: Option<usize>,
    ) -> Result<Proposal<Block, sp_runtime::Digest>, sp_consensus::Error> {
        // 1. Pull VDF + PoW parameters from the runtime.
        let api = self.client.runtime_api();
        let seed = api
            .next_vdf_seed(parent_hash)
            .map_err(|e| sp_consensus::Error::ClientImport(e.to_string()))?;
        let vdf_bits = api
            .next_vdf_difficulty_bits(parent_hash)
            .map_err(|e| sp_consensus::Error::ClientImport(e.to_string()))?;
        let pow_target = api
            .pow_target(parent_hash)
            .map_err(|e| sp_consensus::Error::ClientImport(e.to_string()))?;
        drop(api);

        // 2. Update the miner's parameters.
        let vdf_difficulty = VdfDifficulty::new(vdf_bits);
        {
            let mut miner = self.miner.lock().await;
            miner.update(vdf_difficulty, pow_target);
        }

        // 3. Mine (blocking).
        let miner = self.miner.clone();
        let mine_result: MineResult = {
            let parent_hash_seed = seed;
            tokio::task::spawn_blocking(move || {
                let miner = miner.blocking_lock();
                miner
                    .mine(parent_hash_seed)
                    .expect("mining must succeed before proposal")
            })
            .await
            .map_err(|e| sp_consensus::Error::ClientImport(format!("miner join: {e}")))?
        };

        // 4. Build the rest of the block via the basic proposer.
        let mut proposal = self
            .inner
            .propose(
                parent_hash,
                parent_number,
                inherent_providers,
                inherent_digests,
                max_duration,
                block_size_limit,
            )
            .await?;

        // 5. Inject the SealingPreDigest into the block header's PreRuntime digest.
        let pallet_digest = pallet_ribo_pow::SealingPreDigest {
            vdf: mine_result.digest.vdf.clone(),
            pow_hash: mine_result.digest.pow_hash,
            sequencer: sp_runtime::AccountId32::from(mine_result.digest.sequencer),
        };
        let primitives_digest = convert_digest(&pallet_digest);
        proposal
            .block
            .header
            .digest_mut()
            .push(sp_runtime::generic::DigestItem::PreRuntime(
                RIBO_ENGINE_ID,
                primitives_digest.encode(),
            ));

        log::info!(
            target: "ribo-proposer",
            "Proposed block #{} with VDF+PoW ({} PoW iterations, {} us VDF)",
            parent_number.saturating_add(1u32.into()),
            mine_result.iterations,
            mine_result.vdf_duration_us,
        );

        Ok(proposal)
    }
}

/// Helper to build a `MinerConfig` from runtime parameters.
pub fn miner_config_from_runtime(seed: sp_core::H256, vdf_bits: u8, pow_target: U256) -> MinerConfig {
    let _ = seed; // seed is supplied at mine() time, not in the config
    MinerConfig {
        vdf_difficulty: VdfDifficulty::new(vdf_bits),
        pow_target,
        max_pow_iterations: 1_000_000,
    }
}

/// Drop glue so we can keep the `_ApiRef` import live without warnings.
#[allow(dead_code)]
fn _api_ref_glue<'a, B: BlockT>(_r: ApiRef<'a, B>) {}
