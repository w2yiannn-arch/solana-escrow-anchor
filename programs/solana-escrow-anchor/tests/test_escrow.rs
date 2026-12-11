//! LiteSVM integration tests: run the compiled program against the real
//! SPL Token and Associated Token programs in an in-process SVM.
//!
//! Requires the program binary, so build first (see "Build and test" in
//! the README — on a fresh clone a plain `anchor build` stops on the
//! program-ID mismatch):
//! `anchor build --ignore-keys && cargo test`

use anchor_lang::{
    prelude::Pubkey, solana_program::instruction::Instruction, InstructionData, ToAccountMetas,
};
use litesvm::LiteSVM;
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;
use spl_associated_token_account_interface::{
    address::get_associated_token_address, instruction::create_associated_token_account,
    program::ID as ASSOCIATED_TOKEN_PROGRAM_ID,
};
use spl_token_interface::ID as TOKEN_PROGRAM_ID;

const DECIMALS: u8 = 6;
const DEPOSIT: u64 = 100_000_000; // 100 token A
const RECEIVE: u64 = 50_000_000; // 50 token B
const MINT_AMOUNT: u64 = 1_000_000_000;

struct Fixture {
    svm: LiteSVM,
    maker: Keypair,
    taker: Keypair,
    mint_a: Pubkey,
    mint_b: Pubkey,
    maker_ata_a: Pubkey,
    taker_ata_b: Pubkey,
}

fn send(
    svm: &mut LiteSVM,
    payer: &Keypair,
    signers: &[&Keypair],
    instructions: &[Instruction],
) -> Result<(), String> {
    svm.expire_blockhash();
    let tx = Transaction::new_signed_with_payer(
        instructions,
        Some(&payer.pubkey()),
        signers,
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx)
        .map(|_| ())
        .map_err(|err| format!("{:?}", err.err))
}

fn token_amount(svm: &LiteSVM, account: &Pubkey) -> u64 {
    let data = svm.get_account(account).expect("token account").data;
    u64::from_le_bytes(data[64..72].try_into().unwrap())
}

fn lamports(svm: &LiteSVM, account: &Pubkey) -> u64 {
    svm.get_account(account).expect("account").lamports
}

/// Assert a transaction failed with a specific Anchor error code
/// (custom program errors start at 6000; see `EscrowError`).
fn assert_error_code(result: Result<(), String>, code: u32) {
    let err = result.expect_err("transaction should have failed");
    assert!(
        err.contains(&format!("Custom({code})")),
        "expected error Custom({code}), got: {err}"
    );
}

impl Fixture {
    fn new() -> Self {
        let mut svm = LiteSVM::new();
        let bytes = include_bytes!("../../../target/deploy/solana_escrow_anchor.so");
        svm.add_program(solana_escrow_anchor::id(), bytes).unwrap();

        let maker = Keypair::new();
        let taker = Keypair::new();
        svm.airdrop(&maker.pubkey(), 10_000_000_000).unwrap();
        svm.airdrop(&taker.pubkey(), 10_000_000_000).unwrap();

        let mint_a = create_mint(&mut svm, &maker);
        let mint_b = create_mint(&mut svm, &maker);
        let maker_ata_a = create_ata(&mut svm, &maker, &maker.pubkey(), &mint_a);
        let taker_ata_b = create_ata(&mut svm, &taker, &taker.pubkey(), &mint_b);
        mint_to(&mut svm, &maker, &mint_a, &maker_ata_a);
        mint_to(&mut svm, &maker, &mint_b, &taker_ata_b);

        Self {
            svm,
            maker,
            taker,
            mint_a,
            mint_b,
            maker_ata_a,
            taker_ata_b,
        }
    }

    fn escrow(&self, seed: u64) -> Pubkey {
        Pubkey::find_program_address(
            &[
                b"escrow".as_ref(),
                self.maker.pubkey().as_ref(),
                seed.to_le_bytes().as_ref(),
            ],
            &solana_escrow_anchor::id(),
        )
        .0
    }

    fn vault(&self, seed: u64) -> Pubkey {
        get_associated_token_address(&self.escrow(seed), &self.mint_a)
    }

