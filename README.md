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
  the token program itself verifies mint and decimals. Before issuing
  its transfer CPIs, each handler validates what applies to it: `make`
  rejects a zero deposit or zero receive amount and checks (with
  checked arithmetic) that the maker's balance covers the deposit;
  `take` checks the same way that the taker's balance covers the
  recorded `receive` amount and requires a non-empty vault; `refund`
  only requires a non-empty vault (`EmptyVault`) before returning its
  full balance, so it has no amount or balance arithmetic to check. The
  account-creation CPIs for `init` / `init_if_needed` accounts run
  earlier, during Anchor's account validation, and the whole
  transaction is atomic either way.
- **Rent recovery** — settlement and cancellation close both the vault
  and the escrow account, returning those two accounts' rent lamports to
  the maker. (Rent for any token account created along the way is paid
  by the instruction's payer and stays in that account — see Security
  notes.)
- **Events** — `MakeEvent`, `TakeEvent`, and `RefundEvent` are emitted for
  indexers and clients.
- **Tested end to end** — LiteSVM integration tests execute the compiled
  program against the real SPL Token and Associated Token programs: the
  full make → take and make → refund flows, plus rejection cases (zero
  deposit, zero receive, refund by a non-maker, self-take), each checked
  against its specific Anchor error code, and exact rent-lamport
  assertions on settlement and cancellation. A TypeScript suite covers
  the same flows and rejection cases against a local validator, and Rust
  unit tests cover the offer-validation logic.

## How it works

