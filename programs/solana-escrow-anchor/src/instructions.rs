pub mod make;
pub mod refund;
pub mod take;

pub use make::{Make, __client_accounts_make};
pub use refund::{Refund, __client_accounts_refund};
pub use take::{Take, __client_accounts_take};

use anchor_lang::prelude::*;
use anchor_spl::token::{self, CloseAccount, TransferChecked};

/// `transfer_checked` CPI: the token program verifies the mint and the
/// decimals, so a wrong-mint account can never be substituted silently.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transfer_checked<'info>(
    from: AccountInfo<'info>,
    mint: AccountInfo<'info>,
    to: AccountInfo<'info>,
    authority: AccountInfo<'info>,
    token_program: AccountInfo<'info>,
    amount: u64,
    decimals: u8,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    let cpi_accounts = TransferChecked {
        from,
        mint,
        to,
        authority,
    };
    let cpi_ctx = CpiContext::new_with_signer(*token_program.key, cpi_accounts, signer_seeds);
    token::transfer_checked(cpi_ctx, amount, decimals)
}

/// Close the (already emptied) vault, sending its rent lamports to
/// `destination`. The escrow PDA signs as the vault authority.
pub(crate) fn close_vault<'info>(
    vault: AccountInfo<'info>,
    destination: AccountInfo<'info>,
    authority: AccountInfo<'info>,
    token_program: AccountInfo<'info>,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    let cpi_accounts = CloseAccount {
        account: vault,
        destination,
        authority,
    };
    let cpi_ctx = CpiContext::new_with_signer(*token_program.key, cpi_accounts, signer_seeds);
    token::close_account(cpi_ctx)
}
