# RIBO node — multi-stage build.
#
# Stage 1: build the node binary in a Rust image.
# Stage 2: copy the binary into a slim Debian image for runtime.

FROM rust:1.78-slim AS builder

# Install substrate build prerequisites.
RUN apt-get update && apt-get install -y \
    clang \
    cmake \
    pkg-config \
    libssl-dev \
    protobuf-compiler \
    git \
    && rm -rf /var/lib/apt/lists/*

# Install the wasm32 target.
RUN rustup target add wasm32-unknown-unknown

WORKDIR /build

# Copy the entire workspace.
COPY . .

# Build the node in release mode.
RUN cargo build --release -p ribo-node

# --- runtime stage ---

FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

# Copy the node binary.
COPY --from=builder /build/target/release/ribo-node /usr/local/bin/ribo-node

# Expose P2P + RPC + WS ports.
EXPOSE 30333 9933 9944

# Default entrypoint. Override via `docker run` args.
ENTRYPOINT ["/usr/local/bin/ribo-node"]