```
                        make(seed, deposit, receive)
  Maker ── token A ───────────────────────────────▶ ┌──────────────┐
                                                     │ Vault (ATA)  │
  Escrow PDA = ["escrow", maker, seed]               │ authority =  │
  Escrow account records: seed, maker, mint_a,       │ escrow PDA   │
  mint_b, receive amount, bump                       └──────────────┘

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

Every instruction also takes the `associated_token_program`,
`token_program`, and `system_program` accounts (typed `Program<...>`
accounts, so their addresses are enforced). The remaining accounts:

| Account | `make` | `take` | `refund` | Derivation / purpose |
| --- | --- | --- | --- | --- |
| `maker` | signer, payer | mut (unchecked; pinned by `has_one`) | signer | Offer creator; receives token B or the refund, plus vault/escrow rent. |
| `taker` | — | signer, payer | — | Settles the offer; pays token B and any new ATA rent. |
| `mint_a` | mint account | pinned to `escrow.mint_a` | pinned to `escrow.mint_a` | Mint of the deposited token. |
| `mint_b` | mint account | pinned to `escrow.mint_b` | — | Mint of the payment token. |
| `maker_ata_a` | mut | — | `init_if_needed`, payer = maker | ATA of (maker, `mint_a`); deposit source / refund destination. |
| `taker_ata_a` | — | `init_if_needed`, payer = taker | — | ATA of (taker, `mint_a`); receives the vaulted token A. |
| `taker_ata_b` | — | mut | — | ATA of (taker, `mint_b`); payment source. |
| `maker_ata_b` | — | `init_if_needed`, payer = taker | — | ATA of (maker, `mint_b`); receives the payment. |
| `vault` | `init`, payer = maker | mut | mut | ATA of (`escrow` PDA, `mint_a`); holds the deposit. |
| `escrow` | `init`, payer = maker | mut, closed to maker | mut, closed to maker | PDA `["escrow", maker, seed.to_le_bytes()]`; stores the offer terms and signs for the vault. |

Destination ATAs in `take` and `refund` are created if needed
(`init_if_needed`); because every ATA derivation is fully pinned by
constraints, this cannot be used to substitute a different account.

## Prerequisites

- [Rust](https://rustup.rs/) (the workspace pins its toolchain in
  `rust-toolchain.toml`)
- [Solana CLI](https://docs.anza.xyz/cli/install) 3.1.13
  (provides `solana-test-validator` and `cargo-build-sbf`)
- [Anchor CLI](https://www.anchor-lang.com/docs/installation) 1.0.2
- Node.js >= 20.18 (the `engines` floor in `package.json`, set by
  `@anchor-lang/core`) with its bundled npm; developed on Node.js 24 /
  npm 10.9

Version note: `Cargo.toml` and `package.json` declare Anchor `1.0.2`
(`^1.0.2` semver ranges), and the committed lockfiles resolve
`anchor-lang`, `anchor-spl`, and `@anchor-lang/core` to **1.2.2**. The
program is built and tested with that combination — Anchor CLI 1.0.2
driving 1.2.2 libraries — so install from the lockfiles (`npm ci`, and
Cargo's default lockfile-respecting build) rather than updating
dependencies casually.

The provider wallet in `Anchor.toml` points at `~/.config/solana/id.json`
(outside the repository). Create one if you do not have it:

```bash
solana-keygen new --outfile ~/.config/solana/id.json
```

## Build and test

The program ID in `declare_id!` / `Anchor.toml`
(`EZoRtXvVSKRE9nTeBTatkVAABnZDJrUcPoTDTC4G3piM`) is the author's
localnet ID. The matching program keypair is **not** in this repository
(keypairs are gitignored under `target/`), so on a fresh clone Anchor
generates a new program keypair whose address will not match that ID,
and a plain `anchor build` stops with a program-ID mismatch. Pick one
of the two paths below.

**Option A — build and run the Rust tests only** (no deployment; the
LiteSVM suite loads the compiled `.so` under the `declare_id!` address,
so the keypair mismatch does not matter):

```bash
npm ci
anchor build --ignore-keys
cargo test
```

**Option B — deploy / run the TypeScript suite on a local validator.**
Sync the program ID to your locally generated keypair once after
cloning. This rewrites `declare_id!` and `Anchor.toml` to your own
program ID — a local change you should not commit back unless you are
deploying your own copy:

```bash
npm ci
anchor keys sync
anchor build
cargo test
anchor test --validator legacy
```

`cargo test` runs the Rust unit tests plus the LiteSVM integration
suite in `programs/solana-escrow-anchor/tests/`, which executes the
compiled program (`target/deploy/solana_escrow_anchor.so`, hence
`anchor build` first) against the real SPL Token and Associated Token
programs. `cargo test --lib` runs only the unit tests and needs no
built `.so`.

The TypeScript suite in `tests/` runs the same flows and rejection
cases against a local validator (Option B above). Anchor 1.0 uses
[Surfpool](https://surfpool.run/) as its default test validator;
`--validator legacy` selects `solana-test-validator` instead (on Linux
it needs a host where `io_uring` is available).

## Project structure

```
.
├── .gitignore                  # Ignored build output / local files
├── Anchor.toml                 # Anchor workspace / provider config
├── Cargo.toml                  # Rust workspace
├── Cargo.lock                  # Locked Rust dependencies
├── package.json                # TypeScript test dependencies
├── package-lock.json           # Locked Node dependencies
├── rust-toolchain.toml         # Pinned Rust toolchain
├── tsconfig.json               # TypeScript config for the test suite
├── LICENSE                     # MIT
├── programs/
│   └── solana-escrow-anchor/
│       ├── Cargo.toml
│       ├── src/
│       │   ├── lib.rs          # Program entrypoints (make / take / refund)
│       │   ├── constants.rs    # PDA seed prefix
│       │   ├── error.rs        # EscrowError codes
│       │   ├── events.rs       # Make / Take / Refund events
│       │   ├── state.rs        # Escrow account + validation logic (+ unit tests)
│       │   ├── instructions.rs # Instruction module + shared CPI helpers
│       │   └── instructions/
│       │       ├── make.rs     # Create offer, fund vault
│       │       ├── take.rs     # Settle offer
│       │       └── refund.rs   # Cancel offer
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
  once in `make`. `take` pins both mints to the recorded values
  (`address` + `has_one` constraints) and reads `receive` from the
  escrow state — the taker never supplies the price — while `refund`
  pins `mint_a` the same way (it takes no `mint_b` account and does not
  need `receive`). A taker cannot be charged more than the recorded
  `receive`, and the maker cannot change the price after listing.
- **Atomic settlement.** Payment and payout happen in one transaction; if
  either transfer fails, neither happens.
- **Only the maker can refund**, enforced by the signer check plus
  `has_one = maker` and the PDA seeds, which embed the maker's key.
