use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{Mint, Token, TokenAccount},
};

use crate::{
    constants::ESCROW_SEED,
    error::EscrowError,
    events::RefundEvent,
    instructions::{close_vault, transfer_checked},
    state::Escrow,
};

#[derive(Accounts)]
pub struct Refund<'info> {
    /// Maker cancelling their own offer. Only the maker recorded in the
    /// escrow state can do this (`has_one = maker` below), and they must
    /// sign.
    #[account(mut)]
    pub maker: Signer<'info>,

    /// Mint of the vaulted token, pinned to the escrow state.
    #[account(address = escrow.mint_a)]
    pub mint_a: Box<Account<'info, Mint>>,

    /// Maker's ATA for token A; created if needed (the ATA derivation is
    /// fully pinned by the constraints, so `init_if_needed` is safe here).
    #[account(
        init_if_needed,
        payer = maker,
        associated_token::mint = mint_a,
        associated_token::authority = maker,
    )]
    pub maker_ata_a: Box<Account<'info, TokenAccount>>,

    /// Vault holding the deposit: the escrow PDA's ATA for token A.
    #[account(
        mut,
        associated_token::mint = mint_a,
        associated_token::authority = escrow,
    )]
    pub vault: Box<Account<'info, TokenAccount>>,

    /// The offer being cancelled. Closed on success, rent back to the maker.
    #[account(
        mut,
        close = maker,
        has_one = maker,
        has_one = mint_a,
        seeds = [ESCROW_SEED, maker.key().as_ref(), escrow.seed.to_le_bytes().as_ref()],
        bump = escrow.bump,
    )]
    pub escrow: Box<Account<'info, Escrow>>,

    pub associated_token_program: Program<'info, AssociatedToken>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<Refund>) -> Result<()> {
    let escrow = &ctx.accounts.escrow;
    let amount_a = ctx.accounts.vault.amount;
    require!(amount_a > 0, EscrowError::EmptyVault);

    let seed_bytes = escrow.seed.to_le_bytes();
    let maker_key = escrow.maker;
    let signer_seeds: &[&[&[u8]]] = &[&[
        ESCROW_SEED,
        maker_key.as_ref(),
        seed_bytes.as_ref(),
        &[escrow.bump],
    ]];

    // Return the full vault balance to the maker, signed by the escrow PDA.
    transfer_checked(
        ctx.accounts.vault.to_account_info(),
        ctx.accounts.mint_a.to_account_info(),
        ctx.accounts.maker_ata_a.to_account_info(),
        ctx.accounts.escrow.to_account_info(),
        ctx.accounts.token_program.to_account_info(),
        amount_a,
        ctx.accounts.mint_a.decimals,
        signer_seeds,
    )?;

    // Close the emptied vault; its rent goes back to the maker. The escrow
    // account itself is closed by Anchor's `close` constraint.
    close_vault(
        ctx.accounts.vault.to_account_info(),
        ctx.accounts.maker.to_account_info(),
        ctx.accounts.escrow.to_account_info(),
        ctx.accounts.token_program.to_account_info(),
        signer_seeds,
    )?;

    emit!(RefundEvent {
        escrow: ctx.accounts.escrow.key(),
        maker: maker_key,
        amount_a,
    });

    Ok(())
}
