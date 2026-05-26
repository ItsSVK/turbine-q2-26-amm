mod common;

use anchor_lang::AccountDeserialize;
use common::{
    context::TestContext,
    ix,
    pda::{config_pda, vault_ata},
    tokens::{create_mint, create_token_account, token_balance},
};
use solana_signer::Signer;
use solana_transaction::Transaction;
use turbine_q2_26_amm::{state::Config, SwapDirection};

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

/// Initialise pool + first deposit, return (mint_a, mint_b, seed).
fn bootstrap(
    ctx: &mut TestContext,
    seed: u64,
    fee: u16,
    reserve_a: u64,
    reserve_b: u64,
) -> (solana_pubkey::Pubkey, solana_pubkey::Pubkey) {
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };
    let payer = ctx.payer.insecure_clone();

    let init_ix = ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, fee, None);
    send(ctx, &[init_ix], &[&payer]);

    // fund depositor ATAs
    create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), reserve_a);
    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), reserve_b);

    let dep_ix = ix::deposit(&payer.pubkey(), &mint_a, &mint_b, seed, 0, reserve_a, reserve_b);
    send(ctx, &[dep_ix], &[&payer]);

    (mint_a, mint_b)
}

#[test]
fn test_swap_a_to_b_reduces_reserve_b() {
    let mut ctx = TestContext::new();
    let seed = 10u64;
    let (mint_a, mint_b) = bootstrap(&mut ctx, seed, 0, 1_000_000, 1_000_000);
    let payer = ctx.payer.insecure_clone();

    // give user some token A to swap
    create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), 0);
    // We already have the ATA from deposit; top it up via set_account is simplest.
    // Re-use existing ATA (created in bootstrap) which now has 0 balance after deposit.
    // Mint more A into user ATA.
    let swap_amount = 100_000u64;
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), swap_amount);

    let (config_key, _) = config_pda(seed);
    let vault_b = vault_ata(&config_key, &mint_b);
    let vault_b_before = token_balance(&ctx.svm, &vault_b);

    let sw_ix = ix::swap(&payer.pubkey(), &mint_a, &mint_b, seed, SwapDirection::AtoB, swap_amount, 1);
    send(&mut ctx, &[sw_ix], &[&payer]);

    let vault_b_after = token_balance(&ctx.svm, &vault_b);
    assert!(vault_b_after < vault_b_before, "vault_b should decrease after AtoB swap");
}

#[test]
fn test_swap_b_to_a_reduces_reserve_a() {
    let mut ctx = TestContext::new();
    let seed = 11u64;
    let (mint_a, mint_b) = bootstrap(&mut ctx, seed, 0, 1_000_000, 1_000_000);
    let payer = ctx.payer.insecure_clone();

    let swap_amount = 50_000u64;
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), swap_amount);
    // user_a ATA must exist for the output
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), 0);

    let (config_key, _) = config_pda(seed);
    let vault_a = vault_ata(&config_key, &mint_a);
    let vault_a_before = token_balance(&ctx.svm, &vault_a);

    let sw_ix = ix::swap(&payer.pubkey(), &mint_a, &mint_b, seed, SwapDirection::BtoA, swap_amount, 1);
    send(&mut ctx, &[sw_ix], &[&payer]);

    let vault_a_after = token_balance(&ctx.svm, &vault_a);
    assert!(vault_a_after < vault_a_before, "vault_a should decrease after BtoA swap");
}

#[test]
fn test_swap_updates_reserves_in_config() {
    let mut ctx = TestContext::new();
    let seed = 12u64;
    let (mint_a, mint_b) = bootstrap(&mut ctx, seed, 0, 1_000_000, 2_000_000);
    let payer = ctx.payer.insecure_clone();

    let (config_key, _) = config_pda(seed);
    let cfg_before = {
        let acc = ctx.svm.get_account(&config_key).unwrap();
        Config::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };

    let swap_amount = 200_000u64;
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), swap_amount);
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 0);

    let sw_ix = ix::swap(&payer.pubkey(), &mint_a, &mint_b, seed, SwapDirection::AtoB, swap_amount, 1);
    send(&mut ctx, &[sw_ix], &[&payer]);

    let cfg_after = {
        let acc = ctx.svm.get_account(&config_key).unwrap();
        Config::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };

    assert!(cfg_after.reserve_a > cfg_before.reserve_a, "reserve_a must grow on AtoB");
    assert!(cfg_after.reserve_b < cfg_before.reserve_b, "reserve_b must fall on AtoB");
}

#[test]
fn test_swap_respects_slippage_min() {
    let mut ctx = TestContext::new();
    let seed = 13u64;
    let (mint_a, mint_b) = bootstrap(&mut ctx, seed, 0, 1_000_000, 1_000_000);
    let payer = ctx.payer.insecure_clone();

    let swap_amount = 100_000u64;
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), swap_amount);
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 0);

    // min = u64::MAX is impossible to satisfy
    let sw_ix = ix::swap(&payer.pubkey(), &mint_a, &mint_b, seed, SwapDirection::AtoB, swap_amount, u64::MAX);
    assert!(try_send(&mut ctx, &[sw_ix], &[&payer]).is_err(), "impossible min_out should fail");
}

#[test]
fn test_swap_fails_on_empty_pool() {
    let mut ctx = TestContext::new();
    let payer = ctx.payer.insecure_clone();
    let seed = 14u64;
    let mint_a = create_mint(&mut ctx.svm, &payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };

    let init_ix = ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, 0, None);
    send(&mut ctx, &[init_ix], &[&payer]);

    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), 100_000);
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 0);

    let sw_ix = ix::swap(&payer.pubkey(), &mint_a, &mint_b, seed, SwapDirection::AtoB, 100_000, 1);
    assert!(try_send(&mut ctx, &[sw_ix], &[&payer]).is_err(), "swap on empty pool should fail");
}

#[test]
fn test_swap_accrues_fee_growth() {
    let mut ctx = TestContext::new();
    let seed = 15u64;
    let (mint_a, mint_b) = bootstrap(&mut ctx, seed, 300, 1_000_000, 1_000_000); // 3% fee
    let payer = ctx.payer.insecure_clone();

    let (config_key, _) = config_pda(seed);
    let fee_growth_before = {
        let acc = ctx.svm.get_account(&config_key).unwrap();
        Config::try_deserialize(&mut acc.data.as_slice()).unwrap().fee_growth_a
    };

    let swap_amount = 100_000u64;
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), swap_amount);
    common::tokens::create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 0);

    let sw_ix = ix::swap(&payer.pubkey(), &mint_a, &mint_b, seed, SwapDirection::AtoB, swap_amount, 1);
    send(&mut ctx, &[sw_ix], &[&payer]);

    let fee_growth_after = {
        let acc = ctx.svm.get_account(&config_key).unwrap();
        Config::try_deserialize(&mut acc.data.as_slice()).unwrap().fee_growth_a
    };

    assert!(fee_growth_after > fee_growth_before, "fee_growth_a should increase after AtoB swap with fee");
}
