//! Chain spec for the RIBO node.

use ribo_primitives::{beacon::Beacon, discount::DiscountParams};
use ribo_runtime::{AccountId, WASM_BINARY};
use sc_chain_spec::{ChainSpecExtension, ChainType};
use sc_service::Properties;
use serde::{Deserialize, Serialize};
use sp_core::{sr25519, Pair, Public};
use sp_runtime::traits::{IdentifyAccount, Verify};

/// Specialised `ChainSpec` for the RIBO node.
pub type ChainSpec = sc_service::GenericChainSpec<Extensions>;

/// Extensions to the chain spec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ChainSpecExtension)]
#[serde(deny_unknown_fields)]
pub struct Extensions {
    /// The relay chain chain ID (unused in solo mode; kept for forward compatibility).
    pub relay_chain: String,
    /// The id of the para on the relay chain (unused in solo mode).
    pub para_id: u32,
}

/// Generate a crypto pair from seed.
pub fn get_from_seed<TPublic: Public>(seed: &str) -> <TPublic::Pair as Pair>::Public {
    TPublic::Pair::from_string(&format!("//{seed}"), None)
        .expect("static values are valid; qed")
        .public()
}

/// Generate an account ID from a seed.
pub fn get_account_id_from_seed<TPublic: Public>(seed: &str) -> AccountId
where
    <TPublic::Pair as Pair>::Public: Into<AccountId>,
{
    let public = get_from_seed::<TPublic>(seed);
    public.into()
}

/// Generate a session authority key.
pub fn authority_keys_from_seed(s: &str) -> AccountId {
    get_account_id_from_seed::<sr25519::Public>(s)
}

/// Development config (single validator, instant finality).
pub fn development_config() -> Result<ChainSpec, String> {
    let wasm_binary = WASM_BINARY.ok_or_else(|| "WASM binary not available".to_string())?;
    Ok(ChainSpec::builder(wasm_binary, Default::default())
        .with_name("RIBO Development")
        .with_id("dev")
        .with_chain_type(ChainType::Development)
        .with_genesis_config_patch(testnet_genesis(
            vec![authority_keys_from_seed("Alice")],
            get_account_id_from_seed::<sr25519::Public>("Alice"),
            vec![
                get_account_id_from_seed::<sr25519::Public>("Alice"),
                get_account_id_from_seed::<sr25519::Public>("Bob"),
            ],
            DiscountParams::launch_default(),
            ribo_primitives::constants::DEFAULT_VDF_DIFFICULTY_BITS,
        ))
        .with_properties(system_properties())
        .build())
}

/// Local testnet config (two validators).
pub fn local_config() -> Result<ChainSpec, String> {
    let wasm_binary = WASM_BINARY.ok_or_else(|| "WASM binary not available".to_string())?;
    Ok(ChainSpec::builder(wasm_binary, Default::default())
        .with_name("RIBO Local Testnet")
        .with_id("local")
        .with_chain_type(ChainType::Local)
        .with_genesis_config_patch(testnet_genesis(
            vec![
                authority_keys_from_seed("Alice"),
                authority_keys_from_seed("Bob"),
            ],
            get_account_id_from_seed::<sr25519::Public>("Alice"),
            vec![
                get_account_id_from_seed::<sr25519::Public>("Alice"),
                get_account_id_from_seed::<sr25519::Public>("Bob"),
                get_account_id_from_seed::<sr25519::Public>("Charlie"),
                get_account_id_from_seed::<sr25519::Public>("Dave"),
            ],
            DiscountParams::launch_default(),
            ribo_primitives::constants::DEFAULT_VDF_DIFFICULTY_BITS,
        ))
        .with_properties(system_properties())
        .build())
}

/// Public testnet config.
pub fn testnet_config() -> Result<ChainSpec, String> {
    let wasm_binary = WASM_BINARY.ok_or_else(|| "WASM binary not available".to_string())?;
    Ok(ChainSpec::builder(wasm_binary, Default::default())
        .with_name("RIBO Testnet")
        .with_id("testnet")
        .with_chain_type(ChainType::Live)
        .with_genesis_config_patch(testnet_genesis(
            vec![authority_keys_from_seed("Alice")],
            get_account_id_from_seed::<sr25519::Public>("Alice"),
            vec![get_account_id_from_seed::<sr25519::Public>("Alice")],
            DiscountParams::launch_default(),
            ribo_primitives::constants::DEFAULT_VDF_DIFFICULTY_BITS,
        ))
        .with_properties(system_properties())
        .build())
}

/// Helper to produce the genesis config patch.
fn testnet_genesis(
    council_members: Vec<AccountId>,
    root_key: AccountId,
    endowed_accounts: Vec<AccountId>,
    discount_params: DiscountParams,
    vdf_difficulty_bits: u8,
) -> serde_json::Value {
    let initial_beacon = Beacon::derive(0, &[]);
    serde_json::json!({
        "balances": {
            "balances": endowed_accounts
                .iter()
                .cloned()
                .map(|k| (k, 1u128 << 60))
                .collect::<Vec<_>>(),
        },
        "sudo": { "key": root_key.clone() },
        "council": {
            "members": council_members,
            "phantom": null,
        },
        "ribo": {
            "discount_params": discount_params,
            "program_id": "0x0000000000000000000000000000000000000000000000000000000000000001",
            "initial_beacon": initial_beacon,
            "zk_verifier_kind": "Mock"
        },
        "vdfFloor": {
            "initial_difficulty_bits": vdf_difficulty_bits,
        }
    })
}

fn system_properties() -> Properties {
    let mut properties = Properties::new();
    properties.insert("ss58Format".into(), 42.into());
    properties.insert("tokenSymbol".into(), "RIBO".into());
    properties.insert("tokenDecimals".into(), 12.into());
    properties
}
