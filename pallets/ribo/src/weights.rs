//! Auto-generated weights for `pallet-ribo`.
//!
//! These are conservative placeholder weights. Run `make benchmark` to regenerate against
//! your hardware.

use frame_support::{traits::Get, weights::{Weight, constants::RocksDbWeight}};
use sp_std::marker::PhantomData;

/// Weight info for `pallet-ribo`. Replace with benchmarked numbers when available.
pub struct WeightInfo<T>(PhantomData<T>);

impl<T: frame_system::Config> crate::WeightInfo for WeightInfo<T> {
    /// Approximate cost of `submit_solution`: signature verify + zkVM verify (mocked) +
    /// sequence hash + 4 storage writes.
    fn submit_solution() -> Weight {
        Weight::from_parts(2_500_000, 0)
            .saturating_add(T::DbWeight::get().reads(5))
            .saturating_add(T::DbWeight::get().writes(4))
    }

    fn set_discount_params() -> Weight {
        Weight::from_parts(20_000, 0)
            .saturating_add(T::DbWeight::get().reads(1))
            .saturating_add(T::DbWeight::get().writes(1))
    }

    fn set_program_id() -> Weight {
        Weight::from_parts(20_000, 0)
            .saturating_add(T::DbWeight::get().reads(1))
            .saturating_add(T::DbWeight::get().writes(1))
    }

    fn set_zk_verifier_kind() -> Weight {
        Weight::from_parts(20_000, 0)
            .saturating_add(T::DbWeight::get().reads(1))
            .saturating_add(T::DbWeight::get().writes(1))
    }

    fn rotate_epoch() -> Weight {
        Weight::from_parts(150_000, 0)
            .saturating_add(T::DbWeight::get().reads(65))  // 64-block beacon window
            .saturating_add(T::DbWeight::get().writes(3))
    }
}
