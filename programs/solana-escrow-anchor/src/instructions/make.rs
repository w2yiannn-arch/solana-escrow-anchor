use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{Mint, Token, TokenAccount},
};

use crate::{
    constants::ESCROW_SEED,
    events::MakeEvent,
    instructions::transfer_checked,
    state::{ensure_sufficient, validate_offer, Escrow},
};

#[derive(Accounts)]
#[instruction(seed: u64)]
pub struct Make<'info> {
    /// Maker creating the offer; pays rent for the escrow and the vault.
    #[account(mut)]
    pub maker: Signer<'info>,

    /// Mint of the token being deposited.
    pub mint_a: Box<Account<'info, Mint>>,

    /// Mint of the token the maker wants in return.
    pub mint_b: Box<Account<'info, Mint>>,

    /// Maker's associated token account for token A (source of the deposit).
    #[account(
        mut,
        associated_token::mint = mint_a,
        associated_token::authority = maker,
    )]
    pub maker_ata_a: Box<Account<'info, TokenAccount>>,

    /// Vault holding the deposit: the escrow PDA's ATA for token A.
    /// Only this program can move funds out of it, by signing with the
    /// escrow PDA seeds in `take` / `refund`.
    #[account(
        init,
        payer = maker,
        associated_token::mint = mint_a,
        associated_token::authority = escrow,
    )]
    pub vault: Box<Account<'info, TokenAccount>>,

    /// The offer itself, a PDA unique per (maker, seed).
    #[account(
        init,
        payer = maker,
        space = 8 + Escrow::INIT_SPACE,
        seeds = [ESCROW_SEED, maker.key().as_ref(), seed.to_le_bytes().as_ref()],
        bump,
    )]
    pub escrow: Box<Account<'info, Escrow>>,

    pub associated_token_program: Program<'info, AssociatedToken>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<Make>, seed: u64, deposit: u64, receive: u64) -> Result<()> {
    validate_offer(
        deposit,
        receive,
        &ctx.accounts.mint_a.key(),
        &ctx.accounts.mint_b.key(),
    )?;
    ensure_sufficient(ctx.accounts.maker_ata_a.amount, deposit)?;

    let escrow = &mut ctx.accounts.escrow;
    escrow.seed = seed;
    escrow.maker = ctx.accounts.maker.key();
    escrow.mint_a = ctx.accounts.mint_a.key();
    escrow.mint_b = ctx.accounts.mint_b.key();
    escrow.receive = receive;
    escrow.bump = ctx.bumps.escrow;

    transfer_checked(
        ctx.accounts.maker_ata_a.to_account_info(),
        ctx.accounts.mint_a.to_account_info(),
        ctx.accounts.vault.to_account_info(),
        ctx.accounts.maker.to_account_info(),
        ctx.accounts.token_program.to_account_info(),
        deposit,
        ctx.accounts.mint_a.decimals,
        &[],
    )?;

    emit!(MakeEvent {
        escrow: ctx.accounts.escrow.key(),
        maker: ctx.accounts.maker.key(),
        seed,
        mint_a: ctx.accounts.mint_a.key(),
        mint_b: ctx.accounts.mint_b.key(),
        deposit,
        receive,
    });

    Ok(())
}
