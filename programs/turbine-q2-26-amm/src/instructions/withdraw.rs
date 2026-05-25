use anchor_lang::prelude::*;

use anchor_spl::{
    associated_token::AssociatedToken,
    token_interface::{transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked},
};

use crate::{
    constants::{CONFIG_SEED, POSITION_SEED, PRECISION},
    error::AmmError,
    state::{Config, Position, Side},
    utils::cpmm::CMM,
};

#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub user: Signer<'info>,

    #[account(
        constraint = mint_a.key() < mint_b.key() @ AmmError::InvalidMintOrder,
        mint::token_program = token_program
    )]
    pub mint_a: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mint::token_program = token_program
    )]
    pub mint_b: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = mint_a,
        associated_token::authority = config,
        associated_token::token_program = token_program,
    )]
    pub vault_a: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        mut,
        associated_token::mint = mint_b,
        associated_token::authority = config,
        associated_token::token_program = token_program,
    )]
    pub vault_b: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        mut,
        has_one = mint_a,
        has_one = mint_b,
        seeds = [CONFIG_SEED, config.seed.to_le_bytes().as_ref()],
        bump = config.config_bump,
    )]
    pub config: Box<Account<'info, Config>>,

    #[account(
        mut,
        seeds = [POSITION_SEED, config.key().as_ref(), user.key().as_ref()],
        bump = position.bump,
        constraint = position.owner == user.key() @ AmmError::Unauthorized,
    )]
    pub position: Box<Account<'info, Position>>,

    #[account(
        mut,
        associated_token::mint = mint_a,
        associated_token::authority = user,
        associated_token::token_program = token_program,
    )]
    pub user_a: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        mut,
        associated_token::mint = mint_b,
        associated_token::authority = user,
        associated_token::token_program = token_program,
    )]
    pub user_b: Box<InterfaceAccount<'info, TokenAccount>>,

    pub token_program: Interface<'info, TokenInterface>,

    pub associated_token_program: Program<'info, AssociatedToken>,

    pub system_program: Program<'info, System>,
}

impl<'info> Withdraw<'info> {
    pub fn withdraw(&mut self, amount: u64, min_a: u64, min_b: u64) -> Result<()> {
        require!(!self.config.locked, AmmError::PoolLocked);
        require!(amount > 0, AmmError::InvalidAmount);
        require!(self.config.total_liquidity > 0, AmmError::NoLiquidity);
        require!(
            amount <= self.position.liquidity,
            AmmError::InsufficientBalance
        );

        self.position
            .settle(self.config.fee_growth_a, self.config.fee_growth_b)?;

        let amounts = CMM::withdraw(
            self.config.reserve_a,
            self.config.reserve_b,
            self.config.total_liquidity,
            amount,
            PRECISION,
        )
        .map_err(AmmError::from)?;

        require!(
            amounts.x >= min_a && amounts.y >= min_b,
            AmmError::SlippageExceeded
        );

        self.config.reserve_a = self
            .config
            .reserve_a
            .checked_sub(amounts.x)
            .ok_or(error!(AmmError::MathOverflow))?;
        self.config.reserve_b = self
            .config
            .reserve_b
            .checked_sub(amounts.y)
            .ok_or(error!(AmmError::MathOverflow))?;
        self.config.total_liquidity = self
            .config
            .total_liquidity
            .checked_sub(amount)
            .ok_or(error!(AmmError::MathOverflow))?;
        self.position.liquidity = self
            .position
            .liquidity
            .checked_sub(amount)
            .ok_or(error!(AmmError::MathOverflow))?;

        let fee_a = self.position.fee_owed_a;
        let fee_b = self.position.fee_owed_b;
        self.position.fee_owed_a = 0;
        self.position.fee_owed_b = 0;

        let payout_a = amounts
            .x
            .checked_add(fee_a)
            .ok_or(error!(AmmError::MathOverflow))?;
        let payout_b = amounts
            .y
            .checked_add(fee_b)
            .ok_or(error!(AmmError::MathOverflow))?;

        self.withdraw_tokens(Side::A, payout_a)?;
        self.withdraw_tokens(Side::B, payout_b)
    }

    fn withdraw_tokens(&self, side: Side, amount: u64) -> Result<()> {
        if amount == 0 {
            return Ok(());
        }

        let (from, to, mint, decimals) = match side {
            Side::A => (
                self.vault_a.to_account_info(),
                self.user_a.to_account_info(),
                self.mint_a.to_account_info(),
                self.mint_a.decimals,
            ),
            Side::B => (
                self.vault_b.to_account_info(),
                self.user_b.to_account_info(),
                self.mint_b.to_account_info(),
                self.mint_b.decimals,
            ),
        };

        let signer_seeds: &[&[&[u8]]] = &[&[
            CONFIG_SEED,
            &self.config.seed.to_le_bytes(),
            &[self.config.config_bump],
        ]];

        let cpi_accounts = TransferChecked {
            from,
            to,
            authority: self.config.to_account_info(),
            mint,
        };

        let cpi_ctx =
            CpiContext::new_with_signer(self.token_program.key(), cpi_accounts, signer_seeds);

        transfer_checked(cpi_ctx, amount, decimals)
    }
}
