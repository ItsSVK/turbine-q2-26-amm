mod common;

use anchor_lang::AccountDeserialize;
use common::{
    context::TestContext,
    ix,
    pda::{config_pda, position_pda},
    tokens::{create_mint, create_token_account, token_balance},
};
use solana_signer::Signer;
use solana_transaction::Transaction;
use turbine_q2_26_amm::{state::Position, SwapDirection};

fn send(ctx: &mut TestContext, ixs: &[solana_instruction::Instruction], signers: &[&solana_keypair::Keypair]) {
    let tx = Transaction::new_signed_with_payer(
        ixs,
        Some(&ctx.payer.pubkey()),
        signers,
        ctx.svm.latest_blockhash(),
    );
    ctx.svm.send_transaction(tx).unwrap();
}

fn try_send(ctx: &mut TestContext, ixs: &[solana_instruction::Instruction], signers: &[&solana_keypair::Keypair]) -> litesvm::types::TransactionResult {
    let tx = Transaction::new_signed_with_payer(
        ixs,
        Some(&ctx.payer.pubkey()),
        signers,
        ctx.svm.latest_blockhash(),
    );
    ctx.svm.send_transaction(tx)
}

/// Bootstrap pool, deposit, then perform several swaps to accrue fees.
fn setup_with_fees(
    ctx: &mut TestContext,
    seed: u64,
    fee_bps: u16,
) -> (solana_pubkey::Pubkey, solana_pubkey::Pubkey) {
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };
    let payer = ctx.payer.insecure_clone();

    send(ctx, &[ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, fee_bps, None)], &[&payer]);

    create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), 5_000_000);
    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 5_000_000);
    send(ctx, &[ix::deposit(&payer.pubkey(), &mint_a, &mint_b, seed, 0, 1_000_000, 1_000_000)], &[&payer]);

    // Perform several swaps to generate fee_growth (expire blockhash each time to avoid dedup)
    for _ in 0..5 {
        ctx.svm.expire_blockhash();
        let sw_ix = ix::swap(&payer.pubkey(), &mint_a, &mint_b, seed, SwapDirection::AtoB, 100_000, 1);
        send(ctx, &[sw_ix], &[&payer]);
    }

    (mint_a, mint_b)
}

#[test]
fn test_collect_fees_increases_user_balance() {
    let mut ctx = TestContext::new();
    let seed = 30u64;
    let (mint_a, mint_b) = setup_with_fees(&mut ctx, seed, 500); // 5% fee
    let payer = ctx.payer.insecure_clone();

    let user_a_ata = spl_associated_token_account_interface::address::get_associated_token_address(
        &payer.pubkey(), &mint_a,
    );
    let user_b_ata = spl_associated_token_account_interface::address::get_associated_token_address(
        &payer.pubkey(), &mint_b,
    );
    // Ensure user output ATAs exist (B may not if only AtoB swaps happened)
    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 0);

    let before_a = token_balance(&ctx.svm, &user_a_ata);

    let cf_ix = ix::collect_fees(&payer.pubkey(), &mint_a, &mint_b, seed);
    send(&mut ctx, &[cf_ix], &[&payer]);

    let after_a = token_balance(&ctx.svm, &user_a_ata);
    assert!(after_a > before_a, "collect_fees should transfer fee_a tokens to user");
}

#[test]
fn test_collect_fees_zeros_fee_owed() {
    let mut ctx = TestContext::new();
    let seed = 31u64;
    let (mint_a, mint_b) = setup_with_fees(&mut ctx, seed, 300);
    let payer = ctx.payer.insecure_clone();

    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 0);

    let cf_ix = ix::collect_fees(&payer.pubkey(), &mint_a, &mint_b, seed);
    send(&mut ctx, &[cf_ix], &[&payer]);

    let (config_key, _) = config_pda(seed);
    let (pos_key, _) = position_pda(&config_key, &payer.pubkey());
    let acc = ctx.svm.get_account(&pos_key).unwrap();
    let pos = Position::try_deserialize(&mut acc.data.as_slice()).unwrap();

    assert_eq!(pos.fee_owed_a, 0, "fee_owed_a should be zero after collection");
    assert_eq!(pos.fee_owed_b, 0, "fee_owed_b should be zero after collection");
}

#[test]
fn test_collect_fees_fails_when_no_fees_owed() {
    let mut ctx = TestContext::new();
    let seed = 32u64;
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };
    let payer = ctx.payer.insecure_clone();

    send(&mut ctx, &[ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, 0, None)], &[&payer]);

    create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), 1_000_000);
    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 1_000_000);
    send(&mut ctx, &[ix::deposit(&payer.pubkey(), &mint_a, &mint_b, seed, 0, 1_000_000, 1_000_000)], &[&payer]);

    // no swaps → no fee growth → no fees owed
    let cf_ix = ix::collect_fees(&payer.pubkey(), &mint_a, &mint_b, seed);
    assert!(
        try_send(&mut ctx, &[cf_ix], &[&payer]).is_err(),
        "collect_fees with nothing owed should fail (require!(fee_a > 0 || fee_b > 0))"
    );
}

#[test]
fn test_collect_fees_idempotent_after_second_call() {
    let mut ctx = TestContext::new();
    let seed = 33u64;
    let (mint_a, mint_b) = setup_with_fees(&mut ctx, seed, 500);
    let payer = ctx.payer.insecure_clone();

    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 0);

    // first collection — succeeds
    send(&mut ctx, &[ix::collect_fees(&payer.pubkey(), &mint_a, &mint_b, seed)], &[&payer]);

    // second call with no swaps in between — should fail (nothing new to collect)
    assert!(
        try_send(&mut ctx, &[ix::collect_fees(&payer.pubkey(), &mint_a, &mint_b, seed)], &[&payer]).is_err(),
        "second collect_fees with no new fees should fail"
    );
}