    fn make(&mut self, seed: u64, deposit: u64, receive: u64) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            solana_escrow_anchor::id(),
            &solana_escrow_anchor::instruction::Make {
                seed,
                deposit,
                receive,
            }
            .data(),
            solana_escrow_anchor::accounts::Make {
                maker: self.maker.pubkey(),
                mint_a: self.mint_a,
                mint_b: self.mint_b,
                maker_ata_a: self.maker_ata_a,
                vault: self.vault(seed),
                escrow: self.escrow(seed),
                associated_token_program: ASSOCIATED_TOKEN_PROGRAM_ID,
                token_program: TOKEN_PROGRAM_ID,
                system_program: anchor_lang::solana_program::system_program::ID,
            }
            .to_account_metas(None),
        );
        // Clone the signer reference out of the fixture borrow.
        let maker = self.maker.insecure_clone();
        send(&mut self.svm, &maker, &[&maker], &[ix])
    }

    fn take(&mut self, seed: u64, taker: &Keypair) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            solana_escrow_anchor::id(),
            &solana_escrow_anchor::instruction::Take {}.data(),
            solana_escrow_anchor::accounts::Take {
                taker: taker.pubkey(),
                maker: self.maker.pubkey(),
                mint_a: self.mint_a,
                mint_b: self.mint_b,
                taker_ata_a: get_associated_token_address(&taker.pubkey(), &self.mint_a),
                taker_ata_b: get_associated_token_address(&taker.pubkey(), &self.mint_b),
                maker_ata_b: get_associated_token_address(&self.maker.pubkey(), &self.mint_b),
                vault: self.vault(seed),
                escrow: self.escrow(seed),
                associated_token_program: ASSOCIATED_TOKEN_PROGRAM_ID,
                token_program: TOKEN_PROGRAM_ID,
                system_program: anchor_lang::solana_program::system_program::ID,
            }
            .to_account_metas(None),
        );
        send(&mut self.svm, taker, &[taker], &[ix])
    }

    fn refund(&mut self, seed: u64, maker: &Keypair) -> Result<(), String> {
        let ix = Instruction::new_with_bytes(
            solana_escrow_anchor::id(),
            &solana_escrow_anchor::instruction::Refund {}.data(),
            solana_escrow_anchor::accounts::Refund {
                maker: maker.pubkey(),
                mint_a: self.mint_a,
                maker_ata_a: get_associated_token_address(&maker.pubkey(), &self.mint_a),
                vault: self.vault(seed),
                escrow: self.escrow(seed),
                associated_token_program: ASSOCIATED_TOKEN_PROGRAM_ID,
                token_program: TOKEN_PROGRAM_ID,
                system_program: anchor_lang::solana_program::system_program::ID,
            }
            .to_account_metas(None),
        );
        send(&mut self.svm, maker, &[maker], &[ix])
    }
}

fn create_mint(svm: &mut LiteSVM, authority: &Keypair) -> Pubkey {
    let mint = Keypair::new();
    let create = solana_system_interface::instruction::create_account(
        &authority.pubkey(),
        &mint.pubkey(),
        svm.minimum_balance_for_rent_exemption(82),
        82,
        &TOKEN_PROGRAM_ID,
    );
    let init = spl_token_interface::instruction::initialize_mint2(
        &TOKEN_PROGRAM_ID,
        &mint.pubkey(),
        &authority.pubkey(),
        None,
        DECIMALS,
    )
    .unwrap();
    send(svm, authority, &[authority, &mint], &[create, init]).unwrap();
    mint.pubkey()
}

fn create_ata(svm: &mut LiteSVM, payer: &Keypair, owner: &Pubkey, mint: &Pubkey) -> Pubkey {
    let ata = get_associated_token_address(owner, mint);
    let ix = create_associated_token_account(&payer.pubkey(), owner, mint, &TOKEN_PROGRAM_ID);
    send(svm, payer, &[payer], &[ix]).unwrap();
    ata
}

fn mint_to(svm: &mut LiteSVM, authority: &Keypair, mint: &Pubkey, destination: &Pubkey) {
    let ix = spl_token_interface::instruction::mint_to(
        &TOKEN_PROGRAM_ID,
        mint,
        destination,
        &authority.pubkey(),
        &[],
        MINT_AMOUNT,
    )
    .unwrap();
    send(svm, authority, &[authority], &[ix]).unwrap();
}

