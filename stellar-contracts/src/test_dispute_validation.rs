//! Unit tests for dispute-related validation fixes.
//!
//! Issues covered:
//!   #290 — `submit_evidence`: enforce CID length bounds (32..=128 bytes)
//!   #291 — `set_appeal_window`: enforce lower (86 400 s) and upper (2 592 000 s) bounds
//!   #292 — `raise_dispute`: prevent self-disputes (claimer != target)
//!   #293 — `assign_arbitrator`: require registered arbitrator + ArbitratorAssigned event
//!   #535 — bounded cursor-based dispute history reads per pet
use crate::{Gender, KoraContract, KoraContractClient, PrivacyLevel, Species};
use soroban_sdk::{testutils::Address as _, Address, BytesN, Env, String};

// ---------------------------------------------------------------------------
// Shared setup helpers
// ---------------------------------------------------------------------------

/// Registers a minimal pet and returns the `pet_id`.
fn register_pet(env: &Env, client: &KoraContractClient, owner: &Address) -> u64 {
    client.register_pet(
        owner,
        &String::from_str(env, "Rex"),
        &String::from_str(env, "2020-05-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(env, "Black"),
        &String::from_str(env, "German Shepherd"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    )
}

// ---------------------------------------------------------------------------
// #292 — self-dispute prevention
// ---------------------------------------------------------------------------

#[test]
#[should_panic(expected = "InvalidInput")]
fn test_raise_dispute_self_dispute_panics() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let pet_id = register_pet(&env, &client, &owner);

    // claimer == target — must panic with InvalidInput
    client.raise_dispute(
        &pet_id,
        &owner, // claimer
        &owner, // target (same address!)
        &500u64,
        &String::from_str(&env, "Self dispute attempt"),
        &String::from_str(&env, "ipfs://evidence"),
    );
}

#[test]
fn test_raise_dispute_distinct_parties_succeeds() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let other_party = Address::generate(&env);
    let pet_id = register_pet(&env, &client, &owner);

    // claimer != target — must succeed
    let dispute_id = client.raise_dispute(
        &pet_id,
        &owner,
        &other_party,
        &1_000u64,
        &String::from_str(&env, "Pet not delivered as agreed"),
        &String::from_str(&env, "ipfs://initial-evidence"),
    );

    let dispute = client.get_dispute(&dispute_id).unwrap();
    assert_eq!(dispute.claimer, owner);
    assert_eq!(dispute.target, other_party);
}

// ---------------------------------------------------------------------------
// #290 — submit_evidence CID length bounds
//
// The CID length guard fires before the dispute-phase check, so calling
// submit_evidence on a freshly-raised (Pending) dispute is sufficient to
// trigger the CID validation error.
// ---------------------------------------------------------------------------

#[test]
#[should_panic(expected = "InvalidInput")]
fn test_submit_evidence_empty_cid_panics() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let other_party = Address::generate(&env);
    let pet_id = register_pet(&env, &client, &owner);

    let dispute_id = client.raise_dispute(
        &pet_id,
        &owner,
        &other_party,
        &500u64,
        &String::from_str(&env, "Reason"),
        &String::from_str(&env, "ipfs://initial"),
    );

    // CID is empty (len=0) — must panic with InvalidInput before phase check
    client.submit_evidence(
        &dispute_id,
        &other_party,
        &String::from_str(&env, ""),
        &BytesN::from_array(&env, &[0u8; 32]),
    );
}

#[test]
#[should_panic(expected = "InvalidInput")]
fn test_submit_evidence_short_cid_panics() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let other_party = Address::generate(&env);
    let pet_id = register_pet(&env, &client, &owner);

    let dispute_id = client.raise_dispute(
        &pet_id,
        &owner,
        &other_party,
        &500u64,
        &String::from_str(&env, "Reason"),
        &String::from_str(&env, "ipfs://initial"),
    );

    // 11-character CID — below the 32-byte minimum — must panic
    client.submit_evidence(
        &dispute_id,
        &other_party,
        &String::from_str(&env, "shortcid123"),
        &BytesN::from_array(&env, &[0u8; 32]),
    );
}

