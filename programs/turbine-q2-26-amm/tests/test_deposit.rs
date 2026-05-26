mod common;

use anchor_lang::AccountDeserialize;
use common::{
    context::TestContext,
    ix,
    pda::{config_pda, position_pda, vault_ata},
    tokens::{create_mint, create_token_account, token_balance},
};
use solana_signer::Signer;
use solana_transaction::Transaction;
use turbine_q2_26_amm::state::{Config, Position};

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

struct PoolFixture {
    mint_a: solana_pubkey::Pubkey,
    mint_b: solana_pubkey::Pubkey,
    seed: u64,
}

fn setup_pool(ctx: &mut TestContext, seed: u64, fee: u16) -> PoolFixture {
    let mint_a = common::tokens::create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = common::tokens::create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };

    let payer = ctx.payer.insecure_clone();
    let init_ix = ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, fee, None);
    send(ctx, &[init_ix], &[&payer]);
    PoolFixture { mint_a, mint_b, seed }
}

#[test]
fn test_first_deposit_sets_reserves() {
    let mut ctx = TestContext::new();
    let pool = setup_pool(&mut ctx, 1, 100);
    let payer = ctx.payer.insecure_clone();

    let deposit_a = 1_000_000u64;
    let deposit_b = 2_000_000u64;
    create_token_account(&mut ctx.svm, &payer, &pool.mint_a, &payer.pubkey(), deposit_a);
    create_token_account(&mut ctx.svm, &payer, &pool.mint_b, &payer.pubkey(), deposit_b);

    let ix = ix::deposit(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, 0, deposit_a, deposit_b);
    send(&mut ctx, &[ix], &[&payer]);

    let (config_key, _) = config_pda(pool.seed);
    let acc = ctx.svm.get_account(&config_key).unwrap();
    let config = Config::try_deserialize(&mut acc.data.as_slice()).unwrap();

    assert_eq!(config.reserve_a, deposit_a);
    assert_eq!(config.reserve_b, deposit_b);
    assert!(config.total_liquidity > 0, "liquidity must be non-zero after first deposit");
}

#[test]
fn test_first_deposit_tokens_in_vault() {
    let mut ctx = TestContext::new();
    let pool = setup_pool(&mut ctx, 2, 100);
    let payer = ctx.payer.insecure_clone();

    let deposit_a = 500_000u64;
    let deposit_b = 500_000u64;
    create_token_account(&mut ctx.svm, &payer, &pool.mint_a, &payer.pubkey(), deposit_a);
    create_token_account(&mut ctx.svm, &payer, &pool.mint_b, &payer.pubkey(), deposit_b);

    let ix = ix::deposit(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, 0, deposit_a, deposit_b);
    send(&mut ctx, &[ix], &[&payer]);

    let (config_key, _) = config_pda(pool.seed);
    let vault_a = vault_ata(&config_key, &pool.mint_a);
    let vault_b = vault_ata(&config_key, &pool.mint_b);

    assert_eq!(token_balance(&ctx.svm, &vault_a), deposit_a);
    assert_eq!(token_balance(&ctx.svm, &vault_b), deposit_b);
}

#[test]
fn test_first_deposit_creates_position() {
    let mut ctx = TestContext::new();
    let pool = setup_pool(&mut ctx, 3, 0);
    let payer = ctx.payer.insecure_clone();

    create_token_account(&mut ctx.svm, &payer, &pool.mint_a, &payer.pubkey(), 1_000_000);
    create_token_account(&mut ctx.svm, &payer, &pool.mint_b, &payer.pubkey(), 1_000_000);

    let ix = ix::deposit(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, 0, 1_000_000, 1_000_000);
    send(&mut ctx, &[ix], &[&payer]);

    let (config_key, _) = config_pda(pool.seed);
    let (pos_key, _) = position_pda(&config_key, &payer.pubkey());
    let acc = ctx.svm.get_account(&pos_key).expect("position missing");
    let pos = Position::try_deserialize(&mut acc.data.as_slice()).unwrap();

    assert_eq!(pos.owner, payer.pubkey());
    assert!(pos.liquidity > 0);
}

