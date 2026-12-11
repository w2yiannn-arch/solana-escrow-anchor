import * as anchor from "@anchor-lang/core";
import { Program } from "@anchor-lang/core";
import {
  ASSOCIATED_TOKEN_PROGRAM_ID,
  TOKEN_PROGRAM_ID,
  createMint,
  getAccount,
  getAssociatedTokenAddressSync,
  getOrCreateAssociatedTokenAccount,
  mintTo,
} from "@solana/spl-token";
import { expect } from "chai";

import { SolanaEscrowAnchor } from "../target/types/solana_escrow_anchor";

const DECIMALS = 6;
const DEPOSIT = 100_000_000; // 100 token A
const RECEIVE = 50_000_000; // 50 token B

// Every call below passes the full account set explicitly via
// accountsPartial. With @anchor-lang/core 1.2.2 (the version the
// lockfile resolves; see the version note in README.md), .accounts()
// only accepts accounts the client cannot resolve itself -- PDAs,
// ATAs, relation-pinned accounts, and well-known programs are
// rejected at the type level -- while accountsPartial accepts the
// explicit set. At runtime .accounts() delegates to
// accountsPartial, so this changes nothing about the transactions
// sent; it keeps the negative tests in control of exactly which
// accounts are passed (e.g. a non-maker signing refund).