#[test]
#[should_panic(expected = "InvalidInput")]
fn test_submit_evidence_oversized_cid_panics() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let other_party = Address::generate(&env);
    let pet_id = register_pet(&env, &client, &owner);

    let dispute_id = client.raise_dispute(
        &pet_id,
        &owner,
        &other_party,
        &500u64,
        &String::from_str(&env, "Reason"),
        &String::from_str(&env, "ipfs://initial"),
    );

    // Build a 129-character string — above the 128-byte maximum — must panic.
    // We construct it as a Rust std::string::String and convert to soroban String.
    let long_cid: std::string::String = std::iter::repeat('Q').take(129).collect();
    client.submit_evidence(
        &dispute_id,
        &other_party,
        &String::from_str(&env, &long_cid),
        &BytesN::from_array(&env, &[0u8; 32]),
    );
}

// ---------------------------------------------------------------------------
// #293 — assign_arbitrator requires registered arbitrator
// ---------------------------------------------------------------------------

#[test]
#[should_panic(expected = "InvalidInput")]
fn test_assign_unregistered_arbitrator_panics() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let random_address = Address::generate(&env);

    // `random_address` was never registered — must panic with InvalidInput
    client.assign_arbitrator(&admin, &random_address);
}

#[test]
fn test_assign_registered_arbitrator_succeeds() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let arbitrator = Address::generate(&env);

    // First register, then assign — must succeed
    client.register_arbitrator(&admin, &arbitrator);
    client.assign_arbitrator(&admin, &arbitrator);

    // Verify the arbitrator is stored
    let stored = client.get_arbitrator().unwrap();
    assert_eq!(stored, arbitrator);
}

#[test]
fn test_register_arbitrator_by_admin_succeeds() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let arbitrator = Address::generate(&env);
    client.register_arbitrator(&admin, &arbitrator);

    // Registration alone must not assign the arbitrator
    assert!(client.get_arbitrator().is_none());
}

// ---------------------------------------------------------------------------
// #535 — bounded cursor-based dispute history reads per pet
// ---------------------------------------------------------------------------

#[test]
fn test_pet_dispute_history_bounded_cursor_excludes_other_pets_and_holes() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let other_party = Address::generate(&env);

    let pet_a = register_pet(&env, &client, &owner);
    let pet_b = register_pet(&env, &client, &owner);

    // Interleave disputes across two pets so the per-pet index is non-contiguous.
    let a1 = client.raise_dispute(
        &pet_a,
        &owner,
        &other_party,
        &100u64,
        &String::from_str(&env, "a1"),
        &String::from_str(&env, "ipfs://a1"),
    );
    let _b1 = client.raise_dispute(
        &pet_b,
        &owner,
        &other_party,
        &200u64,
        &String::from_str(&env, "b1"),
        &String::from_str(&env, "ipfs://b1"),
    );
    let a2 = client.raise_dispute(
        &pet_a,
        &owner,
        &other_party,
        &300u64,
        &String::from_str(&env, "a2"),
        &String::from_str(&env, "ipfs://a2"),
    );
    let _b2 = client.raise_dispute(
        &pet_b,
        &owner,
        &other_party,
        &400u64,
        &String::from_str(&env, "b2"),
        &String::from_str(&env, "ipfs://b2"),
    );
    let a3 = client.raise_dispute(
        &pet_a,
        &owner,
        &other_party,
        &500u64,
        &String::from_str(&env, "a3"),
        &String::from_str(&env, "ipfs://a3"),
    );

    // Enumerate pet_a's history in bounded pages using the cursor.
    let mut seen: std::vec::Vec<u64> = std::vec::Vec::new();
    let mut cursor: u64 = 0;
    loop {
        let page = client.get_pet_disputes_bounded(&pet_a, &cursor, &2u32);
        if page.is_empty() {
            break;
        }
        for id in page.iter() {
            seen.push(id);
        }
        cursor = *seen.last().unwrap();
    }

    // Only pet_a's disputes appear, in order, with no pet_b entries or holes.
    assert_eq!(seen, std::vec![a1, a2, a3]);
}
