use anchor_lang::prelude::*;

#[event]
pub struct MakeEvent {
    pub escrow: Pubkey,
    pub maker: Pubkey,
    pub seed: u64,
    pub mint_a: Pubkey,
    pub mint_b: Pubkey,
    pub deposit: u64,
    pub receive: u64,
}

#[event]
pub struct TakeEvent {
    pub escrow: Pubkey,
    pub maker: Pubkey,
    pub taker: Pubkey,
    pub amount_a: u64,
    pub amount_b: u64,
}

#[event]
pub struct RefundEvent {
    pub escrow: Pubkey,
    pub maker: Pubkey,
    pub amount_a: u64,
}
