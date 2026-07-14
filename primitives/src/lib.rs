//! RIBO shared primitives.
//!
//! This crate exposes the types and traits shared by the runtime, the pallets, and the
//! client. Nothing in here depends on `frame-system` or any specific pallet; it is the
//! neutral ground where the *protocol* is formalised.
//!
//! # Overview
//!
//! - [`discount`] — the bounded discount function `δ(k) = min(δ_max, α·√k)`.
//! - [`beacon`]   — epoch beacon derivation from a window of recent block headers.
//! - [`submission`] — the public payload a solver broadcasts (Table 1 of the paper).
//! - [`rna`]      — RNA sequence primitives (Σ = {A, C, G, U}).
//! - [`zkvm`]     — the pluggable `ZkVerifier` trait that abstracts over SP1 / RISC Zero /
//!   other succinct VMs.
//! - [`vdf`]      — the sequential-time baseline primitive interface.
//! - [`constants`] — protocol-wide tunables (`δ_max`, `α`, `k_sat`, epoch length, …).
//! - [`crypto`]   — key types for solvers and sequencers.

#![cfg_attr(not(feature = "std"), no_std)]

pub mod beacon;
pub mod constants;
pub mod crypto;
pub mod discount;
pub mod rna;
pub mod runtime_api;
pub mod submission;
pub mod vdf;
pub mod zkvm;
pub mod zkvm_dispatch;

pub use beacon::{Beacon, EpochIndex};
pub use constants::*;
pub use discount::{apply_discount, discount_curve, isqrt, marginal_delta, DiscountParams};
pub use rna::{RnaBase, RnaSequence};
pub use submission::{RiboSubmission, SubmissionId};
pub use zkvm::{ZkProof, ZkVerifier, ZkVerifierError};
pub use zkvm_dispatch::{ZkVerifierImpl, ZkVerifierKind};
