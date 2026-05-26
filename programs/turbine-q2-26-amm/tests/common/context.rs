use litesvm::LiteSVM;
use solana_keypair::Keypair;
use solana_signer::Signer;

/// Path to the compiled program .so — resolved at compile time relative to this crate's manifest.
pub const PROGRAM_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/deploy/turbine_q2_26_amm.so"
);

pub struct TestContext {
    pub svm: LiteSVM,
    pub payer: Keypair,
}

impl TestContext {
    pub fn new() -> Self {
        let mut svm = LiteSVM::new();
        svm.add_program_from_file(turbine_q2_26_amm::ID, PROGRAM_PATH)
            .expect("failed to load AMM program — run `anchor build` first");

        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();

        Self { svm, payer }
    }
}
