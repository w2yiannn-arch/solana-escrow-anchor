pub mod constants;
pub mod error;
pub mod events;
pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

pub use constants::*;
pub use error::EscrowError;
pub use events::*;
pub use instructions::*;
pub use state::*;

declare_id!("EZoRtXvVSKRE9nTeBTatkVAABnZDJrUcPoTDTC4G3piM");

/// A two-party SPL token escrow.
///
/// A maker deposits token A into a vault owned by an escrow PDA and names
/// the amount of token B they want in return (`make`). Any taker can settle
/// the offer by paying token B to the maker and receiving the vaulted
/// token A (`take`), or the maker can cancel and reclaim the deposit
/// (`refund`). Settlement and cancellation both close the vault and the
/// escrow account, returning those two accounts' rent to the maker.
#[program]
pub mod solana_escrow_anchor {
    use super::*;

    /// Create an escrow offer and deposit `deposit` of token A into the vault.
    ///
    /// `seed` is a maker-chosen nonce so one maker can run many concurrent
    /// offers; `receive` is the amount of token B the maker asks in return.
    pub fn make(ctx: Context<Make>, seed: u64, deposit: u64, receive: u64) -> Result<()> {
        instructions::make::handler(ctx, seed, deposit, receive)
    }

    /// Settle an offer: the taker pays the asked amount of token B to the
    /// maker and receives everything held in the vault.
    pub fn take(ctx: Context<Take>) -> Result<()> {
        instructions::take::handler(ctx)
    }

    /// Cancel an offer: the maker reclaims the vaulted token A.
    pub fn refund(ctx: Context<Refund>) -> Result<()> {
        instructions::refund::handler(ctx)
    }
}
