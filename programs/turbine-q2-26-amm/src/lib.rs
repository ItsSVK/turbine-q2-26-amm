pub mod constants;
pub mod error;
pub mod instructions;
pub mod state;
pub mod utils;

use anchor_lang::prelude::*;

pub use constants::*;
pub use instructions::*;
pub use state::*;

declare_id!("FaVPh3ms8neZoFjHHueM7EyD3VEmsD1dhAT7EFfeWpbs");

#[program]
pub mod turbine_q2_26_amm {
    use super::*;

    pub fn initialize(
        ctx: Context<Init>,
        seed: u64,
        fee: u16,
        authority: Option<Pubkey>,
    ) -> Result<()> {
        ctx.accounts.init(seed, fee, authority, &ctx.bumps)
    }

    pub fn deposit(ctx: Context<Deposit>, amount: u64, max_a: u64, max_b: u64) -> Result<()> {
        ctx.accounts.deposit(amount, max_a, max_b, ctx.bumps)
    }

    pub fn withdraw(ctx: Context<Withdraw>, amount: u64, min_a: u64, min_b: u64) -> Result<()> {
        ctx.accounts.withdraw(amount, min_a, min_b)
    }

    pub fn swap(ctx: Context<Swap>, direction: SwapDirection, amount: u64, min: u64) -> Result<()> {
        ctx.accounts.swap(direction, amount, min)
    }

    pub fn collect_fees(ctx: Context<CollectFees>) -> Result<()> {
        ctx.accounts.collect_fees()
    }

    pub fn set_locked(ctx: Context<Admin>, locked: bool) -> Result<()> {
        ctx.accounts.set_locked(locked)
    }

    pub fn set_fee(ctx: Context<Admin>, fee: u16) -> Result<()> {
        ctx.accounts.set_fee(fee)
    }

    pub fn set_authority(ctx: Context<Admin>, authority: Option<Pubkey>) -> Result<()> {
        ctx.accounts.set_authority(authority)
    }
}
