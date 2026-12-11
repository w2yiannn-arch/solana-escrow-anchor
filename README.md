# Solana Escrow (Anchor)

A two-party SPL token escrow program for Solana, built with the
[Anchor](https://www.anchor-lang.com/) framework in Rust.

A **maker** deposits token A into a vault and names the amount of token B
they want in return. Any **taker** can settle the offer atomically — paying
token B to the maker and receiving the vaulted token A in the same
transaction — or the maker can cancel and reclaim the deposit. No trusted
intermediary ever holds the funds: the vault is owned by a program-derived
address (PDA), so only this program can release the deposit, and only under
the terms recorded when the offer was created.

## Features

- **Three instructions** — `make`, `take`, `refund` — covering the full
  offer lifecycle.
- **PDA vault** — the deposit sits in the escrow PDA's associated token
  account; the maker cannot withdraw it except through `refund`, and a
  taker can only release it by paying the full asking amount.
- **Concurrent offers** — the escrow PDA is derived from
  `["escrow", maker, seed]`, so one maker can run many offers at once by
  choosing different `seed` values.
- **Strict account validation** — signer checks, mint pinning
  (`has_one` / `address` constraints), associated-token-account derivation
  constraints on every token account, PDA seed/bump verification, and the
  classic SPL Token program enforced by typed `Program<Token>` accounts.
- **Checked transfers** — all token movements use `transfer_checked`, so
  the token program itself verifies mint and decimals; amounts are
  validated as non-zero and balances are checked with checked arithmetic
  before any CPI.
- **Rent recovery** — settlement and cancellation close both the vault and
  the escrow account, returning all rent lamports to the maker.
- **Events** — `MakeEvent`, `TakeEvent`, and `RefundEvent` are emitted for
  indexers and clients.
- **Tested end to end** — LiteSVM integration tests execute the compiled
  program against the real SPL Token and Associated Token programs: the
  full make → take and make → refund flows, plus rejection cases (zero
  amounts, refund by a non-maker, self-take). A TypeScript suite mirrors
  the same flows against a local validator, and Rust unit tests cover the
  offer-validation logic.

## How it works

```
                        make(seed, deposit, receive)
  Maker ── token A ───────────────────────────────▶ ┌──────────────┐
                                                     │ Vault (ATA)  │
  Escrow PDA = ["escrow", maker, seed]               │ authority =  │
  Escrow account records: maker, mint_a, mint_b,     │ escrow PDA   │
  receive amount, bump                               └──────────────┘

                        take()
  Taker ── token B (receive amount) ──▶ Maker
  Vault ── token A (full balance) ────▶ Taker
  Vault + escrow closed, rent ────────▶ Maker

                        refund()   (maker only)
  Vault ── token A (full balance) ────▶ Maker
  Vault + escrow closed, rent ────────▶ Maker
```

### Instructions

| Instruction | Signer | Effect |
| --- | --- | --- |
| `make(seed, deposit, receive)` | maker | Creates the escrow PDA account and its vault, transfers `deposit` of token A from the maker into the vault, and records the `receive` amount of token B being asked. |
| `take()` | taker | Transfers `receive` of token B from the taker to the maker, transfers the full vault balance of token A to the taker, then closes the vault and escrow (rent to the maker). |
| `refund()` | maker | Transfers the full vault balance of token A back to the maker, then closes the vault and escrow (rent to the maker). |

### Accounts

| Account | Derivation | Purpose |
| --- | --- | --- |
| `escrow` | PDA `["escrow", maker, seed.to_le_bytes()]` | Stores the offer terms; signs for the vault. |
| `vault` | ATA of (`escrow`, `mint_a`) | Holds the deposited token A. |
| `maker_ata_a` / `taker_ata_a` | ATA of (maker/taker, `mint_a`) | Token A source (make) / destination (take, refund). |
| `taker_ata_b` / `maker_ata_b` | ATA of (taker/maker, `mint_b`) | Token B source (take) / destination (take). |

Destination ATAs in `take` and `refund` are created if needed
(`init_if_needed`); because every ATA derivation is fully pinned by
constraints, this cannot be used to substitute a different account.

## Prerequisites

- [Rust](https://rustup.rs/) (the workspace pins its toolchain in
  `rust-toolchain.toml`)
- [Solana CLI](https://docs.anza.xyz/cli/install) 3.1.13
  (provides `solana-test-validator` and `cargo-build-sbf`)
- [Anchor CLI](https://www.anchor-lang.com/docs/installation) 1.0.2
- Node.js 24 and npm 10

The provider wallet in `Anchor.toml` points at `~/.config/solana/id.json`
(outside the repository). Create one if you do not have it:

```bash
solana-keygen new --outfile ~/.config/solana/id.json
```

## Build and test

```bash
npm install
anchor build
cargo test
```

`cargo test` runs the Rust unit tests plus the LiteSVM integration suite
in `programs/solana-escrow-anchor/tests/`, which executes the compiled
program (`target/deploy/solana_escrow_anchor.so`, hence `anchor build`
first) against the real SPL Token and Associated Token programs.

The TypeScript suite in `tests/` runs the same flows against a local
validator:

```bash
anchor test --validator legacy
```

Anchor 1.0 uses [Surfpool](https://surfpool.run/) as its default test
validator; `--validator legacy` selects `solana-test-validator` instead
(on Linux it needs a host where `io_uring` is available).

Program ID (localnet): `EZoRtXvVSKRE9nTeBTatkVAABnZDJrUcPoTDTC4G3piM`

## Project structure

```
.
├── Anchor.toml                 # Anchor workspace / provider config
├── Cargo.toml                  # Rust workspace
├── package.json                # TypeScript test dependencies
├── programs/
│   └── solana-escrow-anchor/
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs          # Program entrypoints (make / take / refund)
│           ├── constants.rs    # PDA seed prefix
│           ├── error.rs        # EscrowError codes
│           ├── events.rs       # Make / Take / Refund events
│           ├── state.rs        # Escrow account + validation logic (+ unit tests)
│           └── instructions/
│               ├── make.rs     # Create offer, fund vault
│               ├── take.rs     # Settle offer
│               └── refund.rs   # Cancel offer
│       └── tests/
│           └── test_escrow.rs  # LiteSVM integration tests
├── tests/
│   └── solana-escrow-anchor.ts # Integration tests (local validator)
└── migrations/
    └── deploy.ts               # Deploy hook (no initialization needed)
```

## Security notes

- **Vault authority is the escrow PDA.** There is no admin key and no
  instruction that can move vault funds outside `take` / `refund`.
- **Terms are immutable.** `mint_a`, `mint_b`, and `receive` are written
  once in `make` and pinned by `has_one` / `address` constraints in every
  later instruction; a taker cannot be charged more than the recorded
  `receive`, and the maker cannot change the price after listing.
- **Atomic settlement.** Payment and payout happen in one transaction; if
  either transfer fails, neither happens.
- **Only the maker can refund**, enforced by the signer check plus
  `has_one = maker` and the PDA seeds, which embed the maker's key.
- **The maker cannot take their own offer** (use `refund` instead), which
  keeps settlement accounting unambiguous.
- **Scope:** classic SPL Token mints only (Token-2022 is not supported),
  and the vault pays out its full balance — tokens sent to the vault
  outside `make` would go to whoever settles or refunds the offer.

This is a portfolio / educational program and has not been audited. Do not
use it to custody real funds without an independent security review.

## License

[MIT](LICENSE) © 2026 Andriansyah
