use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{Mint, Token, TokenAccount},
};

use crate::{
    constants::ESCROW_SEED,
    error::EscrowError,
    events::TakeEvent,
    instructions::{close_vault, transfer_checked},
    state::{ensure_sufficient, Escrow},
};

// Account fields are boxed to keep the SBF stack frame of the generated
// `try_accounts` under the 4 KiB limit (this instruction has 12 accounts).
#[derive(Accounts)]
pub struct Take<'info> {
    /// Taker settling the offer; pays token B and any ATA rent.
    #[account(mut)]
    pub taker: Signer<'info>,

    /// Maker of the offer. Pinned to the escrow state by `has_one` below;
    /// receives token B plus the vault and escrow rent.
    /// CHECK: identity is enforced by `has_one = maker` on `escrow`, and
    /// the account is only credited lamports / tokens, never debited.
    #[account(mut)]
    pub maker: UncheckedAccount<'info>,

    /// Mint of the vaulted token, pinned to the escrow state.
    #[account(address = escrow.mint_a)]
    pub mint_a: Box<Account<'info, Mint>>,

    /// Mint of the payment token, pinned to the escrow state.
    #[account(address = escrow.mint_b)]
    pub mint_b: Box<Account<'info, Mint>>,

    /// Taker's ATA for token A; created if needed (the ATA derivation is
    /// fully pinned by the constraints, so `init_if_needed` is safe here).
    #[account(
        init_if_needed,
        payer = taker,
        associated_token::mint = mint_a,
        associated_token::authority = taker,
    )]
    pub taker_ata_a: Box<Account<'info, TokenAccount>>,

    /// Taker's ATA for token B (source of the payment).
    #[account(
        mut,
        associated_token::mint = mint_b,
        associated_token::authority = taker,
    )]
    pub taker_ata_b: Box<Account<'info, TokenAccount>>,

    /// Maker's ATA for token B; created if needed, rent paid by the taker.
    #[account(
        init_if_needed,
        payer = taker,
        associated_token::mint = mint_b,
        associated_token::authority = maker,
    )]
    pub maker_ata_b: Box<Account<'info, TokenAccount>>,

    /// Vault holding the deposit: the escrow PDA's ATA for token A.
    #[account(
        mut,
        associated_token::mint = mint_a,
        associated_token::authority = escrow,
    )]
    pub vault: Box<Account<'info, TokenAccount>>,

    /// The offer being settled. Closed on success, rent back to the maker.
    /// The seeds/bump and `has_one` constraints pin every identity the
    /// handler relies on: maker, both mints, and the PDA itself.
    #[account(
        mut,
        close = maker,
        has_one = maker,
        has_one = mint_a,
        has_one = mint_b,
        seeds = [ESCROW_SEED, maker.key().as_ref(), escrow.seed.to_le_bytes().as_ref()],
        bump = escrow.bump,
    )]
    pub escrow: Box<Account<'info, Escrow>>,

    pub associated_token_program: Program<'info, AssociatedToken>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<Take>) -> Result<()> {
    let escrow = &ctx.accounts.escrow;
    require_keys_neq!(
        ctx.accounts.taker.key(),
        escrow.maker,
        EscrowError::SelfTake
    );
    ensure_sufficient(ctx.accounts.taker_ata_b.amount, escrow.receive)?;

    let amount_a = ctx.accounts.vault.amount;
    require!(amount_a > 0, EscrowError::EmptyVault);
    let amount_b = escrow.receive;

    // 1. Taker pays the asked amount of token B to the maker.
    transfer_checked(
        ctx.accounts.taker_ata_b.to_account_info(),
        ctx.accounts.mint_b.to_account_info(),
        ctx.accounts.maker_ata_b.to_account_info(),
        ctx.accounts.taker.to_account_info(),
        ctx.accounts.token_program.to_account_info(),
        amount_b,
        ctx.accounts.mint_b.decimals,
        &[],
    )?;

    // 2. Vault pays out its full token A balance to the taker, signed by
    //    the escrow PDA.
    let seed_bytes = escrow.seed.to_le_bytes();
    let maker_key = escrow.maker;
    let signer_seeds: &[&[&[u8]]] = &[&[
        ESCROW_SEED,
        maker_key.as_ref(),
        seed_bytes.as_ref(),
        &[escrow.bump],
    ]];

    transfer_checked(
        ctx.accounts.vault.to_account_info(),
        ctx.accounts.mint_a.to_account_info(),
        ctx.accounts.taker_ata_a.to_account_info(),
        ctx.accounts.escrow.to_account_info(),
        ctx.accounts.token_program.to_account_info(),
        amount_a,
        ctx.accounts.mint_a.decimals,
        signer_seeds,
    )?;

    // 3. Close the emptied vault; its rent goes back to the maker. The
    //    escrow account itself is closed by Anchor's `close` constraint.
    close_vault(
        ctx.accounts.vault.to_account_info(),
        ctx.accounts.maker.to_account_info(),
        ctx.accounts.escrow.to_account_info(),
        ctx.accounts.token_program.to_account_info(),
        signer_seeds,
    )?;

    emit!(TakeEvent {
        escrow: ctx.accounts.escrow.key(),
        maker: maker_key,
        taker: ctx.accounts.taker.key(),
        amount_a,
        amount_b,
    });

    Ok(())
}
