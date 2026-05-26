use litesvm::LiteSVM;
use solana_account::Account;
use solana_keypair::Keypair;
use solana_program_option::COption;
use solana_program_pack::Pack;
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::Transaction;
use spl_associated_token_account_interface::address::get_associated_token_address;
use spl_token_interface::{
    state::{Account as TokenAccount, AccountState, Mint},
    ID as TOKEN_PROGRAM_ID,
};

/// Create a SPL Token mint and return its pubkey. The payer becomes the mint authority.
pub fn create_mint(svm: &mut LiteSVM, payer: &Keypair, decimals: u8) -> Pubkey {
    let mint_kp = Keypair::new();
    let mint_pk = mint_kp.pubkey();
    let mint_rent = svm.minimum_balance_for_rent_exemption(Mint::LEN);

    let create_ix = solana_system_interface::instruction::create_account(
        &payer.pubkey(),
        &mint_pk,
        mint_rent,
        Mint::LEN as u64,
        &TOKEN_PROGRAM_ID,
    );
    let init_ix = spl_token_interface::instruction::initialize_mint2(
        &TOKEN_PROGRAM_ID,
        &mint_pk,
        &payer.pubkey(),
        None,
        decimals,
    )
    .unwrap();

    let tx = Transaction::new_signed_with_payer(
        &[create_ix, init_ix],
        Some(&payer.pubkey()),
        &[payer, &mint_kp],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).expect("create_mint failed");
    mint_pk
}

/// Create an ATA for `owner` / `mint` and mint `amount` tokens into it.
/// Uses the set_account shortcut so no extra signers are needed.
pub fn create_token_account(
    svm: &mut LiteSVM,
    payer: &Keypair,
    mint: &Pubkey,
    owner: &Pubkey,
    amount: u64,
) -> Pubkey {
    let ata = get_associated_token_address(owner, mint);

    let mut data = [0u8; TokenAccount::LEN];
    TokenAccount::pack(
        TokenAccount {
            mint: *mint,
            owner: *owner,
            amount,
            delegate: COption::None,
            state: AccountState::Initialized,
            is_native: COption::None,
            delegated_amount: 0,
            close_authority: COption::None,
        },
        &mut data,
    )
    .unwrap();

    svm.set_account(
        ata,
        Account {
            lamports: svm.minimum_balance_for_rent_exemption(TokenAccount::LEN),
            data: data.to_vec(),
            owner: TOKEN_PROGRAM_ID,
            executable: false,
            rent_epoch: 0,
        },
    )
    .unwrap();

    // Also make sure the mint account reflects this supply.
    // We reconstruct the mint with updated supply.
    let mint_acc = svm.get_account(mint).expect("mint account missing");
    let mut mint_state = Mint::unpack(&mint_acc.data).unwrap();
    mint_state.supply = mint_state.supply.saturating_add(amount);
    let mut mint_data = [0u8; Mint::LEN];
    Mint::pack(mint_state, &mut mint_data).unwrap();
    svm.set_account(
        *mint,
        Account {
            lamports: mint_acc.lamports,
            data: mint_data.to_vec(),
            owner: TOKEN_PROGRAM_ID,
            executable: false,
            rent_epoch: 0,
        },
    )
    .unwrap();

    ata
}

/// Read the token balance of an ATA.
pub fn token_balance(svm: &LiteSVM, ata: &Pubkey) -> u64 {
    let acc = svm.get_account(ata).expect("token account missing");
    TokenAccount::unpack(&acc.data).unwrap().amount
}

/// Approve a delegate so the program can pull tokens on behalf of `owner`.
pub fn approve_delegate(
    svm: &mut LiteSVM,
    payer: &Keypair,
    owner: &Keypair,
    ata: &Pubkey,
    delegate: &Pubkey,
    amount: u64,
) {
    let ix = spl_token_interface::instruction::approve(
        &TOKEN_PROGRAM_ID,
        ata,
        delegate,
        &owner.pubkey(),
        &[],
        amount,
    )
    .unwrap();
    let tx = Transaction::new_signed_with_payer(
        &[ix],
        Some(&payer.pubkey()),
        &[payer, owner],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).expect("approve_delegate failed");
}
