#!/usr/bin/env python3
"""
Generate a real RSA modulus for the RIBO dev-chain VDF.

This script generates two safe primes p and q, computes N = p * q, and writes
the hex representation of N to primitives/src/dev_rsa_modulus_hex.txt.

**IMPORTANT**: The resulting modulus is *not* secure for production use, because the
factorisation (p, q) is known to whoever runs this script (and may be recoverable from
the random state). For production, use a multi-party ceremony (e.g. chia-vdf's
class-group ceremony) where no single party knows the factorisation.

Usage:
    python3 scripts/generate_rsa_modulus.py                  # 1024-bit primes (default, slow)
    RIBO_RSA_BITS=256 python3 scripts/generate_rsa_modulus.py  # 256-bit primes (fast, dev only)
    RIBO_RSA_BITS=512 python3 scripts/generate_rsa_modulus.py  # 512-bit primes (medium)
"""

import secrets
import sys
from pathlib import Path


def miller_rabin(n: int, k: int = 40) -> bool:
    """Miller-Rabin primality test."""
    if n < 2:
        return False
    if n == 2 or n == 3:
        return True
    if n % 2 == 0:
        return False

    # Write n-1 as 2^r * d with d odd.
    r, d = 0, n - 1
    while d % 2 == 0:
        r += 1
        d //= 2

    # Run k rounds.
    for _ in range(k):
        a = secrets.randbelow(n - 3) + 2
        x = pow(a, d, n)
        if x == 1 or x == n - 1:
            continue
        for _ in range(r - 1):
            x = pow(x, 2, n)
            if x == n - 1:
                break
        else:
            return False
    return True


def generate_safe_prime(bits: int) -> int:
    """Generate a safe prime p = 2q + 1 where q is also prime."""
    while True:
        # Generate a random odd q of `bits - 1` bits.
        q = secrets.randbits(bits - 1) | (1 << (bits - 2)) | 1
        if not miller_rabin(q):
            continue
        p = 2 * q + 1
        if p.bit_length() == bits and miller_rabin(p):
            return p


def main() -> int:
    import os
    bits_per_prime = int(os.environ.get("RIBO_RSA_BITS", "1024"))
    print(f"Generating {bits_per_prime}-bit safe prime p...", file=sys.stderr)
    p = generate_safe_prime(bits_per_prime)
    print(f"  p = {hex(p)[:32]}... ({p.bit_length()} bits)", file=sys.stderr)

    print(f"Generating {bits_per_prime}-bit safe prime q...", file=sys.stderr)
    q = generate_safe_prime(bits_per_prime)
    print(f"  q = {hex(q)[:32]}... ({q.bit_length()} bits)", file=sys.stderr)

    if p == q:
        print("  p == q, regenerating q...", file=sys.stderr)
        q = generate_safe_prime(bits_per_prime)

    n = p * q
    print(f"\nN = p * q", file=sys.stderr)
    print(f"  N.bit_length() = {n.bit_length()}", file=sys.stderr)
    print(f"  N (hex, first 32 chars) = {hex(n)[:32]}...", file=sys.stderr)

    # Format as wrapped hex (64 chars per line, no leading 0x).
    hex_str = format(n, "x")
    if len(hex_str) % 2 != 0:
        hex_str = "0" + hex_str

    wrapped = "\n".join(hex_str[i:i + 64] for i in range(0, len(hex_str), 64))
    wrapped += "\n"

    out_path = Path(__file__).parent.parent / "primitives" / "src" / "dev_rsa_modulus_hex.txt"
    print(f"\nWriting to {out_path}", file=sys.stderr)
    out_path.write_text(wrapped)

    print(f"\nDone. Modulus is {n.bit_length()} bits ({len(hex_str)} hex chars).", file=sys.stderr)
    print(
        "WARNING: This modulus is NOT secure for production. The factorisation (p, q) is",
        file=sys.stderr,
    )
    print(
        "known to whoever ran this script. Use a multi-party ceremony for production.",
        file=sys.stderr,
    )

    # Save (p, q) to a separate file (NOT shipped with the repo) so the deployer can
    # use them for fast evaluation if desired.
    secrets_path = Path(__file__).parent.parent / ".dev_rsa_factors.json"
    import json
    secrets_path.write_text(json.dumps({"p": hex(p), "q": hex(q)}, indent=2))
    print(f"\nFactors written to {secrets_path} (do NOT commit).", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
