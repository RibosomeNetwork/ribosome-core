//! Protocol-wide tunables.
//!
//! These mirror Table 2 of the RIBO whitepaper. They are *defaults*; the runtime can override
//! them at genesis through `pallet-ribo`'s genesis config, and update them via governance
//! (`set_discount_params`).

/// Maximum discount factor `δ_max`.
///
/// **Deployment safety:** the protocol launches with `δ_max = 0` (no discount). The cap of
/// 15 % is the *target* long-run value that can be ratcheted up via a multi-step governance
/// upgrade once sufficient empirical data about submission behaviour has been collected.
pub const DEFAULT_MAX_DISCOUNT_BASIS_POINTS: u16 = 0; // 0 % at launch
pub const TARGET_MAX_DISCOUNT_BASIS_POINTS: u16 = 1_500; // 15 % target

/// Scaling constant `α` in `δ(k) = min(δ_max, α·√k)`.
pub const DEFAULT_ALPHA_BASIS_POINTS_PER_SQRT_K: u64 = 15; // 0.0015 = 15 bps per √k

/// Saturation point `k_sat`: the number of unique submissions required to reach the discount
/// cap.
pub const DEFAULT_K_SAT: u32 = 10_000;

/// Maximum fraction of an epoch's submissions that may come from a single submitter key.
/// Expressed in basis points (1 % = 100 bps).
pub const DEFAULT_KEY_CONTRIBUTION_BPS: u16 = 100; // 1 %

/// Epoch length in blocks. ~1 week at 5-minute blocks.
pub const DEFAULT_EPOCH_LENGTH: u32 = 2_016;

/// Target block time in milliseconds.
pub const TARGET_BLOCK_TIME_MILLIS: u64 = 5 * 60 * 1_000; // 5 minutes

/// Number of recent block headers hashed into the epoch beacon.
pub const BEACON_WINDOW_BLOCKS: u32 = 64;

/// Minimum cycle boundary `c_min` for a zkVM proof to be admissible.
pub const DEFAULT_MIN_CYCLE_BOUND: u64 = 100_000_000; // 1e8 cycles

/// Initial VDF difficulty (number of sequential Squaring iterations, log2).
pub const DEFAULT_VDF_DIFFICULTY_BITS: u8 = 22;

/// Initial PoW target (1 / target). Higher = harder.
pub const DEFAULT_POW_TARGET_BITS: u8 = 16;
