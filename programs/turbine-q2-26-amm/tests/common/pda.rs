use solana_pubkey::Pubkey;
use spl_associated_token_account_interface::address::get_associated_token_address;
use turbine_q2_26_amm::{CONFIG_SEED, POSITION_SEED};

pub fn config_pda(seed: u64) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[CONFIG_SEED, &seed.to_le_bytes()],
        &turbine_q2_26_amm::ID,
    )
}

pub fn position_pda(config: &Pubkey, user: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[POSITION_SEED, config.as_ref(), user.as_ref()],
        &turbine_q2_26_amm::ID,
    )
}

/// ATA of `config` PDA for `mint`, using the classic SPL Token program.
pub fn vault_ata(config: &Pubkey, mint: &Pubkey) -> Pubkey {
    get_associated_token_address(config, mint)
}

/// Sorted mint pair so that `a.pubkey() < b.pubkey()` (required by the AMM).
pub fn sorted_mints() -> (solana_keypair::Keypair, solana_keypair::Keypair) {
    use solana_keypair::Keypair;
    use solana_signer::Signer;
    loop {
        let a = Keypair::new();
        let b = Keypair::new();
        if a.pubkey() < b.pubkey() {
            return (a, b);
        } else if b.pubkey() < a.pubkey() {
            return (b, a);
        }
    }
}
