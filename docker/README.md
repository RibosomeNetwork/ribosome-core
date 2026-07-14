# RIBO Docker

Docker images and `docker-compose` configuration for the RIBO node.

## Quick start

```bash
# Build the image and bring up a 2-node local testnet.
docker-compose -f docker/docker-compose.yml up -d

# Tail Alice's logs.
docker-compose -f docker/docker-compose.yml logs -f alice

# Connect polkadot.js to ws://127.0.0.1:9944 (Alice) or ws://127.0.0.1:9945 (Bob).

# Stop.
docker-compose -f docker/docker-compose.yml down
```

## Image

The image is built via a multi-stage `Dockerfile`:

- **Stage 1** (`rust:1.78-slim`): installs clang + cmake + libssl-dev + protobuf-compiler,
  adds the `wasm32-unknown-unknown` target, and builds the node in release mode.
- **Stage 2** (`debian:bookworm-slim`): copies just the `ribo-node` binary into a slim
  image with `libssl3` and `ca-certificates`.

The resulting image is ~150 MB.

## Compose configuration

The compose file brings up two services:

| Service | Container | Ports | Role |
|---|---|---|---|
| `alice` | `ribo-alice` | 30333 (P2P), 9933 (RPC), 9944 (WS) | Sudo + initial authority |
| `bob` | `ribo-bob` | 30334 (P2P), 9934 (RPC), 9945 (WS) | Second authority |

Both run `--ribo-consensus=aura` by default. To run them in manual-seal mode (where
blocks are produced by VDF + PoW instead of Aura's slot leader), change the
`--ribo-consensus` flag in the compose file to `manual-seal`:

```yaml
- --ribo-consensus=manual-seal
- --ribo-block-period-ms=6000
```

## Persistence

Each node's chain data is stored in a named volume (`alice-data`, `bob-data`). To
reset the chain:

```bash
docker-compose -f docker/docker-compose.yml down -v
```

The `-v` flag removes the volumes.

## Building only

To build the image without starting the containers:

```bash
docker build -t ribo-node:latest -f docker/Dockerfile .
```

Then run a single dev chain:

```bash
docker run --rm -p 9944:9944 ribo-node:latest --dev --tmp --ws-external
```

## Custom chain specs

To use a custom chain spec, mount it into the container and pass the path:

```bash
docker run --rm -p 9944:9944 \
    -v $(pwd)/my-chain-spec.json:/chain-spec.json \
    ribo-node:latest --chain=/chain-spec.json --ws-external
```

## Telemetry

To enable Substrate telemetry:

```bash
docker run --rm ribo-node:latest \
    --telemetry-url 'wss://telemetry.polkadot.io/submit/ 0' \
    --dev --tmp
```
