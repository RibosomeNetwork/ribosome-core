.PHONY: init build test run dev purge benchmark fmt lint clean

RUST_TOOLCHAIN ?= stable
TARGET ?= release
BIN     = target/$(TARGET)/ribo-node

init:
	@echo ">>> Installing Rust toolchain ($(RUST_TOOLCHAIN))"
	rustup default $(RUST_TOOLCHAIN)
	rustup update
	rustup component add rust-src --toolchain $(RUST_TOOLCHAIN)
	@echo ">>> Adding wasm32 target (for runtime)"
	rustup target add wasm32-unknown-unknown --toolchain $(RUST_TOOLCHAIN)
	@echo ">>> Installing cargo-contract (optional, for zkVM proof tooling)"
	cargo install --locked cargo-contract || true

build:
	@echo ">>> Building RIBO node ($(TARGET))"
ifeq ($(TARGET),release)
	cargo build --release
else
	cargo build
endif

wasm:
	@echo ">>> Building runtime wasm blob"
	cargo build -p ribo-runtime --release --target wasm32-unknown-unknown

test:
	@echo ">>> Running workspace tests"
	cargo test --workspace --exclude ribo-node -- --nocapture

dev: build
	./$(BIN) --dev --tmp

run: build
	./$(BIN) --chain=local --alice --tmp --ws-external

purge: build
	./$(BIN) purge-chain --dev

benchmark: build
	@echo ">>> Benchmarking pallet-ribo"
	./$(BIN) benchmark pallet \
		--chain dev \
		--pallet pallet_ribo \
		--extrinsic '*' \
		--steps 20 \
		--repeat 50 \
		--output pallets/ribo/src/weights.rs \
		--template pallets/ribo/weight-template.hbs

fmt:
	cargo fmt --all

lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings

clean:
	cargo clean
