use anchor_lang::prelude::*;

#[error_code]
pub enum EscrowError {
    #[msg("Deposit and receive amounts must both be greater than zero")]
    InvalidAmount,
    #[msg("Token A and token B must be different mints")]
    SameMint,
    #[msg("The source token account does not hold enough tokens")]
    InsufficientFunds,
    #[msg("The vault holds no tokens")]
    EmptyVault,
    #[msg("The maker cannot take their own offer; use refund instead")]
    SelfTake,
}
