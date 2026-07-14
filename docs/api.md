# RIBO RPC API Reference

This document describes the JSON-RPC methods exposed by the RIBO node.

## Standard Substrate RPCs

RIBO inherits the standard Substrate RPCs:

- `system_*` (e.g. `system_chain`, `system_name`, `system_version`, `system_health`,
  `system_peers`, `system_networkState`, `system_nodeRoles`).
- `state_*` (e.g. `state_getRuntimeVersion`, `state_getStorage`, `state_getStorageHash`,
  `state_getStorageSize`, `state_call`, `state_getKeysPaged`, `state_getMetadata`,
  `state_subscribeRuntimeVersion`, `state_subscribeStorage`).
- `chain_*` (e.g. `chain_getBlock`, `chain_getBlockHash`, `chain_getFinalizedHead`,
  `chain_getHead`, `chain_subscribeAllHeads`, `chain_subscribeNewHeads`,
  `chain_subscribeFinalizedHeads`).
- `author_*` (e.g. `author_submitExtrinsic`, `author_pendingExtrinsics`,
  `author_insertKey`, `author_hasSessionKeys`, `author_rotateKeys`).
- `payment_*` (e.g. `payment_queryInfo`, `payment_queryFeeDetails`).

These are provided by `substrate-frame-rpc-system` and
`pallet-transaction-payment-rpc`.

## RIBO-specific RPCs

The RIBO node exposes a `ribo_*` JSON-RPC namespace implemented in
`node/src/rpc.rs`. All methods query the runtime at the best block.

### `ribo_currentEpoch`

Get the current epoch index.

**Parameters:** none.

**Returns:** `u32` — the current epoch index (0-indexed, monotonically increasing).

**Example:**
```bash
curl -X POST http://localhost:9933 \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"ribo_currentEpoch","params":[]}'
```

```json
{"jsonrpc":"2.0","id":1,"result":0}
```

### `ribo_currentBeacon`

Get the beacon value bound to the current epoch.

**Parameters:** none.

**Returns:** `{ epoch: u32, value: H256 }`.

### `ribo_currentDiscountBps`

Get the current discount factor `δ(k_e)` in basis points (0..=10_000).

**Parameters:** none.

**Returns:** `u16`.

**Example:** `0` at launch (no submissions yet), `15` after 1 submission (with
`α = 15 bps per √k`), capped at `δ_max` (default 1500 = 15%).

### `ribo_currentEffectiveCostBps`

Get the current effective-cost multiplier `(1 − δ(k_e))` in basis points.

**Parameters:** none.

**Returns:** `u16`. `10000` means no discount; `8500` means 15% discount (the cap).

### `ribo_epochSolutionCount`

Get the number of submissions accepted in a given epoch.

**Parameters:**
1. `epoch: u32` — the epoch index.

**Returns:** `u32`.

### `ribo_discountParams`

Get the active discount curve parameters.

**Parameters:** none.

**Returns:**
```json
{
  "max_discount_bps": 0,
  "alpha_bps": 15,
  "k_sat": 10000,
  "key_contribution_bps": 100
}
```

### `ribo_programId`

Get the hash of the canonical RNA verifier binary.

**Parameters:** none.

**Returns:** `H256`.

### `ribo_totalSequences`

Get the total number of RNA sequences ever stored on-chain.

**Parameters:** none.

**Returns:** `u64`.

### `ribo_getSequence`

Look up a previously-submitted sequence by its index in the public ledger.

**Parameters:**
1. `index: u64` — the sequence index.

**Returns:** `null` if not found, otherwise:
```json
{
  "length": 64,
  "packed": "0x..."
}
```

### `ribo_vdfDifficultyBits`

Get the active VDF difficulty (in bits, `2^t` squarings).

**Parameters:** none.

**Returns:** `u8`.

### `ribo_powTarget`

Get the active PoW target threshold (lower = harder).

**Parameters:** none.

**Returns:** `U256` (hex-encoded).

### `ribo_nextMarginalDelta`

Get the marginal contribution (in bps) of the next submission by a given account.

**Parameters:**
1. `who: AccountId` — the SS58 address of the submitter.

**Returns:** `u16`. This is `α · (√(j+1) − √j)` where `j` is the submitter's current
contribution count.

## polkadot.js integration

All `ribo_*` methods are available in polkadot.js via **Developer** → **Settings** →
**RPC**:

1. Open polkadot.js → **Settings** → **Developer**.
2. Under **RPC**, add a new entry:
   ```json
   {
     "ribo": {
       "currentEpoch": "u32",
       "currentBeacon": {"epoch": "u32", "value": "H256"},
       "currentDiscountBps": "u16",
       "currentEffectiveCostBps": "u16",
       "epochSolutionCount": "u32",
       "discountParams": {
         "max_discount_bps": "u16",
         "alpha_bps": "u64",
         "k_sat": "u32",
         "key_contribution_bps": "u16"
       },
       "programId": "H256",
       "totalSequences": "u64",
       "getSequence": {
         "length": "u16",
         "packed": "Vec<u8>"
       },
       "vdfDifficultyBits": "u8",
       "powTarget": "U256",
       "nextMarginalDelta": "u16"
     }
   }
   ```
3. Save. The methods now appear under **Developer** → **RPC** → **ribo**.

## Errors

All RIBO RPC methods return standard JSON-RPC error objects on failure:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "error": {
    "code": -32603,
    "message": "runtime error: ..."
  }
}
```

Common error codes:

- `-32603`: runtime API error (e.g. storage read failed).
- `-32000`: server error (e.g. node is not an authority).

## WebSocket subscriptions

RIBO doesn't yet expose any RIBO-specific subscriptions. Use the standard Substrate
subscriptions (`state_subscribeStorage`, `chain_subscribeNewHeads`) to react to
state changes.

## Type metadata

The runtime exposes full type metadata via `state_getMetadata`. Use this to
construct typed extrinsics in polkadot.js or via `@polkadot/api`:

```javascript
const { ApiPromise, WsProvider } = require('@polkadot/api');
const api = await ApiPromise.create({
  provider: new WsProvider('ws://localhost:9944'),
});

// Read the current discount.
const discountBps = await api.rpc.ribo.currentDiscountBps();
console.log('Current discount:', discountBps.toNumber(), 'bps');

// Submit a solution.
const tx = api.tx.ribo.submitSolution(submission);
await tx.signAndSend(alice, (status) => {
  console.log('Status:', status.type);
});
```