#[test]
fn test_subsequent_deposit_proportional() {
    let mut ctx = TestContext::new();
    let pool = setup_pool(&mut ctx, 4, 0);
    let payer = ctx.payer.insecure_clone();

    // first deposit
    create_token_account(&mut ctx.svm, &payer, &pool.mint_a, &payer.pubkey(), 10_000_000);
    create_token_account(&mut ctx.svm, &payer, &pool.mint_b, &payer.pubkey(), 10_000_000);
    let ix1 = ix::deposit(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, 0, 1_000_000, 1_000_000);
    send(&mut ctx, &[ix1], &[&payer]);

    // read lp minted
    let (config_key, _) = config_pda(pool.seed);
    let acc = ctx.svm.get_account(&config_key).unwrap();
    let cfg_before = Config::try_deserialize(&mut acc.data.as_slice()).unwrap();
    let lp_before = cfg_before.total_liquidity;

    // second deposit — uses CMM::deposit path
    let ix2 = ix::deposit(
        &payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed,
        lp_before / 2,   // request half the existing liquidity
        1_000_000, 1_000_000,
    );
    send(&mut ctx, &[ix2], &[&payer]);

    let acc2 = ctx.svm.get_account(&config_key).unwrap();
    let cfg_after = Config::try_deserialize(&mut acc2.data.as_slice()).unwrap();

    assert!(cfg_after.total_liquidity > lp_before, "liquidity should grow");
    assert!(cfg_after.reserve_a > cfg_before.reserve_a);
    assert!(cfg_after.reserve_b > cfg_before.reserve_b);
}

#[test]
fn test_deposit_rejects_zero_amount() {
    let mut ctx = TestContext::new();
    let pool = setup_pool(&mut ctx, 5, 0);
    let payer = ctx.payer.insecure_clone();

    create_token_account(&mut ctx.svm, &payer, &pool.mint_a, &payer.pubkey(), 1_000_000);
    create_token_account(&mut ctx.svm, &payer, &pool.mint_b, &payer.pubkey(), 1_000_000);

    // first deposit
    let ix1 = ix::deposit(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, 0, 500_000, 500_000);
    send(&mut ctx, &[ix1], &[&payer]);

    // now try deposit with amount=0 on the proportional path
    let ix2 = ix::deposit(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, 0, 500_000, 500_000);
    // amount=0 should fail (require!(amount > 0))
    // NOTE: amount is 0 here because we pass it as 0 in the second arg
    let ix_zero = ix::deposit(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, 0, 0, 0);
    // max_a=0 && max_b=0 on first-deposit path triggers require!(max_a > 0 && max_b > 0)
    let _ = ix2; // silence warning
    assert!(try_send(&mut ctx, &[ix_zero], &[&payer]).is_err(), "zero-amount deposit should fail");
}

#[test]
fn test_deposit_on_locked_pool_fails() {
    let mut ctx = TestContext::new();
    let payer = ctx.payer.insecure_clone();

    // pool with authority so we can lock it
    let mint_a = create_mint(&mut ctx.svm, &payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };
    let seed = 6u64;

    let init_ix = ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, 0, Some(payer.pubkey()));
    send(&mut ctx, &[init_ix], &[&payer]);

    let lock_ix = ix::set_locked(&payer.pubkey(), seed, true);
    send(&mut ctx, &[lock_ix], &[&payer]);

    create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), 1_000_000);
    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 1_000_000);

    let dep_ix = ix::deposit(&payer.pubkey(), &mint_a, &mint_b, seed, 0, 100_000, 100_000);
    assert!(try_send(&mut ctx, &[dep_ix], &[&payer]).is_err(), "deposit on locked pool must fail");
}
