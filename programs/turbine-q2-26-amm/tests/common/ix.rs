/// Instruction builders — each returns a `solana_instruction::Instruction`
/// ready to drop into `Transaction::new_signed_with_payer`.
use anchor_lang::{system_program::ID as SYSTEM_PROGRAM_ID, InstructionData, ToAccountMetas};
use solana_instruction::Instruction;
use solana_pubkey::Pubkey;
use spl_associated_token_account_interface::{address::get_associated_token_address, program::ID as ATA_PROGRAM_ID};
use spl_token_interface::ID as TOKEN_PROGRAM_ID;
use turbine_q2_26_amm::instruction as ix_data;

use crate::common::pda::{config_pda, position_pda, vault_ata};

pub fn initialize(
    payer: &Pubkey,
    mint_a: &Pubkey,
    mint_b: &Pubkey,
    seed: u64,
    fee: u16,
    authority: Option<Pubkey>,
) -> Instruction {
    let (config, _) = config_pda(seed);
    let accounts = turbine_q2_26_amm::accounts::Init {
        initializer: *payer,
        mint_a: *mint_a,
        mint_b: *mint_b,
        vault_a_ata: vault_ata(&config, mint_a),
        vault_b_ata: vault_ata(&config, mint_b),
        config,
        associated_token_program: ATA_PROGRAM_ID,
        token_program: TOKEN_PROGRAM_ID,
        system_program: SYSTEM_PROGRAM_ID,
    };
    Instruction {
        program_id: turbine_q2_26_amm::ID,
        accounts: accounts.to_account_metas(None),
        data: ix_data::Initialize { seed, fee, authority }.data(),
    }
}

pub fn deposit(
    depositor: &Pubkey,
    mint_a: &Pubkey,
    mint_b: &Pubkey,
    seed: u64,
    amount: u64,
    max_a: u64,
    max_b: u64,
) -> Instruction {
    let (config, _) = config_pda(seed);
    let (position, _) = position_pda(&config, depositor);
    let accounts = turbine_q2_26_amm::accounts::Deposit {
        depositor: *depositor,
        mint_a: *mint_a,
        mint_b: *mint_b,
        depositor_a_ata: get_associated_token_address(depositor, mint_a),
        depositor_b_ata: get_associated_token_address(depositor, mint_b),
        vault_a_ata: vault_ata(&config, mint_a),
        vault_b_ata: vault_ata(&config, mint_b),
        config,
        position,
        associated_token_program: ATA_PROGRAM_ID,
        token_program: TOKEN_PROGRAM_ID,
        system_program: SYSTEM_PROGRAM_ID,
    };
    Instruction {
        program_id: turbine_q2_26_amm::ID,
        accounts: accounts.to_account_metas(None),
        data: ix_data::Deposit { amount, max_a, max_b }.data(),
    }
}

pub fn withdraw(
    user: &Pubkey,
    mint_a: &Pubkey,
    mint_b: &Pubkey,
    seed: u64,
    amount: u64,
    min_a: u64,
    min_b: u64,
) -> Instruction {
    let (config, _) = config_pda(seed);
    let (position, _) = position_pda(&config, user);
    let accounts = turbine_q2_26_amm::accounts::Withdraw {
        user: *user,
        mint_a: *mint_a,
        mint_b: *mint_b,
        vault_a: vault_ata(&config, mint_a),
        vault_b: vault_ata(&config, mint_b),
        config,
        position,
        user_a: get_associated_token_address(user, mint_a),
        user_b: get_associated_token_address(user, mint_b),
        token_program: TOKEN_PROGRAM_ID,
        associated_token_program: ATA_PROGRAM_ID,
        system_program: SYSTEM_PROGRAM_ID,
    };
    Instruction {
        program_id: turbine_q2_26_amm::ID,
        accounts: accounts.to_account_metas(None),
        data: ix_data::Withdraw { amount, min_a, min_b }.data(),
    }
}

pub fn swap(
    user: &Pubkey,
    mint_a: &Pubkey,
    mint_b: &Pubkey,
    seed: u64,
    direction: turbine_q2_26_amm::SwapDirection,
    amount: u64,
    min: u64,
) -> Instruction {
    let (config, _) = config_pda(seed);
    let accounts = turbine_q2_26_amm::accounts::Swap {
        user: *user,
        mint_a: *mint_a,
        mint_b: *mint_b,
        vault_a: vault_ata(&config, mint_a),
        vault_b: vault_ata(&config, mint_b),
        config,
        user_a: get_associated_token_address(user, mint_a),
        user_b: get_associated_token_address(user, mint_b),
        token_program: TOKEN_PROGRAM_ID,
    };
    Instruction {
        program_id: turbine_q2_26_amm::ID,
        accounts: accounts.to_account_metas(None),
        data: ix_data::Swap { direction, amount, min }.data(),
    }
}

pub fn collect_fees(user: &Pubkey, mint_a: &Pubkey, mint_b: &Pubkey, seed: u64) -> Instruction {
    let (config, _) = config_pda(seed);
    let (position, _) = position_pda(&config, user);
    let accounts = turbine_q2_26_amm::accounts::CollectFees {
        user: *user,
        mint_a: *mint_a,
        mint_b: *mint_b,
        vault_a: vault_ata(&config, mint_a),
        vault_b: vault_ata(&config, mint_b),
        config,
        position,
        user_a: get_associated_token_address(user, mint_a),
        user_b: get_associated_token_address(user, mint_b),
        token_program: TOKEN_PROGRAM_ID,
    };
    Instruction {
        program_id: turbine_q2_26_amm::ID,
        accounts: accounts.to_account_metas(None),
        data: ix_data::CollectFees {}.data(),
    }
}

pub fn set_locked(authority: &Pubkey, seed: u64, locked: bool) -> Instruction {
    let (config, _) = config_pda(seed);
    let accounts = turbine_q2_26_amm::accounts::Admin {
        authority: *authority,
        config,
    };
    Instruction {
        program_id: turbine_q2_26_amm::ID,
        accounts: accounts.to_account_metas(None),
        data: ix_data::SetLocked { locked }.data(),
    }
}