describe("solana-escrow-anchor", () => {
  anchor.setProvider(anchor.AnchorProvider.env());
  const provider = anchor.getProvider() as anchor.AnchorProvider;
  const connection = provider.connection;
  const program = anchor.workspace
    .solanaEscrowAnchor as Program<SolanaEscrowAnchor>;

  const maker = anchor.web3.Keypair.generate();
  const taker = anchor.web3.Keypair.generate();

  let mintA: anchor.web3.PublicKey;
  let mintB: anchor.web3.PublicKey;
  let makerAtaA: anchor.web3.PublicKey;
  let takerAtaB: anchor.web3.PublicKey;

  async function airdrop(to: anchor.web3.PublicKey) {
    const signature = await connection.requestAirdrop(
      to,
      2 * anchor.web3.LAMPORTS_PER_SOL
    );
    const blockhash = await connection.getLatestBlockhash();
    await connection.confirmTransaction({ signature, ...blockhash });
  }

  function escrowPda(seed: number): anchor.web3.PublicKey {
    const [pda] = anchor.web3.PublicKey.findProgramAddressSync(
      [
        Buffer.from("escrow"),
        maker.publicKey.toBuffer(),
        new anchor.BN(seed).toArrayLike(Buffer, "le", 8),
      ],
      program.programId
    );
    return pda;
  }

  function vaultAta(escrow: anchor.web3.PublicKey): anchor.web3.PublicKey {
    return getAssociatedTokenAddressSync(mintA, escrow, true);
  }

  async function tokenBalance(account: anchor.web3.PublicKey): Promise<bigint> {
    return (await getAccount(connection, account)).amount;
  }

  // Assert a rejected call failed with a specific Anchor error code
  // (custom program errors start at 6000; see EscrowError in error.rs),
  // not just any error.
  function expectAnchorError(err: unknown, code: string, number: number) {
    expect(err).to.be.instanceOf(anchor.AnchorError);
    const anchorError = err as anchor.AnchorError;
    expect(anchorError.error.errorCode.code).to.equal(code);
    expect(anchorError.error.errorCode.number).to.equal(number);
  }

  async function makeOffer(seed: number) {
    const escrow = escrowPda(seed);
    await program.methods
      .make(new anchor.BN(seed), new anchor.BN(DEPOSIT), new anchor.BN(RECEIVE))
      .accountsPartial({
        maker: maker.publicKey,
        mintA,
        mintB,
        makerAtaA,
        vault: vaultAta(escrow),
        escrow,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .signers([maker])
      .rpc();
    return escrow;
  }

  before(async () => {
    await airdrop(maker.publicKey);
    await airdrop(taker.publicKey);

    mintA = await createMint(
      connection,
      maker,
      maker.publicKey,
      null,
      DECIMALS
    );
    mintB = await createMint(
      connection,
      maker,
      maker.publicKey,
      null,
      DECIMALS
    );

    makerAtaA = (
      await getOrCreateAssociatedTokenAccount(
        connection,
        maker,
        mintA,
        maker.publicKey
      )
    ).address;
    takerAtaB = (
      await getOrCreateAssociatedTokenAccount(
        connection,
        taker,
        mintB,
        taker.publicKey
      )
    ).address;

    await mintTo(connection, maker, mintA, makerAtaA, maker, 1_000_000_000);
    await mintTo(connection, maker, mintB, takerAtaB, maker, 1_000_000_000);
  });

  it("make: deposits token A into the PDA vault and records the offer", async () => {
    const makerBefore = await tokenBalance(makerAtaA);
    const escrow = await makeOffer(1);

    expect(await tokenBalance(vaultAta(escrow))).to.equal(BigInt(DEPOSIT));
    expect(await tokenBalance(makerAtaA)).to.equal(
      makerBefore - BigInt(DEPOSIT)
    );

    const state = await program.account.escrow.fetch(escrow);
    expect(state.seed.toNumber()).to.equal(1);
    expect(state.maker.equals(maker.publicKey)).to.equal(true);
    expect(state.mintA.equals(mintA)).to.equal(true);
    expect(state.mintB.equals(mintB)).to.equal(true);
    expect(state.receive.toNumber()).to.equal(RECEIVE);
  });

  it("take: taker pays token B, receives token A, accounts close", async () => {
    const escrow = escrowPda(1);
    const vault = vaultAta(escrow);
    const takerAtaA = getAssociatedTokenAddressSync(mintA, taker.publicKey);
    const makerAtaB = getAssociatedTokenAddressSync(mintB, maker.publicKey);
    const takerBBefore = await tokenBalance(takerAtaB);
    // The maker pays nothing in take (the taker pays the fee and any new
    // ATA rent), so the maker's lamports must grow by exactly the
    // vault + escrow rent.
    const makerLamportsBefore = await connection.getBalance(maker.publicKey);
    const rent =
      (await connection.getBalance(vault)) +
      (await connection.getBalance(escrow));

    await program.methods
      .take()
      .accountsPartial({
        taker: taker.publicKey,
        maker: maker.publicKey,
        mintA,
        mintB,
        takerAtaA,
        takerAtaB,
        makerAtaB,
        vault,
        escrow,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .signers([taker])
      .rpc();

    expect(await tokenBalance(takerAtaA)).to.equal(BigInt(DEPOSIT));
    expect(await tokenBalance(makerAtaB)).to.equal(BigInt(RECEIVE));
    expect(await tokenBalance(takerAtaB)).to.equal(
      takerBBefore - BigInt(RECEIVE)
    );
    // Vault and escrow are closed; rent returned to the maker.
    expect(await connection.getAccountInfo(vault)).to.equal(null);
    expect(await connection.getAccountInfo(escrow)).to.equal(null);
    expect(await connection.getBalance(maker.publicKey)).to.equal(
      makerLamportsBefore + rent
    );
  });

  it("refund: maker cancels and reclaims the deposit", async () => {
    const makerBefore = await tokenBalance(makerAtaA);
    const escrow = await makeOffer(2);
    const vault = vaultAta(escrow);
    expect(await tokenBalance(makerAtaA)).to.equal(
      makerBefore - BigInt(DEPOSIT)
    );

    await program.methods
      .refund()
      .accountsPartial({
        maker: maker.publicKey,
        mintA,
        makerAtaA,
        vault,
        escrow,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .signers([maker])
      .rpc();

    expect(await tokenBalance(makerAtaA)).to.equal(makerBefore);
    expect(await connection.getAccountInfo(vault)).to.equal(null);
    expect(await connection.getAccountInfo(escrow)).to.equal(null);
  });

  async function expectMakeRejected(
    seed: number,
    deposit: number,
    receive: number
  ) {
    const escrow = escrowPda(seed);
    try {
      await program.methods
        .make(
          new anchor.BN(seed),
          new anchor.BN(deposit),
          new anchor.BN(receive)
        )
        .accountsPartial({
          maker: maker.publicKey,
          mintA,
          mintB,
          makerAtaA,
          vault: vaultAta(escrow),
          escrow,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .signers([maker])
        .rpc();
      expect.fail("make with a zero amount should have failed");
    } catch (err) {
      expectAnchorError(err, "InvalidAmount", 6000);
    }
  }

  it("rejects a zero deposit", async () => {
    await expectMakeRejected(3, 0, RECEIVE);
  });

  it("rejects a zero receive amount", async () => {
    await expectMakeRejected(6, DEPOSIT, 0);
  });

  it("rejects refund by anyone but the maker", async () => {
    const escrow = await makeOffer(4);
    try {
      await program.methods
        .refund()
        .accountsPartial({
          maker: taker.publicKey,
          mintA,
          makerAtaA: getAssociatedTokenAddressSync(mintA, taker.publicKey),
          vault: vaultAta(escrow),
          escrow,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .signers([taker])
        .rpc();
      expect.fail("refund by a non-maker should have failed");
    } catch (err) {
      // The escrow PDA seeds embed the maker's key, so a non-maker
      // signer fails the seeds constraint first.
      expectAnchorError(err, "ConstraintSeeds", 2006);
    }
    // Clean up the still-open offer.
    await program.methods
      .refund()
      .accountsPartial({
        maker: maker.publicKey,
        mintA,
        makerAtaA,
        vault: vaultAta(escrow),
        escrow,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .signers([maker])
      .rpc();
  });

  it("rejects the maker taking their own offer", async () => {
    const escrow = await makeOffer(5);
    // The maker's token B ATA doubles as takerAtaB here; create it in
    // this test so the account set is otherwise valid and the test does
    // not depend on the take test having run first.
    const makerAtaB = (
      await getOrCreateAssociatedTokenAccount(
        connection,
        maker,
        mintB,
        maker.publicKey
      )
    ).address;
    try {
      await program.methods
        .take()
        .accountsPartial({
          taker: maker.publicKey,
          maker: maker.publicKey,
          mintA,
          mintB,
          takerAtaA: makerAtaA,
          takerAtaB: makerAtaB,
          makerAtaB,
          vault: vaultAta(escrow),
          escrow,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .signers([maker])
        .rpc();
      expect.fail("self-take should have failed");
    } catch (err) {
      // A self-take duplicates mutable accounts (taker == maker,
      // takerAtaB == makerAtaB), which Anchor's account validation
      // rejects before the handler's own SelfTake check can run.
      expectAnchorError(err, "ConstraintDuplicateMutableAccount", 2040);
    }
    // Clean up the still-open offer.
    await program.methods
      .refund()
      .accountsPartial({
        maker: maker.publicKey,
        mintA,
        makerAtaA,
        vault: vaultAta(escrow),
        escrow,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .signers([maker])
      .rpc();
  });
});
