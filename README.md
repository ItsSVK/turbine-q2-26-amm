# Turbine Q2 2026 — Automated Market Maker (AMM)

A constant-product AMM (xy = k) built from scratch on Solana using the [Anchor](https://www.anchor-lang.com/) framework.
The program supports Token Program and Token-2022 mints (with extension allow-listing), proportional liquidity management, per-position fee accumulation, and fully-guarded admin controls.

---

## Table of Contents

- [Overview](#overview)
- [Architecture](#architecture)
- [Instructions](#instructions)
- [Math & Curve](#math--curve)
- [Error Codes](#error-codes)
- [Account Derivation](#account-derivation)
- [Building & Testing](#building--testing)
- [Test Results](#test-results)
- [Project Layout](#project-layout)

---

## Overview

| Property | Value |
|---|---|
| Program ID | `FaVPh3ms8neZoFjHHueM7EyD3VEmsD1dhAT7EFfeWpbs` |
| Framework | Anchor (Rust) |
| Curve | Constant Product (xy = k) |
| Token support | SPL Token & Token-2022 (safe extensions only) |
| Fee precision | Basis points (0 – 9 999) |
| Liquidity tracking | Per-position `Position` accounts |
| Fee distribution | Global fee-growth accumulators (Uniswap v3 style) |

---

## Architecture

```
turbine-q2-26-amm/
├── programs/turbine-q2-26-amm/
│   └── src/
│       ├── lib.rs               # Program entry-points
│       ├── constants.rs         # Seeds & PRECISION constant
│       ├── error.rs             # AmmError enum
│       ├── state.rs             # Config & Position accounts
│       ├── instructions.rs      # Re-exports all instruction modules
│       ├── instructions/
│       │   ├── init.rs          # initialize — create pool
│       │   ├── deposit.rs       # deposit — add liquidity
│       │   ├── withdraw.rs      # withdraw — remove liquidity + fees
│       │   ├── swap.rs          # swap — trade token A ↔ B
│       │   ├── collect_fees.rs  # collect_fees — harvest accrued fees
│       │   └── admin.rs         # set_locked / set_fee / set_authority
│       └── utils/
│           └── cpmm.rs          # Pure-Rust curve math + unit tests
└── assets/
    ├── amm-test-1.png
    └── amm-test-2.png
```

### On-chain Accounts

#### `Config` (PDA)
Seeds: `["config", seed.to_le_bytes()]`

Stores pool-level state: the two mint addresses, trading fee, locked flag, reserve balances, total liquidity shares, and the two fee-growth accumulators.

```
seed: u64            — unique pool identifier
authority: Option<Pubkey>   — optional admin (None = permissionless)
mint_a / mint_b: Pubkey
fee: u16             — fee in basis points (e.g. 30 = 0.30 %)
locked: bool         — emergency pause flag
config_bump: u8
reserve_a / reserve_b: u64  — virtual reserves (tracked internally)
total_liquidity: u64        — total LP shares outstanding
fee_growth_a / fee_growth_b: u128   — Q64.64 global fee accumulators
```

#### `Position` (PDA)
Seeds: `["position", config.key(), owner.key()]`

Tracks an individual LP's share of the pool and their uncollected fee entitlement.

```
owner: Pubkey
config: Pubkey
liquidity: u64                        — LP shares held
fee_growth_snapshot_a/b: u128         — growth at last settle
fee_owed_a / fee_owed_b: u64          — pending fee tokens
bump: u8
```

---

## Instructions

### `initialize(seed, fee, authority)`
Creates a new liquidity pool for a (mint_a, mint_b) pair. Initialises the `Config` PDA and both vault ATAs owned by the config.

- `mint_a` **must** sort strictly lower than `mint_b` (canonical ordering).
- `fee` must be < 10 000 bp (100 %).
- Token-2022 mints are accepted only if they carry **none** of: `TransferFeeConfig`, `TransferHook`, `NonTransferable`, `ConfidentialTransferMint`, `ConfidentialTransferFeeConfig`.

---

### `deposit(amount, max_a, max_b)`
Adds liquidity to an existing pool.

**First deposit** — `amount` is ignored; `max_a` / `max_b` are deposited verbatim and LP shares are minted as `floor(√(max_a × max_b))`.

**Subsequent deposits** — `amount` is the number of LP shares to mint. The required token quantities are computed proportionally and checked against `max_a` / `max_b` slippage bounds.

- Creates (or re-uses) the caller's `Position` account.
- Settles any pending fees before adding new liquidity.

---

### `withdraw(amount, min_a, min_b)`
Burns `amount` LP shares from the caller's position, returning the proportional share of pool reserves **plus** any accrued fees from the position.

- Slippage is enforced: returned amounts must satisfy `≥ min_a` and `≥ min_b`.
- Fees owed are settled and zeroed during withdrawal.

---

### `swap(direction, amount, min)`
Executes a constant-product swap.

- `direction`: `AtoB` (sell A, receive B) or `BtoA` (sell B, receive A).
- Fee is taken from the input amount before applying the curve: `after_fee = amount × (10000 − fee) / 10000`.
- The fee portion is distributed to LPs via the global fee-growth accumulator.
- Output is floor-rounded (safe for the pool); slippage check: `output ≥ min`.

---

### `collect_fees()`
Settles and pays out any fees accrued in the caller's `Position` without touching their liquidity shares.

---

### `set_locked(locked)` / `set_fee(fee)` / `set_authority(authority)`
Admin instructions that require the pool's `authority` signer.

- `set_locked` — pause / unpause the pool (blocks deposit, withdraw, swap).
- `set_fee` — update the trading fee (must be < 10 000 bp).
- `set_authority` — transfer or revoke admin rights.

---

## Math & Curve

All curve logic lives in [`src/utils/cpmm.rs`](programs/turbine-q2-26-amm/src/utils/cpmm.rs) as a pure-Rust library with no Anchor or Solana dependencies, making it fully unit-testable with `cargo test`.

### Constant Product
```
k = a × b   (invariant preserved after every swap, possibly ≥ k due to floor rounding)
```

### Swap output
```
amount_out = (amount_in_after_fee × b) / (a + amount_in_after_fee)
```
Uses integer arithmetic throughout; output is **floor-truncated** so k never decreases.

### Initial Liquidity
```
lp = floor(√(a × b))   (via Newton-Raphson integer square root)
```

### Proportional Deposit / Withdraw
```
deposit_x  = a × (lp_new / lp_old) − a
withdraw_x = a − a × ((lp − amount) / lp)
```
All intermediate values are promoted to `u128` before multiplication to prevent overflow.

### Fee Growth (Uniswap v3 style)
```
fee_growth_delta  = fee × 2^64 / total_liquidity   (Q64.64 fixed-point)
fee_owed          = liquidity × (growth − snapshot) / 2^64
```
The accumulator uses `wrapping_add` so it is safe to wrap around `u128::MAX` after extremely long pool lifetimes.

---

## Error Codes

| Error | Description |
|---|---|
| `PoolLocked` | Pool is paused; deposits / withdrawals / swaps disabled |
| `InvalidAmount` | Amount must be > 0 |
| `InvalidFee` | Fee ≥ 10 000 bp |
| `InvalidMintOrder` | `mint_a` must be strictly less than `mint_b` |
| `Unauthorized` | Signer is not the configured authority |
| `NoAuthority` | Pool has no authority; admin ops not allowed |
| `SlippageExceeded` | Output outside min/max bounds |
| `NoLiquidity` | Pool has no liquidity for the operation |
| `InsufficientBalance` | Caller's position cannot cover the requested amount |
| `InvalidPrecision` | Curve precision error |
| `MathOverflow` | Arithmetic overflow / underflow |
| `UnsupportedMintExtension` | Mint carries a disallowed Token-2022 extension |

---

## Account Derivation

```ts
// Config PDA
const [config] = PublicKey.findProgramAddressSync(
  [Buffer.from("config"), new BN(seed).toArrayLike(Buffer, "le", 8)],
  PROGRAM_ID
);

// Position PDA
const [position] = PublicKey.findProgramAddressSync(
  [Buffer.from("position"), config.toBuffer(), owner.toBuffer()],
  PROGRAM_ID
);
```

---

## Building & Testing

### Prerequisites

| Tool | Version |
|---|---|
| Rust (via `rustup`) | stable (see `rust-toolchain.toml`) |
| Solana CLI | 1.18+ |
| Anchor CLI | 0.30+ |
| Node.js | 18+ |
| Yarn | 4 (Berry) |

### Build

```bash
anchor build
```

### Run Unit Tests (curve math — no validator needed)

```bash
cargo test -p turbine-q2-26-amm
```

### Run Full Integration Tests

```bash
# Start local validator in one terminal
solana-test-validator

# In another terminal
anchor test --skip-local-validator
```

Or simply:

```bash
anchor test
```

---

## Test Results

All unit tests for the CPMM curve and integration tests for every on-chain instruction pass.

### Test Suite 1 — CPMM Curve Unit Tests & Integration: Deposit / Withdraw / Swap

![Test results — suite 1](assets/amm-test-1.png)

### Test Suite 2 — Admin Controls, Fee Collection & Edge Cases

![Test results — suite 2](assets/amm-test-2.png)

---

## Project Layout

```
.
├── Anchor.toml
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── package.json
├── assets/
│   ├── amm-test-1.png
│   └── amm-test-2.png
└── programs/
    └── turbine-q2-26-amm/
        ├── Cargo.toml
        └── src/
            ├── lib.rs
            ├── constants.rs
            ├── error.rs
            ├── state.rs
            ├── instructions.rs
            ├── instructions/
            │   ├── admin.rs
            │   ├── collect_fees.rs
            │   ├── deposit.rs
            │   ├── init.rs
            │   ├── swap.rs
            │   └── withdraw.rs
            └── utils/
                ├── mod.rs
                └── cpmm.rs
```

---

## License

MIT
