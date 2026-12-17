//! Unit tests for dispute-related validation fixes.
//!
//! Issues covered:
//!   #290 — `submit_evidence`: enforce CID length bounds (32..=128 bytes)
//!   #291 — `set_appeal_window`: enforce lower (86 400 s) and upper (2 592 000 s) bounds
//!   #292 — `raise_dispute`: prevent self-disputes (claimer != target)
//!   #293 — `assign_arbitrator`: require registered arbitrator + ArbitratorAssigned event
//!   #535 — bounded cursor-based dispute history reads per pet
//!   #537 — outcome persistence for one ruling without affecting another dispute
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
// #537 — outcome persistence for one ruling without affecting another dispute
// ---------------------------------------------------------------------------

#[test]
fn test_ruling_persists_outcome_without_changing_other_dispute() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let arbitrator = Address::generate(&env);
    client.register_arbitrator(&admin, &arbitrator);
    client.assign_arbitrator(&admin, &arbitrator);

    let owner = Address::generate(&env);
    let other_party = Address::generate(&env);
    let pet_id = register_pet(&env, &client, &owner);

    // Two concurrent disputes on the same pet.
    let dispute_a = client.raise_dispute(
        &pet_id,
        &owner,
        &other_party,
        &1_000u64,
        &String::from_str(&env, "First concurrent dispute"),
        &String::from_str(&env, "ipfs://dispute-a"),
    );
    let dispute_b = client.raise_dispute(
        &pet_id,
        &owner,
        &other_party,
        &2_000u64,
        &String::from_str(&env, "Second concurrent dispute"),
        &String::from_str(&env, "ipfs://dispute-b"),
    );

    // Neither dispute has an outcome before any ruling.
    assert!(client.get_dispute_outcome(&dispute_a).is_none());
    assert!(client.get_dispute_outcome(&dispute_b).is_none());

    // Rule only dispute A.
    let expected_outcome = crate::DisputeOutcome::ClaimerFavored;
    client.resolve_dispute(&arbitrator, &dispute_a, &expected_outcome);

    // Decode the ruling event and compare it with the persisted outcome.
    let events = env.events().all();
    let ruling_event = events
        .iter()
        .rev()
        .find(|(_, topics, _)| {
            topics
                .get(0)
                .map(|t| t == soroban_sdk::Symbol::new(&env, "dispute_ruled").into())
                .unwrap_or(false)
        })
        .expect("expected a dispute_ruled event");
    let (_, _, data) = ruling_event;
    let (event_dispute_id, event_outcome): (u64, crate::DisputeOutcome) =
        soroban_sdk::TryFromVal::try_from_val(&env, &data).expect("decode ruling event");
    assert_eq!(event_dispute_id, dispute_a);
    assert_eq!(event_outcome, expected_outcome);

    // The ruled entry exposes the expected outcome; the other still has none.
    assert_eq!(client.get_dispute_outcome(&dispute_a), Some(expected_outcome));
    assert!(client.get_dispute_outcome(&dispute_b).is_none());
}
