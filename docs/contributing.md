# Contributing to RIBO

Thank you for your interest in contributing to RIBO! This document describes the
development workflow.

## 1. Development environment

### Prerequisites

- Rust 1.78+ (use [rustup](https://rustup.rs))
- `clang`, `cmake`, `pkg-config`, `libssl-dev`, `protobuf-compiler`
- Linux / macOS recommended

### Setup

```bash
git clone https://github.com/ribo-chain/ribo
cd ribo
make init
```

This installs the Rust toolchain, the `wasm32-unknown-unknown` target, and `cargo-contract`
(for the zkVM proof tooling, optional).

## 2. Building

```bash
make build         # release build of the node
make wasm          # build the runtime wasm blob
make test          # workspace tests (excluding the node binary)
```

## 3. Running

```bash
make dev           # single-node dev chain with instant finality
make run           # two-node local testnet (Alice)
```

Open `https://polkadot.js.org/apps` and connect to `ws://127.0.0.1:9944`.

## 4. Code style

- Run `make fmt` before every commit.
- Run `make lint` (clippy + fmt check) before opening a PR.
- Follow the [Rust API guidelines][api-guidelines].
- Document every public item with `///`.
- Use `#![warn(missing_docs)]` at the crate root.

[api-guidelines]: https://rust-lang.github.io/api-guidelines/

## 5. Tests

- Every pallet has a `tests.rs` module with unit tests.
- Use `new_test_ext()` to construct a mock externalities environment.
- Test the happy path *and* every error path.
- For benchmarks, use the `benchmarking.rs` module and run `make benchmark` to regenerate
  weights.

## 6. Commit messages

Follow the [Conventional Commits][conventional-commits] specification:

```
<type>(<scope>): <description>

[optional body]

[optional footer]
```

Types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `chore`, `ci`.

[conventional-commits]: https://www.conventionalcommits.org/

## 7. Pull requests

- Open a PR against `main`.
- Fill in the PR template (link to issue, description, testing checklist).
- Request review from at least one maintainer.
- CI must pass: `make lint`, `make test`, `make wasm`.
- Squash-merge on approval.

## 8. Security disclosures

If you discover a security vulnerability, please email `security@ribo-chain.example` *before*
opening a public issue. We will acknowledge within 48 hours and aim to ship a fix within
90 days.

## 9. License

By contributing, you agree that your contributions will be licensed under the
GPL-3.0-only license.
