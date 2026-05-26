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

struct Pool {
    mint_a: solana_pubkey::Pubkey,
    mint_b: solana_pubkey::Pubkey,
    seed: u64,
}

fn bootstrap(ctx: &mut TestContext, seed: u64, fee: u16, ra: u64, rb: u64) -> Pool {
    let mint_a = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &ctx.payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };
    let payer = ctx.payer.insecure_clone();

    send(ctx, &[ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, fee, None)], &[&payer]);

    create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), ra);
    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), rb);
    send(ctx, &[ix::deposit(&payer.pubkey(), &mint_a, &mint_b, seed, 0, ra, rb)], &[&payer]);

    Pool { mint_a, mint_b, seed }
}

fn lp_balance(ctx: &TestContext, config: &solana_pubkey::Pubkey, user: &solana_pubkey::Pubkey) -> u64 {
    let (pos_key, _) = position_pda(config, user);
    if let Some(acc) = ctx.svm.get_account(&pos_key) {
        Position::try_deserialize(&mut acc.data.as_slice()).unwrap().liquidity
    } else {
        0
    }
}

#[test]
fn test_withdraw_returns_tokens() {
    let mut ctx = TestContext::new();
    let pool = bootstrap(&mut ctx, 20, 0, 1_000_000, 1_000_000);
    let payer = ctx.payer.insecure_clone();
    let (config_key, _) = config_pda(pool.seed);

    let lp = lp_balance(&ctx, &config_key, &payer.pubkey());
    assert!(lp > 0);

    let user_a_before = token_balance(&ctx.svm, &spl_associated_token_account_interface::address::get_associated_token_address(&payer.pubkey(), &pool.mint_a));
    let user_b_before = token_balance(&ctx.svm, &spl_associated_token_account_interface::address::get_associated_token_address(&payer.pubkey(), &pool.mint_b));

    // withdraw half
    let wd_ix = ix::withdraw(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, lp / 2, 0, 0);
    send(&mut ctx, &[wd_ix], &[&payer]);

    let user_a_after = token_balance(&ctx.svm, &spl_associated_token_account_interface::address::get_associated_token_address(&payer.pubkey(), &pool.mint_a));
    let user_b_after = token_balance(&ctx.svm, &spl_associated_token_account_interface::address::get_associated_token_address(&payer.pubkey(), &pool.mint_b));

    assert!(user_a_after > user_a_before, "user should receive token A");
    assert!(user_b_after > user_b_before, "user should receive token B");
}

#[test]
fn test_withdraw_decrements_reserves() {
    let mut ctx = TestContext::new();
    let pool = bootstrap(&mut ctx, 21, 0, 2_000_000, 2_000_000);
    let payer = ctx.payer.insecure_clone();
    let (config_key, _) = config_pda(pool.seed);

    let cfg_before = {
        let acc = ctx.svm.get_account(&config_key).unwrap();
        Config::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };

    let lp = lp_balance(&ctx, &config_key, &payer.pubkey());
    let wd_ix = ix::withdraw(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, lp, 0, 0);
    send(&mut ctx, &[wd_ix], &[&payer]);

    let cfg_after = {
        let acc = ctx.svm.get_account(&config_key).unwrap();
        Config::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };

    assert!(cfg_after.reserve_a < cfg_before.reserve_a);
    assert!(cfg_after.reserve_b < cfg_before.reserve_b);
    assert!(cfg_after.total_liquidity < cfg_before.total_liquidity);
}

#[test]
fn test_withdraw_slippage_min_enforced() {
    let mut ctx = TestContext::new();
    let pool = bootstrap(&mut ctx, 22, 0, 1_000_000, 1_000_000);
    let payer = ctx.payer.insecure_clone();
    let (config_key, _) = config_pda(pool.seed);

    let lp = lp_balance(&ctx, &config_key, &payer.pubkey());
    // Request absurdly high min_a — must fail
    let wd_ix = ix::withdraw(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, lp, u64::MAX, 0);
    assert!(try_send(&mut ctx, &[wd_ix], &[&payer]).is_err(), "impossible min_a should fail");
}

#[test]
fn test_withdraw_more_than_position_fails() {
    let mut ctx = TestContext::new();
    let pool = bootstrap(&mut ctx, 23, 0, 1_000_000, 1_000_000);
    let payer = ctx.payer.insecure_clone();
    let (config_key, _) = config_pda(pool.seed);

    let lp = lp_balance(&ctx, &config_key, &payer.pubkey());
    let wd_ix = ix::withdraw(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, lp + 1, 0, 0);
    assert!(try_send(&mut ctx, &[wd_ix], &[&payer]).is_err(), "over-withdraw should fail");
}

#[test]
fn test_full_withdraw_empties_vaults() {
    let mut ctx = TestContext::new();
    let pool = bootstrap(&mut ctx, 24, 0, 1_000_000, 1_000_000);
    let payer = ctx.payer.insecure_clone();
    let (config_key, _) = config_pda(pool.seed);

    let lp = lp_balance(&ctx, &config_key, &payer.pubkey());
    let wd_ix = ix::withdraw(&payer.pubkey(), &pool.mint_a, &pool.mint_b, pool.seed, lp, 0, 0);
    send(&mut ctx, &[wd_ix], &[&payer]);

    let vault_a = vault_ata(&config_key, &pool.mint_a);
    let vault_b = vault_ata(&config_key, &pool.mint_b);
    assert_eq!(token_balance(&ctx.svm, &vault_a), 0, "vault A should be empty after full withdrawal");
    assert_eq!(token_balance(&ctx.svm, &vault_b), 0, "vault B should be empty after full withdrawal");
}

#[test]
fn test_withdraw_on_locked_pool_fails() {
    let mut ctx = TestContext::new();
    let payer = ctx.payer.insecure_clone();
    let seed = 25u64;

    let mint_a = create_mint(&mut ctx.svm, &payer, 6);
    let mint_b = create_mint(&mut ctx.svm, &payer, 6);
    let (mint_a, mint_b) = if mint_a < mint_b { (mint_a, mint_b) } else { (mint_b, mint_a) };

    send(&mut ctx, &[ix::initialize(&payer.pubkey(), &mint_a, &mint_b, seed, 0, Some(payer.pubkey()))], &[&payer]);
    create_token_account(&mut ctx.svm, &payer, &mint_a, &payer.pubkey(), 1_000_000);
    create_token_account(&mut ctx.svm, &payer, &mint_b, &payer.pubkey(), 1_000_000);
    send(&mut ctx, &[ix::deposit(&payer.pubkey(), &mint_a, &mint_b, seed, 0, 1_000_000, 1_000_000)], &[&payer]);

    send(&mut ctx, &[ix::set_locked(&payer.pubkey(), seed, true)], &[&payer]);

    let (config_key, _) = config_pda(seed);
    let lp = lp_balance(&ctx, &config_key, &payer.pubkey());
    let wd_ix = ix::withdraw(&payer.pubkey(), &mint_a, &mint_b, seed, lp, 0, 0);
    assert!(try_send(&mut ctx, &[wd_ix], &[&payer]).is_err(), "withdraw on locked pool must fail");
}
