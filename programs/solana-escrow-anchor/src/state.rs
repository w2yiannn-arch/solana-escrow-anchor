use anchor_lang::prelude::*;

use crate::error::EscrowError;

/// One escrow offer.
///
/// The PDA derived from `[ESCROW_SEED, maker, seed]` owns the vault (the
/// associated token account for `mint_a` with this PDA as authority), so
/// only this program, signing with the PDA seeds, can move the deposit.
#[account]
#[derive(InitSpace)]
pub struct Escrow {
    /// Maker-chosen nonce distinguishing this offer from the maker's others.
    pub seed: u64,
    /// Wallet that created the offer and receives token B (or the refund).
    pub maker: Pubkey,
    /// Mint of the token deposited in the vault.
    pub mint_a: Pubkey,
    /// Mint of the token the maker wants in return.
    pub mint_b: Pubkey,
    /// Amount of token B a taker must pay to settle, in base units.
    pub receive: u64,
    /// Bump for the escrow PDA, stored so later instructions can sign
    /// for the vault without recomputing the canonical bump.
    pub bump: u8,
}

/// Validate the terms of a new offer before any account is funded.
pub fn validate_offer(deposit: u64, receive: u64, mint_a: &Pubkey, mint_b: &Pubkey) -> Result<()> {
    require!(deposit > 0 && receive > 0, EscrowError::InvalidAmount);
    require_keys_neq!(*mint_a, *mint_b, EscrowError::SameMint);
    Ok(())
}

/// Check a token balance covers `required`, with checked arithmetic so an
/// underflow is reported as a domain error instead of wrapping.
pub fn ensure_sufficient(balance: u64, required: u64) -> Result<()> {
    balance
        .checked_sub(required)
        .ok_or_else(|| error!(EscrowError::InsufficientFunds))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> Pubkey {
        Pubkey::new_from_array([byte; 32])
    }

    /// Anchor error code of a rejected validation (custom errors start
    /// at 6000; see `EscrowError`).
    fn error_code(result: Result<()>) -> u32 {
        match result.unwrap_err() {
            anchor_lang::error::Error::AnchorError(err) => err.error_code_number,
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn valid_offer_is_accepted() {
        assert!(validate_offer(100, 50, &key(1), &key(2)).is_ok());
    }

    #[test]
    fn zero_deposit_is_rejected() {
        assert_eq!(error_code(validate_offer(0, 50, &key(1), &key(2))), 6000);
    }

    #[test]
    fn zero_receive_is_rejected() {
        assert_eq!(error_code(validate_offer(100, 0, &key(1), &key(2))), 6000);
    }

    #[test]
    fn same_mint_is_rejected() {
        assert_eq!(error_code(validate_offer(100, 50, &key(1), &key(1))), 6001);
    }

    #[test]
    fn sufficient_balance_is_accepted() {
        assert!(ensure_sufficient(100, 100).is_ok());
        assert!(ensure_sufficient(u64::MAX, u64::MAX).is_ok());
    }

    #[test]
    fn insufficient_balance_is_rejected_without_wrapping() {
        assert_eq!(error_code(ensure_sufficient(99, 100)), 6002);
        assert_eq!(error_code(ensure_sufficient(0, u64::MAX)), 6002);
    }
}
