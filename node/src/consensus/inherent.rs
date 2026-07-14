//! `InherentDataProvider` for RIBO epoch rotation.
//!
//! At each block, the consensus layer queries this provider for inherent data. If the
//! current block number is a multiple of `EpochLength`, the provider inserts a `true`
//! flag under the RIBO inherent identifier, which causes `pallet_ribo::rotate_epoch` to
//! be called as an inherent extrinsic.

use async_trait::async_trait;
use ribo_primitives::beacon::EpochIndex;
use sp_inherents::{InherentData, InherentIdentifier, ProvideInherentData};

/// The inherent identifier used to signal epoch rotation.
///
/// Mirrors `pallet_ribo::Pallet::INHERENT_IDENTIFIER`.
pub const RIBO_EPOCH_INHERENT_ID: InherentIdentifier = *b"riboepoh";

/// Provider that signals "rotate the epoch now" when the block number crosses an epoch
/// boundary.
pub struct EpochRotationInherentDataProvider {
    /// Set to `Some(true)` to force an epoch rotation in the next block, `Some(false)`
    /// to suppress it, `None` to auto-detect from the block number.
    pub force: Option<bool>,
    /// The current block number (used for auto-detect).
    pub block_number: u32,
    /// The epoch length in blocks.
    pub epoch_length: u32,
}

impl EpochRotationInherentDataProvider {
    /// Returns `true` if the current block is at an epoch boundary.
    pub fn should_rotate(&self) -> bool {
        if let Some(force) = self.force {
            return force;
        }
        if self.epoch_length == 0 {
            return false;
        }
        self.block_number % self.epoch_length == 0
    }

    /// Returns the epoch index that the current block belongs to.
    pub fn current_epoch(&self) -> EpochIndex {
        if self.epoch_length == 0 {
            return 0;
        }
        self.block_number / self.epoch_length
    }
}

#[async_trait]
impl ProvideInherentData for EpochRotationInherentDataProvider {
    async fn create_inherent_data(&self) -> Result<InherentData, sp_inherents::Error> {
        let mut data = InherentData::new();
        let flag: bool = self.should_rotate();
        log::debug!(
            target: "ribo-consensus",
            "EpochRotationInherentDataProvider: block={} epoch={} rotate={}",
            self.block_number,
            self.current_epoch(),
            flag
        );
        data.put_data(RIBO_EPOCH_INHERENT_ID, &flag)?;
        Ok(data)
    }

    async fn try_to_register_default_inherent_data(&self) -> Result<(), sp_inherents::Error> {
        // We have no default at this level; the runtime's `ProvideInherent` will only
        // emit `rotate_epoch` if our provider explicitly sets the flag.
        Ok(())
    }
}
