use anchor_lang::prelude::*;

/// Seed prefix for the escrow PDA.
///
/// Full seeds: `[ESCROW_SEED, maker_pubkey, seed.to_le_bytes()]`, so every
/// (maker, seed) pair maps to exactly one escrow account (and, per
/// `mint_a`, one vault).
#[constant]
pub const ESCROW_SEED: &[u8] = b"escrow";