#[test]
fn make_then_take_settles_and_closes() {
    let mut fx = Fixture::new();
    fx.make(1, DEPOSIT, RECEIVE).unwrap();

    assert_eq!(token_amount(&fx.svm, &fx.vault(1)), DEPOSIT);
    assert_eq!(
        token_amount(&fx.svm, &fx.maker_ata_a),
        MINT_AMOUNT - DEPOSIT
    );
    assert!(fx.svm.get_account(&fx.escrow(1)).is_some());

    // The maker pays nothing in `take` (the taker pays the fee and any
    // new ATA rent), so the maker's lamport balance must grow by exactly
    // the vault + escrow rent.
    let maker_lamports_before = lamports(&fx.svm, &fx.maker.pubkey());
    let rent = lamports(&fx.svm, &fx.vault(1)) + lamports(&fx.svm, &fx.escrow(1));

    let taker = fx.taker.insecure_clone();
    fx.take(1, &taker).unwrap();

    let taker_ata_a = get_associated_token_address(&taker.pubkey(), &fx.mint_a);
    let maker_ata_b = get_associated_token_address(&fx.maker.pubkey(), &fx.mint_b);
    assert_eq!(token_amount(&fx.svm, &taker_ata_a), DEPOSIT);
    assert_eq!(token_amount(&fx.svm, &maker_ata_b), RECEIVE);
    assert_eq!(
        token_amount(&fx.svm, &fx.taker_ata_b),
        MINT_AMOUNT - RECEIVE
    );
    // Vault and escrow are closed; rent returned to the maker.
    assert!(fx.svm.get_account(&fx.vault(1)).is_none());
    assert!(fx.svm.get_account(&fx.escrow(1)).is_none());
    assert_eq!(
        lamports(&fx.svm, &fx.maker.pubkey()),
        maker_lamports_before + rent
    );
}

#[test]
fn make_then_refund_returns_deposit() {
    let mut fx = Fixture::new();
    fx.make(2, DEPOSIT, RECEIVE).unwrap();
    assert_eq!(
        token_amount(&fx.svm, &fx.maker_ata_a),
        MINT_AMOUNT - DEPOSIT
    );

    let maker_lamports_before = lamports(&fx.svm, &fx.maker.pubkey());
    let rent = lamports(&fx.svm, &fx.vault(2)) + lamports(&fx.svm, &fx.escrow(2));

    let maker = fx.maker.insecure_clone();
    fx.refund(2, &maker).unwrap();

    assert_eq!(token_amount(&fx.svm, &fx.maker_ata_a), MINT_AMOUNT);
    assert!(fx.svm.get_account(&fx.vault(2)).is_none());
    assert!(fx.svm.get_account(&fx.escrow(2)).is_none());
    // Rent returned to the maker, minus the 5,000-lamport transaction fee
    // (the maker's ATA already exists, so no new ATA rent is due).
    assert_eq!(
        lamports(&fx.svm, &fx.maker.pubkey()),
        maker_lamports_before + rent - 5_000
    );
}

#[test]
fn rejects_invalid_offers_and_unauthorized_refund() {
    let mut fx = Fixture::new();

    // Zero deposit is rejected (EscrowError::InvalidAmount = 6000).
    assert_error_code(fx.make(3, 0, RECEIVE), 6000);
    // Zero receive amount is rejected (EscrowError::InvalidAmount = 6000).
    assert_error_code(fx.make(3, DEPOSIT, 0), 6000);

    fx.make(4, DEPOSIT, RECEIVE).unwrap();

    // Only the maker can refund. The escrow PDA seeds embed the maker's
    // key, so a non-maker signer fails the seeds constraint first
    // (Anchor ConstraintSeeds = 2006).
    let taker = fx.taker.insecure_clone();
    assert_error_code(fx.refund(4, &taker), 2006);
    // The maker cannot take their own offer. Create the maker's token B
    // ATA first so the account set is otherwise valid: a self-take then
    // duplicates mutable accounts (`taker` == `maker`,
    // `taker_ata_b` == `maker_ata_b`), which Anchor's account validation
    // rejects (ConstraintDuplicateMutableAccount = 2040) before the
    // handler's own EscrowError::SelfTake check can run.
    let maker = fx.maker.insecure_clone();
    create_ata(&mut fx.svm, &maker, &maker.pubkey(), &fx.mint_b);
    assert_error_code(fx.take(4, &maker), 2040);

    // The offer is untouched and can still be refunded by the maker.
    assert_eq!(token_amount(&fx.svm, &fx.vault(4)), DEPOSIT);
    fx.refund(4, &maker).unwrap();
    assert_eq!(token_amount(&fx.svm, &fx.maker_ata_a), MINT_AMOUNT);
}
