mod common;

use common::{
    context::TestContext,
    ix,
    pda::{config_pda, sorted_mints},
    tokens::create_mint,
};
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::Transaction;
use turbine_q2_26_amm::state::Config;
use anchor_lang::AccountDeserialize;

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

#[test]
fn test_init_creates_config() {
    let mut ctx = TestContext::new();
    let (mint_a_kp, mint_b_kp) = sorted_mints();
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    // ensure ordering
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };
    let _ = (mint_a_kp, mint_b_kp);

    let seed = 1u64;
    let fee = 100u16;
    let ix = ix::initialize(&ctx.payer.pubkey(), &mint_a, &mint_b, seed, fee, None);
    let payer = ctx.payer.insecure_clone();
    send(&mut ctx, &[ix], &[&payer]);

    let (config_key, _) = config_pda(seed);
    let acc = ctx.svm.get_account(&config_key).expect("config missing");
    let config = Config::try_deserialize(&mut acc.data.as_slice()).unwrap();

    assert_eq!(config.seed, seed);
    assert_eq!(config.fee, fee);
    assert_eq!(config.mint_a, mint_a);
    assert_eq!(config.mint_b, mint_b);
    assert!(!config.locked);
    assert_eq!(config.reserve_a, 0);
    assert_eq!(config.reserve_b, 0);
    assert_eq!(config.total_liquidity, 0);
}

#[test]
fn test_init_stores_authority() {
    let mut ctx = TestContext::new();
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };

    let authority = solana_pubkey::Pubkey::new_unique();
    let seed = 42u64;
    let ix = ix::initialize(&ctx.payer.pubkey(), &mint_a, &mint_b, seed, 50, Some(authority));
    let payer = ctx.payer.insecure_clone();
    send(&mut ctx, &[ix], &[&payer]);

    let (config_key, _) = config_pda(seed);
    let acc = ctx.svm.get_account(&config_key).unwrap();
    let config = Config::try_deserialize(&mut acc.data.as_slice()).unwrap();
    assert_eq!(config.authority, Some(authority));
}

#[test]
fn test_init_rejects_invalid_fee() {
    let mut ctx = TestContext::new();
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };

    // fee == 10_000 (MAX_FEE_BASIS_POINTS) must be rejected
    let ix = ix::initialize(&ctx.payer.pubkey(), &mint_a, &mint_b, 99, 10_000, None);
    let payer = ctx.payer.insecure_clone();
    assert!(try_send(&mut ctx, &[ix], &[&payer]).is_err(), "fee=10000 should fail");
}

#[test]
fn test_init_rejects_reversed_mint_order() {
    let mut ctx = TestContext::new();
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    // intentionally swap so mint_a > mint_b
    let (big, small) = if mint_a > mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };

    let ix = ix::initialize(&ctx.payer.pubkey(), &big, &small, 77, 100, None);
    let payer = ctx.payer.insecure_clone();
    assert!(try_send(&mut ctx, &[ix], &[&payer]).is_err(), "reversed mints should fail");
}

#[test]
fn test_init_unique_seeds_create_separate_pools() {
    let mut ctx = TestContext::new();
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };

    let payer = ctx.payer.insecure_clone();
    for seed in [1u64, 2, 3] {
        let ix = ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, 30, None);
        send(&mut ctx, &[ix], &[&payer]);
        let (config_key, _) = config_pda(seed);
        assert!(ctx.svm.get_account(&config_key).is_some());
    }
}