- **The maker cannot take their own offer** (use `refund` instead), which
  keeps settlement accounting unambiguous. In practice Anchor's account
  validation rejects a self-take first, before the handler runs: when
  the maker's token B ATA already exists, the self-take duplicates
  mutable accounts (`taker` == `maker`, `taker_ata_b` == `maker_ata_b`)
  and fails with the duplicate-mutable-account error (2040); when that
  ATA does not exist yet, `taker_ata_b` points at a non-existent
  account and validation fails earlier still with
  `AccountNotInitialized` (3012). The handler's `SelfTake` check is a
  backstop behind both.
- **No expiry, and settlement races cancellation.** An offer stays open
  until someone takes it or the maker refunds it; there is no deadline.
  If a `take` and a `refund` race, whichever transaction confirms first
  wins and the other fails because the escrow and vault are already
  closed. Makers should refund promptly if the market moves against a
  stale offer.
- **A seed can be griefed before `make`.** The cheapest vector targets
  the escrow PDA itself: its address is derivable from `(maker, seed)`,
  and anyone can send lamports to it — even a single lamport — before
  `make` runs. `make` initializes the escrow account with `init`;
  Anchor's codegen handles a pre-funded account by topping up only the
  rent shortfall via `create_account_allow_prefund` (SIMD-0312). On
  runtimes where SIMD-0312 is not yet active, that instruction fails
  downstream, so `make` fails for that `(maker, seed)` pair, for every
  mint, not just one — and with an unhelpful `InvalidInstructionData`
  error that does not name the cause; the seed stays burned until the
  feature activates. Once SIMD-0312 is active on the cluster, the
  pre-funded escrow initializes normally and the donation simply
  offsets the maker's rent, so the seed is not permanently burned. The
  same applies in the seed-reuse window after an offer closes (see
  below): a lamport transfer to the just-closed escrow PDA blocks any
  future offer on that seed until SIMD-0312 activates. A second
  vector targets the vault: the vault is the escrow PDA's ATA, and
  anyone can pre-create that ATA (paying its rent themselves). `make`
  initializes the vault with `init`, so a pre-created vault makes
  `make` fail for that `(maker, seed, mint_a)` combination — the seed
  is burned for that mint. In either failing case nothing can be
  stolen and no maker funds are at risk; the maker simply picks a
  different seed.
  (Tokens sent to a pre-created vault would be stranded there, since
  only this program could move them and `make` can no longer create
  the offer.)
- **Freeze authorities can lock an offer.** If `mint_a` or `mint_b` has a
  freeze authority, freezing the vault or any involved token account
  blocks the corresponding transfers: a frozen vault blocks both `take`
  and `refund` until it is thawed, so the deposit can be locked in the
  vault for as long as the freeze lasts. Check a mint's freeze authority
  before offering or taking.
- **Seeds are reusable after close.** Once an offer settles or is
  refunded, the same `(maker, seed)` pair can create a brand-new offer
  at the same escrow PDA. Indexers and clients must not treat the escrow
  address as a unique offer ID across time. Relatedly, `TakeEvent` and
  `RefundEvent` carry the escrow, maker (and taker) and amounts, but not
  the seed or mints — correlate them with the matching `MakeEvent` or
  the transaction's accounts.
- **Who pays which rent.** The maker pays the escrow and vault rent in
  `make` and gets that rent back on settlement or cancellation — along
  with any lamports anyone happened to donate to the escrow or vault
  accounts in the meantime, which closing sweeps to the maker too.
  In `take`, the taker additionally pays rent for any newly created
  `taker_ata_a` / `maker_ata_b`, on top of the `receive` amount; the
  `maker_ata_b` rent then belongs to the maker's token account (the
  maker can reclaim it by closing that ATA later — the taker does not
  get it back). In `refund`, the maker pays for `maker_ata_a` if it has
  to be created.
- **Scope:** classic SPL Token mints only (Token-2022 is not supported),
  and the vault pays out its full balance — tokens sent to the vault
  outside `make` would go to whoever settles or refunds the offer.

This is a portfolio / educational program and has not been audited. Do not
use it to custody real funds without an independent security review.

## License

[MIT](LICENSE) © 2026 Andriansyah
