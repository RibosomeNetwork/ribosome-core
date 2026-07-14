# RIBO Security Model

This document describes the threat model of the RIBO blockchain and how the BC-UPoW
protocol defends against each class of attack. Section numbers refer to §6 of the
whitepaper.

## 1. Threat model

We assume an attacker with:

- An oracle that can generate valid RNA solutions **instantly** (i.e. the useful problem's
  hardness is broken).
- A large number of public keys (Sybil capability).
- A meaningful fraction of the network's hash rate and VDF hardware.

We do **not** assume the attacker can:

- Break the underlying VDF (Wesolowski class-group assumption).
- Break the zkVM soundness.
- Censor transactions indefinitely (a 50 %+ stake / hash attack is out of scope; we only
  defend against the *useful-work-specific* attacks).

## 2. Stockpiling and pre-computation attacks (§6.1)

**Attack.** The attacker stockpiles many solutions for later submission, causing a period
of reduced network difficulty.

**Defence.** Every submission is bound to the current epoch's beacon, which is derived from
the last `BeaconWindow = 64` block headers. Solutions computed before the beacon became
known are invalid — their `beacon_value` field cannot match.

```rust
if submission.beacon_value != current_beacon.value {
    return Err(Error::BeaconMismatch);
}
```

## 3. Cross-epoch hoarding (§6.2)

**Attack.** The attacker hoards valid solutions for one period and submits them at the
start of the next period to cause unexpectedly low difficulty.

**Defence.** Same as §6.1 — the beacon rotates every epoch, so the attacker's solutions
become invalid the moment the epoch rotates. Within an epoch, delaying submission only
reduces the total discount the attacker can claim (because `δ` is concave: every additional
submission has a smaller marginal effect).

## 4. Sybil submissions and the discount curve (§6.3)

**Attack.** The attacker generates unlimited new public keys to submit solutions and
increase `k` beyond the contributions of other solvers.

**Defence.** The discount function `δ(k) = min(δ_max, α · √k)` is *concave* — the increase
in discount follows `√k`, not `k`.

Generating a valid zkVM proof requires at least `c_min` cycles. So even if the attacker has
a computational oracle that can generate valid solutions instantly, they must still spend
real resources generating proofs to increase `k`. And because each proof increases the
discount by a *strictly decreasing* amount (`Δδ_j = α · (√j − √(j − 1))`), the attacker is
severely limited in their ability to drive up the global discount before the epoch ends.

The per-key contribution cap (`key_contribution_bps = 1 %`) provides a secondary defence
by limiting how much any single submitter key can contribute to `k` within an epoch.

## 5. Ledger security independence (§7)

**Property.** The foundational security of the consensus layer must remain wholly invariant
to, and independent of, the throughput, efficiency, or computational optimizations
achieved within the useful work layer.

**Defence.** The VDF floor is *unchanged* by the discount — sequencers always evaluate the
full `2^t` sequential squarings. Only the PoW target is loosened, and the loosening is
capped at `δ_max`. At the launch setting of `δ_max = 0`, the discount is exactly zero and
the protocol reduces to vanilla VDF + PoW.

If an exogenous breakthrough in RNA folding algorithms or hardware acceleration drastically
lowers the cost of finding solutions to `U`, the protocol's safety is preserved: the
discount cannot exceed `δ_max` regardless of how high `k` becomes.

## 6. Data availability binding (§3)

**Attack.** A solver tries to claim a reward without actually publishing the plaintext RNA
sequence (so the public commons is empty).

**Defence.** The verification relation exposes `H(w)` as a public input. The runtime
recomputes `H(w_plaintext)` from the published sequence and compares:

```rust
let h_w = submission.discovered_seq.commitment();
ensure!(h_w == submission.sequence_hash, Error::SequenceHashMismatch);
```

If the sequence is missing, hidden, or mismatched, the submission is rejected.

## 7. Pre-image resistance of the hash function

The cryptographic binding of `H(w)` requires a collision-resistant hash function. RIBO
uses SHA-256 for sequence commitments (see `primitives/src/rna.rs`) and Keccak-256 for
submission IDs. Both are widely deployed and well-studied.

## 8. Signature scheme

Solver signatures use `sr25519` (Schnorr over Ristretto). The signature is verified
against the submitter's declared public key before any other check:

```rust
if !submission.verify_signature() {
    return Err(Error::BadSignature);
}
```

## 9. zkVM soundness

The protocol's soundness *depends* on the soundness of the underlying zkVM. The runtime
abstracts over this via the `ZkVerifier` trait; a real deployment must use an audited zkVM
(SP1, RISC Zero, Jolt, …) and an audited circuit for the RNA verifier program.

> ⚠️ **Reference implementation warning**: the `MockZkVerifier` in
> `primitives/src/zkvm.rs` is **not cryptographically sound**. It exists solely so the
> dev chain can produce blocks without a real zkVM dependency. It MUST NOT be used in any
> real deployment.

## 10. What this codebase does NOT defend against

- **51 % hash attacks** — out of scope; the same attack surface as any PoW chain.
- **Long-range attacks on Aura** — out of scope; Aura is a stop-gap until the full VDF-PoW
  consensus is integrated.
- **Network-level censorship** — out of scope.
- **Smart-contract bugs** — RIBO does not have a smart-contract layer (yet).
- **Bug in the RNA verifier program** — if the canonical verifier has a bug that lets it
  accept nonsense sequences, the public commons will be polluted but the ledger security
  is unaffected (because of the bounded discount).
