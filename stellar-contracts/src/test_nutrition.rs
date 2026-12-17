use crate::*;
use soroban_sdk::{
    testutils::{Address as _, Events, Ledger},
    xdr::ContractEventBody,
    Address, Env, String, Symbol, TryFromVal, TryIntoVal, Val, Vec,
};

#[test]
fn test_set_and_get_diet_plan() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    let mut restrictions = Vec::new(&env);
    restrictions.push_back(String::from_str(&env, "No corn"));

    let mut allergies = Vec::new(&env);
    allergies.push_back(String::from_str(&env, "Chicken"));

    let ok = client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Dry Kibble"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &350u32,
        &1200u32,
        &restrictions,
        &allergies,
    );

    assert!(ok);

    let history = client.get_diet_history(&pet_id);
    assert_eq!(history.len(), 1);
    let plan = history.get(0).unwrap();
    assert_eq!(plan.pet_id, pet_id);
    assert_eq!(plan.food_type, String::from_str(&env, "Dry Kibble"));
    assert_eq!(plan.calories_per_serving, 350u32);
    assert_eq!(plan.daily_target_calories, 1200u32);
}

#[test]
fn test_weight_entries_and_pet_update() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Luna"),
        &String::from_str(&env, "2021-03-20"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Siamese"),
        &String::from_str(&env, "Cream"),
        &6u32,
        &None,
        &PrivacyLevel::Public,
    );

    let ok1 = client.add_weight_entry(&pet_id, &7u32);
    assert!(ok1);
    let ok2 = client.add_weight_entry(&pet_id, &8u32);
    assert!(ok2);

    let w_history = client.get_weight_history(&pet_id);
    assert_eq!(w_history.len(), 2);

    let profile = client.get_pet(&pet_id, &owner).unwrap();
    assert_eq!(profile.weight, 8u32);
}

/// Issue #71: a zero-gram weight entry is not a real measurement and would
/// corrupt dosage calculators and weight-history graphs — must be rejected.
#[test]
#[should_panic(expected = "InvalidInput")]
fn test_add_weight_entry_rejects_zero_weight() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Luna"),
        &String::from_str(&env, "2021-03-20"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Siamese"),
        &String::from_str(&env, "Cream"),
        &6u32,
        &None,
        &PrivacyLevel::Public,
    );

    client.add_weight_entry(&pet_id, &0u32);
}

/// Issue #71: a weight far beyond any real pet (here, ~2000x the 500kg cap)
/// would corrupt dosage calculators and weight-history graphs just as badly
/// as a zero entry — must also be rejected.
#[test]
#[should_panic(expected = "InvalidInput")]
fn test_add_weight_entry_rejects_unrealistic_weight() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Luna"),
        &String::from_str(&env, "2021-03-20"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Siamese"),
        &String::from_str(&env, "Cream"),
        &6u32,
        &None,
        &PrivacyLevel::Public,
    );

    client.add_weight_entry(&pet_id, &1_000_000_000u32);
}

#[test]
fn test_get_medications_pagination() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let vet = Address::generate(&env);

    client.init_admin(&admin);

    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Rex"),
        &String::from_str(&env, "2019-05-10"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    // Register and verify vet
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Smith"),
        &String::from_str(&env, "LIC-001"),
        &String::from_str(&env, "General"),
    );
    client.verify_vet(&admin, &vet);

    // Add 3 medications
    client.add_medication(
        &pet_id,
        &String::from_str(&env, "Amoxicillin"),
        &String::from_str(&env, "250mg"),
        &String::from_str(&env, "Twice daily"),
        &1000u64,
        &None,
        &vet,
    );
    client.add_medication(
        &pet_id,
        &String::from_str(&env, "Prednisone"),
        &String::from_str(&env, "10mg"),
        &String::from_str(&env, "Once daily"),
        &2000u64,
        &None,
        &vet,
    );
    client.add_medication(
        &pet_id,
        &String::from_str(&env, "Metronidazole"),
        &String::from_str(&env, "500mg"),
        &String::from_str(&env, "Three times daily"),
        &3000u64,
        &None,
        &vet,
    );

    // Get all medications (offset=0, limit=10)
    let all = client.get_medications(&pet_id, &0u64, &10u32);
    assert_eq!(all.len(), 3);
    assert_eq!(
        all.get(0).unwrap().name,
        String::from_str(&env, "Amoxicillin")
    );
    assert_eq!(
        all.get(1).unwrap().name,
        String::from_str(&env, "Prednisone")
    );
    assert_eq!(
        all.get(2).unwrap().name,
        String::from_str(&env, "Metronidazole")
    );

    // Pagination: offset=1, limit=2 → should return 2nd and 3rd
    let page = client.get_medications(&pet_id, &1u64, &2u32);
    assert_eq!(page.len(), 2);
    assert_eq!(
        page.get(0).unwrap().name,
        String::from_str(&env, "Prednisone")
    );
    assert_eq!(
        page.get(1).unwrap().name,
        String::from_str(&env, "Metronidazole")
    );

    // Offset beyond count → empty
    let empty = client.get_medications(&pet_id, &10u64, &5u32);
    assert_eq!(empty.len(), 0);
}

#[test]
fn test_get_active_medications_filter() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let vet = Address::generate(&env);

    client.init_admin(&admin);

    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Milo"),
        &String::from_str(&env, "2020-07-15"),
        &Gender::Male,
        &Species::Cat,
        &String::from_str(&env, "Persian"),
        &String::from_str(&env, "White"),
        &5u32,
        &None,
        &PrivacyLevel::Public,
    );

    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Jones"),
        &String::from_str(&env, "LIC-002"),
        &String::from_str(&env, "Feline"),
    );
    client.verify_vet(&admin, &vet);

    // Add two medications
    let med1_id = client.add_medication(
        &pet_id,
        &String::from_str(&env, "Doxycycline"),
        &String::from_str(&env, "100mg"),
        &String::from_str(&env, "Once daily"),
        &1000u64,
        &None,
        &vet,
    );
    client.add_medication(
        &pet_id,
        &String::from_str(&env, "Furosemide"),
        &String::from_str(&env, "20mg"),
        &String::from_str(&env, "Twice daily"),
        &2000u64,
        &None,
        &vet,
    );

    // Both should be active initially
    let active = client.get_active_medications(&pet_id);
    assert_eq!(active.len(), 2);

    // Mark first medication as completed (inactive)
    client.mark_medication_completed(&med1_id);

    // Now only one should be active
    let active_after = client.get_active_medications(&pet_id);
    assert_eq!(active_after.len(), 1);
    assert_eq!(
        active_after.get(0).unwrap().name,
        String::from_str(&env, "Furosemide")
    );
    assert!(active_after.get(0).unwrap().active);

    // get_medications still returns all (including inactive)
    let all = client.get_medications(&pet_id, &0u64, &10u32);
    assert_eq!(all.len(), 2);
}

#[test]
fn test_discontinue_medication() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let vet = Address::generate(&env);

    client.init_admin(&admin);

    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Rex"),
        &String::from_str(&env, "2019-05-10"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Smith"),
        &String::from_str(&env, "LIC-001"),
        &String::from_str(&env, "General"),
    );
    client.verify_vet(&admin, &vet);

    let med_id = client.add_medication(
        &pet_id,
        &String::from_str(&env, "Amoxicillin"),
        &String::from_str(&env, "250mg"),
        &String::from_str(&env, "Twice daily"),
        &1000u64,
        &None,
        &vet,
    );

    let end_date = 5000u64;
    client.discontinue_medication(&med_id, &end_date, &vet);

    let all = client.get_medications(&pet_id, &0, &1);
    let med = all.get(0).unwrap();
    assert!(!med.active);
    assert_eq!(med.end_date, Some(end_date));
}

#[test]
fn test_get_diet_plan_count() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    // Initially zero
    assert_eq!(client.get_diet_plan_count(&pet_id), 0);

    let restrictions = Vec::new(&env);
    let allergies = Vec::new(&env);

    // Add first diet plan
    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Dry Kibble"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &300u32,
        &1200u32,
        &restrictions,
        &allergies,
    );
    assert_eq!(client.get_diet_plan_count(&pet_id), 1);

    // Add second diet plan
    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Wet Food"),
        &String::from_str(&env, "150g"),
        &String::from_str(&env, "Three times daily"),
        &200u32,
        &1000u32,
        &restrictions,
        &allergies,
    );
    assert_eq!(client.get_diet_plan_count(&pet_id), 2);

    // Count for a non-existent pet returns 0
    assert_eq!(client.get_diet_plan_count(&9999u64), 0);
}

#[test]
fn test_log_feeding_updates_daily_summary() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    let restrictions = Vec::new(&env);
    let allergies = Vec::new(&env);

    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Dry Kibble"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &300u32,
        &1000u32,
        &restrictions,
        &allergies,
    );

    let current_day = env.ledger().timestamp() / 86_400;

    let before = client.get_daily_summary(&pet_id, &current_day).unwrap();
    assert_eq!(before.total_calories, 0u32);
    assert_eq!(before.target_calories, 1000u32);

    let now = env.ledger().timestamp();
    assert!(client.log_feeding(&pet_id, &1u64, &1u32, &now));

    let after = client.get_daily_summary(&pet_id, &current_day).unwrap();
    assert_eq!(after.total_calories, 300u32);
    assert_eq!(after.target_calories, 1000u32);

    assert!(client.log_feeding(&pet_id, &1u64, &2u32, &now));
    let later = client.get_daily_summary(&pet_id, &current_day).unwrap();
    assert_eq!(later.total_calories, 900u32);
    assert_eq!(later.target_calories, 1000u32);
}

/// Issue #70: a feeding timestamp materially in the future must be rejected
/// rather than silently accepted, since it would corrupt daily nutrition
/// summaries, weight-gain projections, and feeder-integration schedules.
#[test]
#[should_panic(expected = "InvalidInput")]
fn test_log_feeding_rejects_future_timestamp() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Dry Kibble"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &300u32,
        &1000u32,
        &Vec::new(&env),
        &Vec::new(&env),
    );

    // One day (86400s) past the current ledger time — well outside the
    // clock-skew tolerance — must be rejected.
    let future_timestamp = env.ledger().timestamp() + 86_400;
    client.log_feeding(&pet_id, &1u64, &1u32, &future_timestamp);
}

#[test]
fn test_get_weight_entry_count_zero_for_new_pet() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    assert_eq!(client.get_weight_entry_count(&pet_id), 0);
    assert_eq!(client.get_weight_entry_count(&9999u64), 0);
}

#[test]
fn test_get_weight_entry_count_increments_on_add() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    assert_eq!(client.get_weight_entry_count(&pet_id), 0);

    client.add_weight_entry(&pet_id, &21u32);
    assert_eq!(client.get_weight_entry_count(&pet_id), 1);

    client.add_weight_entry(&pet_id, &22u32);
    assert_eq!(client.get_weight_entry_count(&pet_id), 2);

    client.add_weight_entry(&pet_id, &23u32);
    assert_eq!(client.get_weight_entry_count(&pet_id), 3);
}

#[test]
fn test_get_weight_entry_by_id() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Bolt"),
        &String::from_str(&env, "2022-06-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Husky"),
        &String::from_str(&env, "White"),
        &20u32,
        &None,
        &PrivacyLevel::Public,
    );

    client.add_weight_entry(&pet_id, &21u32);
    client.add_weight_entry(&pet_id, &22u32);

    // weight_id 1 should exist and have weight 21
    let entry = client.get_weight_entry(&1u64);
    assert!(entry.is_some());
    let e = entry.unwrap();
    assert_eq!(e.pet_id, pet_id);
    assert_eq!(e.weight, 21u32);

    // weight_id 2 should exist and have weight 22
    let entry2 = client.get_weight_entry(&2u64);
    assert!(entry2.is_some());
    assert_eq!(entry2.unwrap().weight, 22u32);
}

#[test]
fn test_get_weight_entry_nonexistent_returns_none() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    // No entries added — ID 999 should return None
    let result = client.get_weight_entry(&999u64);
    assert!(result.is_none());
}

#[test]
fn test_get_weight_entry_correlates_with_paged_history() {
    use soroban_sdk::testutils::Ledger;

    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_1 = client.register_pet(
        &owner,
        &String::from_str(&env, "Bolt"),
        &String::from_str(&env, "2022-06-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Husky"),
        &String::from_str(&env, "White"),
        &20u32,
        &None,
        &PrivacyLevel::Public,
    );
    let pet_2 = client.register_pet(
        &owner,
        &String::from_str(&env, "Milo"),
        &String::from_str(&env, "2023-01-15"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Tabby"),
        &String::from_str(&env, "Orange"),
        &4u32,
        &None,
        &PrivacyLevel::Public,
    );

    // Interleaved writes across two pets with advancing ledger timestamps
    let writes = [
        (pet_1, 21u32),
        (pet_2, 5u32),
        (pet_1, 22u32),
        (pet_1, 23u32),
        (pet_2, 6u32),
        (pet_1, 24u32),
        (pet_2, 7u32),
        (pet_1, 25u32),
    ];

    for (pid, weight) in writes {
        env.ledger().with_mut(|l| {
            l.timestamp += 100;
        });
        client.add_weight_entry(&pid, &weight);
    }

    // Multi-page history traversal for pet_1 (5 entries across 3 pages of size 2)
    let mut seen_pet_1 = 0u32;
    let mut offset = 0u64;
    loop {
        let page = client.get_weight_history_paged(&pet_1, &offset, &2u32);
        if page.is_empty() {
            break;
        }
        for entry in page.iter() {
            let direct = client
                .get_weight_entry(&entry.id)
                .expect("every paged weight ID must resolve via get_weight_entry");
            assert_eq!(direct.id, entry.id);
            assert_eq!(direct.pet_id, pet_1);
            assert_eq!(direct.weight, entry.weight);
            assert_eq!(direct.recorded_at, entry.recorded_at);
            assert_eq!(direct, entry);
            seen_pet_1 += 1;
        }
        offset += page.len() as u64;
    }
    assert_eq!(seen_pet_1, 5);

    // Multi-page history traversal for pet_2 (3 entries across 2 pages of size 2)
    let mut seen_pet_2 = 0u32;
    let mut offset_2 = 0u64;
    loop {
        let page = client.get_weight_history_paged(&pet_2, &offset_2, &2u32);
        if page.is_empty() {
            break;
        }
        for entry in page.iter() {
            let direct = client
                .get_weight_entry(&entry.id)
                .expect("every paged weight ID must resolve via get_weight_entry");
            assert_eq!(direct.id, entry.id);
            assert_eq!(direct.pet_id, pet_2);
            assert_eq!(direct.weight, entry.weight);
            assert_eq!(direct.recorded_at, entry.recorded_at);
            assert_eq!(direct, entry);
            seen_pet_2 += 1;
        }
        offset_2 += page.len() as u64;
    }
    assert_eq!(seen_pet_2, 3);

    // Unknown ID returns None
    assert!(client.get_weight_entry(&9999u64).is_none());
}

// --- VERSIONED NUTRITION TESTS ---

#[test]
fn test_set_nutrition_version_creates_version() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    let mut restrictions = Vec::new(&env);
    restrictions.push_back(String::from_str(&env, "No corn"));

    let mut allergies = Vec::new(&env);
    allergies.push_back(String::from_str(&env, "Chicken"));

    let version = client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Dry Kibble"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &300u32,
        &1200u32,
        &restrictions,
        &allergies,
    );

    assert_eq!(version, 1u64);

    let retrieved = client.get_nutrition_version(&pet_id, &version).unwrap();
    assert_eq!(retrieved.version, 1u64);
    assert_eq!(retrieved.food_type, String::from_str(&env, "Dry Kibble"));
    assert_eq!(retrieved.portion_size, String::from_str(&env, "200g"));
    assert_eq!(retrieved.is_active, true);
}

#[test]
fn test_nutrition_version_history_preserved() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Luna"),
        &String::from_str(&env, "2021-03-20"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Siamese"),
        &String::from_str(&env, "Cream"),
        &6u32,
        &None,
        &PrivacyLevel::Public,
    );

    let mut restrictions1 = Vec::new(&env);
    restrictions1.push_back(String::from_str(&env, "No corn"));

    let mut allergies1 = Vec::new(&env);
    allergies1.push_back(String::from_str(&env, "Chicken"));

    // Create version 1
    let v1 = client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Dry Kibble"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &300u32,
        &1200u32,
        &restrictions1,
        &allergies1,
    );
    assert_eq!(v1, 1u64);

    let mut restrictions2 = Vec::new(&env);
    restrictions2.push_back(String::from_str(&env, "No wheat"));

    let mut allergies2 = Vec::new(&env);
    allergies2.push_back(String::from_str(&env, "Fish"));

    // Create version 2
    let v2 = client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Wet Food"),
        &String::from_str(&env, "150g"),
        &String::from_str(&env, "Three times daily"),
        &250u32,
        &1200u32,
        &restrictions2,
        &allergies2,
    );
    assert_eq!(v2, 2u64);

    // Verify both versions exist
    let version1 = client.get_nutrition_version(&pet_id, &1u64).unwrap();
    assert_eq!(version1.food_type, String::from_str(&env, "Dry Kibble"));
    assert_eq!(version1.is_active, false); // Previous version should be inactive

    let version2 = client.get_nutrition_version(&pet_id, &2u64).unwrap();
    assert_eq!(version2.food_type, String::from_str(&env, "Wet Food"));
    assert_eq!(version2.is_active, true); // Current version should be active
}

#[test]
fn test_list_nutrition_versions_returns_all_versions() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Max"),
        &String::from_str(&env, "2019-05-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_restrictions = Vec::new(&env);
    let empty_allergies = Vec::new(&env);

    // Create 5 versions
    for i in 1..=5 {
        let food_type = if i % 2 == 0 {
            String::from_str(&env, "Wet Food")
        } else {
            String::from_str(&env, "Dry Kibble")
        };

        client.set_nutrition_version(
            &pet_id,
            &food_type,
            &String::from_str(&env, "200g"),
            &String::from_str(&env, "Twice daily"),
            &300u32,
            &1200u32,
            &empty_restrictions,
            &empty_allergies,
        );
    }

    let versions = client.list_nutrition_versions(&pet_id);
    assert_eq!(versions.len(), 5);

    // Verify newest version is first (reverse order)
    assert_eq!(versions.get(0).unwrap().version, 5u64);
    assert_eq!(versions.get(4).unwrap().version, 1u64);

    // Verify only latest is active
    assert_eq!(versions.get(0).unwrap().is_active, true);
    for i in 1..5 {
        assert_eq!(versions.get(i).unwrap().is_active, false);
    }
}

#[test]
fn test_rollback_nutrition_restores_correct_state() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Charlie"),
        &String::from_str(&env, "2018-07-10"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Beagle"),
        &String::from_str(&env, "Brown"),
        &15u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_restrictions = Vec::new(&env);
    let empty_allergies = Vec::new(&env);

    // Create version 1
    client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Dry Kibble"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &300u32,
        &1200u32,
        &empty_restrictions,
        &empty_allergies,
    );

    // Create version 2
    client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Wet Food"),
        &String::from_str(&env, "150g"),
        &String::from_str(&env, "Three times daily"),
        &250u32,
        &1200u32,
        &empty_restrictions,
        &empty_allergies,
    );

    // Create version 3
    client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Mixed Diet"),
        &String::from_str(&env, "175g"),
        &String::from_str(&env, "Twice daily"),
        &280u32,
        &1200u32,
        &empty_restrictions,
        &empty_allergies,
    );

    // Verify current is version 3
    let current = client.get_current_nutrition_version(&pet_id).unwrap();
    assert_eq!(current.version, 3u64);
    assert_eq!(current.food_type, String::from_str(&env, "Mixed Diet"));

    // Rollback to version 1
    let rollback_version = client.rollback_nutrition(&pet_id, &1u64);
    assert_eq!(rollback_version, 4u64); // New version created

    // Verify new version 4 has version 1's data
    let new_current = client.get_current_nutrition_version(&pet_id).unwrap();
    assert_eq!(new_current.version, 4u64);
    assert_eq!(new_current.food_type, String::from_str(&env, "Dry Kibble"));
    assert_eq!(new_current.portion_size, String::from_str(&env, "200g"));
    assert_eq!(new_current.is_active, true);

    // Verify version 3 is now inactive
    let v3 = client.get_nutrition_version(&pet_id, &3u64).unwrap();
    assert_eq!(v3.is_active, false);
}

#[test]
fn test_nutrition_version_pruning_at_limit() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Daisy"),
        &String::from_str(&env, "2017-09-22"),
        &Gender::Female,
        &Species::Dog,
        &String::from_str(&env, "Poodle"),
        &String::from_str(&env, "White"),
        &12u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_restrictions = Vec::new(&env);
    let empty_allergies = Vec::new(&env);

    // Create 12 versions (exceeds 10 limit)
    for i in 1..=12 {
        let food_type = match i {
            1 => String::from_str(&env, "Food Type 1"),
            2 => String::from_str(&env, "Food Type 2"),
            3 => String::from_str(&env, "Food Type 3"),
            4 => String::from_str(&env, "Food Type 4"),
            5 => String::from_str(&env, "Food Type 5"),
            6 => String::from_str(&env, "Food Type 6"),
            7 => String::from_str(&env, "Food Type 7"),
            8 => String::from_str(&env, "Food Type 8"),
            9 => String::from_str(&env, "Food Type 9"),
            10 => String::from_str(&env, "Food Type 10"),
            11 => String::from_str(&env, "Food Type 11"),
            _ => String::from_str(&env, "Food Type 12"),
        };
        client.set_nutrition_version(
            &pet_id,
            &food_type,
            &String::from_str(&env, "200g"),
            &String::from_str(&env, "Twice daily"),
            &300u32,
            &1200u32,
            &empty_restrictions,
            &empty_allergies,
        );
    }

    // Verify version 1 is pruned (oldest)
    let v1 = client.get_nutrition_version(&pet_id, &1u64);
    assert!(v1.is_none());

    // Verify version 2 still exists (oldest after pruning)
    let v2 = client.get_nutrition_version(&pet_id, &2u64);
    assert!(v2.is_some());

    // Verify version 12 exists (newest)
    let v12 = client.get_nutrition_version(&pet_id, &12u64);
    assert!(v12.is_some());

    // Verify list returns only 10 most recent versions
    let versions = client.list_nutrition_versions(&pet_id);
    assert_eq!(versions.len(), 10);
    assert_eq!(versions.get(0).unwrap().version, 12u64); // Newest first
    assert_eq!(versions.get(9).unwrap().version, 3u64); // Oldest in list (v1 and v2 pruned)
}

#[test]
fn test_get_current_nutrition_version_returns_active() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Rocky"),
        &String::from_str(&env, "2016-11-08"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "German Shepherd"),
        &String::from_str(&env, "Brown"),
        &35u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_restrictions = Vec::new(&env);
    let empty_allergies = Vec::new(&env);

    // No version yet
    let current = client.get_current_nutrition_version(&pet_id);
    assert!(current.is_none());

    // Create version 1
    client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Premium Kibble"),
        &String::from_str(&env, "300g"),
        &String::from_str(&env, "Twice daily"),
        &320u32,
        &1400u32,
        &empty_restrictions,
        &empty_allergies,
    );

    let current = client.get_current_nutrition_version(&pet_id).unwrap();
    assert_eq!(current.version, 1u64);
    assert_eq!(current.food_type, String::from_str(&env, "Premium Kibble"));

    // Create version 2
    client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Organic Food"),
        &String::from_str(&env, "280g"),
        &String::from_str(&env, "Twice daily"),
        &310u32,
        &1400u32,
        &empty_restrictions,
        &empty_allergies,
    );

    let current = client.get_current_nutrition_version(&pet_id).unwrap();
    assert_eq!(current.version, 2u64);
    assert_eq!(current.food_type, String::from_str(&env, "Organic Food"));
}

#[test]
fn test_nutrition_version_nonexistent_pet_returns_none() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    // Try to get version for non-existent pet
    let result = client.get_nutrition_version(&999u64, &1u64);
    assert!(result.is_none());

    let versions = client.list_nutrition_versions(&999u64);
    assert_eq!(versions.len(), 0);

    let current = client.get_current_nutrition_version(&999u64);
    assert!(current.is_none());
}

#[test]
#[should_panic]
fn test_rollback_to_nonexistent_version_fails() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Bella"),
        &String::from_str(&env, "2015-02-14"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Persian"),
        &String::from_str(&env, "White"),
        &8u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_restrictions = Vec::new(&env);
    let empty_allergies = Vec::new(&env);

    // Create version 1
    client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Cat Food"),
        &String::from_str(&env, "100g"),
        &String::from_str(&env, "Twice daily"),
        &200u32,
        &900u32,
        &empty_restrictions,
        &empty_allergies,
    );

    // Try to rollback to non-existent version 5
    client.rollback_nutrition(&pet_id, &5u64);
}

#[test]
fn test_nutrition_version_with_restrictions_and_allergies() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Milo"),
        &String::from_str(&env, "2014-04-30"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Bulldog"),
        &String::from_str(&env, "Fawn"),
        &20u32,
        &None,
        &PrivacyLevel::Public,
    );

    let mut restrictions = Vec::new(&env);
    restrictions.push_back(String::from_str(&env, "No corn"));
    restrictions.push_back(String::from_str(&env, "No soy"));
    restrictions.push_back(String::from_str(&env, "No wheat"));

    let mut allergies = Vec::new(&env);
    allergies.push_back(String::from_str(&env, "Chicken"));
    allergies.push_back(String::from_str(&env, "Beef"));
    allergies.push_back(String::from_str(&env, "Dairy"));

    let version = client.set_nutrition_version(
        &pet_id,
        &String::from_str(&env, "Hypoallergenic Food"),
        &String::from_str(&env, "250g"),
        &String::from_str(&env, "Twice daily"),
        &280u32,
        &1300u32,
        &restrictions,
        &allergies,
    );

    let retrieved = client.get_nutrition_version(&pet_id, &version).unwrap();
    assert_eq!(retrieved.dietary_restrictions.len(), 3);
    assert_eq!(retrieved.allergies.len(), 3);
    assert_eq!(
        retrieved.dietary_restrictions.get(0).unwrap(),
        &String::from_str(&env, "No corn")
    );
    assert_eq!(
        retrieved.allergies.get(0).unwrap(),
        &String::from_str(&env, "Chicken")
    );
}

#[test]
fn test_multiple_rollbacks_create_new_versions() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Zoe"),
        &String::from_str(&env, "2013-06-18"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Bengal"),
        &String::from_str(&env, "Orange"),
        &7u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_restrictions = Vec::new(&env);
    let empty_allergies = Vec::new(&env);

    // Create versions 1, 2, 3
    for i in 1..=3 {
        let food = match i {
            1 => String::from_str(&env, "Food 1"),
            2 => String::from_str(&env, "Food 2"),
            _ => String::from_str(&env, "Food 3"),
        };
        client.set_nutrition_version(
            &pet_id,
            &food,
            &String::from_str(&env, "100g"),
            &String::from_str(&env, "Twice daily"),
            &200u32,
            &900u32,
            &empty_restrictions,
            &empty_allergies,
        );
    }

    // Rollback to version 1 (creates version 4)
    let rb1 = client.rollback_nutrition(&pet_id, &1u64);
    assert_eq!(rb1, 4u64);

    // Rollback to version 2 (creates version 5)
    let rb2 = client.rollback_nutrition(&pet_id, &2u64);
    assert_eq!(rb2, 5u64);

    // Verify version 5 has version 2's data
    let v5 = client.get_nutrition_version(&pet_id, &5u64).unwrap();
    assert_eq!(v5.food_type, String::from_str(&env, "Food 2"));

    // Verify all versions exist
    let versions = client.list_nutrition_versions(&pet_id);
    assert_eq!(versions.len(), 5);
}

#[test]
fn test_get_current_diet_plan_returns_latest_plan_immediately() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Milo"),
        &String::from_str(&env, "2021-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Brown"),
        &20u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_restrictions = Vec::new(&env);
    let empty_allergies = Vec::new(&env);

    // Initial state: no diet plans
    assert_eq!(client.get_current_diet_plan(&pet_id), None);

    // Create diet plan 1
    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Kibble A"),
        &String::from_str(&env, "100g"),
        &String::from_str(&env, "Once daily"),
        &200u32,
        &800u32,
        &empty_restrictions,
        &empty_allergies,
    );

    let current1 = client.get_current_diet_plan(&pet_id).unwrap();
    assert_eq!(current1.food_type, String::from_str(&env, "Kibble A"));
    assert_eq!(current1.daily_target_calories, 800u32);

    // Create diet plan 2
    env.ledger().with_mut(|li| li.timestamp += 100);
    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Kibble B"),
        &String::from_str(&env, "150g"),
        &String::from_str(&env, "Twice daily"),
        &300u32,
        &1000u32,
        &empty_restrictions,
        &empty_allergies,
    );

    let current2 = client.get_current_diet_plan(&pet_id).unwrap();
    assert_eq!(current2.food_type, String::from_str(&env, "Kibble B"));
    assert_eq!(current2.daily_target_calories, 1000u32);

    // Create diet plan 3
    env.ledger().with_mut(|li| li.timestamp += 100);
    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Kibble C"),
        &String::from_str(&env, "200g"),
        &String::from_str(&env, "Twice daily"),
        &400u32,
        &1200u32,
        &empty_restrictions,
        &empty_allergies,
    );

    let current3 = client.get_current_diet_plan(&pet_id).unwrap();
    assert_eq!(current3.food_type, String::from_str(&env, "Kibble C"));
    assert_eq!(current3.daily_target_calories, 1200u32);
}

#[test]
#[should_panic(expected = "InvalidInput")]
fn test_log_feeding_rejects_zero_servings() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Charlie"),
        &String::from_str(&env, "2020-05-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Poodle"),
        &String::from_str(&env, "White"),
        &10u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_vec = Vec::new(&env);
    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Kibble"),
        &String::from_str(&env, "100g"),
        &String::from_str(&env, "Twice daily"),
        &250u32,
        &1000u32,
        &empty_vec,
        &empty_vec,
    );

    let now = env.ledger().timestamp();
    // plan_id is 1, servings is 0 -> should panic with InvalidInput
    client.log_feeding(&pet_id, &1u64, &0u32, &now);
}

#[test]
fn test_log_feeding_positive_servings_succeeds() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Charlie"),
        &String::from_str(&env, "2020-05-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Poodle"),
        &String::from_str(&env, "White"),
        &10u32,
        &None,
        &PrivacyLevel::Public,
    );

    let empty_vec = Vec::new(&env);
    client.set_diet_plan(
        &pet_id,
        &String::from_str(&env, "Kibble"),
        &String::from_str(&env, "100g"),
        &String::from_str(&env, "Twice daily"),
        &250u32,
        &1000u32,
        &empty_vec,
        &empty_vec,
    );

    let now = env.ledger().timestamp();
    let ok = client.log_feeding(&pet_id, &1u64, &2u32, &now);
    assert!(ok);
}

#[test]
fn test_add_weight_entry_emits_weight_recorded_event() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Luna"),
        &String::from_str(&env, "2021-03-20"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Siamese"),
        &String::from_str(&env, "Cream"),
        &4u32,
        &None,
        &PrivacyLevel::Public,
    );

    let ok = client.add_weight_entry(&pet_id, &15u32);
    assert!(ok);

    let target_topic = Symbol::new(&env, "WeightRecorded");
    let all = env.events().all();
    let mut found = false;

    for event in all.events() {
        let ContractEventBody::V0(body) = &event.body;
        let mut topics: soroban_sdk::Vec<Val> = soroban_sdk::Vec::new(&env);
        for sv in body.topics.iter() {
            topics.push_back(sv.clone().try_into_val(&env).unwrap());
        }
        if topics.len() >= 2 {
            let t0: Val = topics.get(0).unwrap();
            let t1: Val = topics.get(1).unwrap();
            if let Ok(sym) = Symbol::try_from_val(&env, &t0) {
                if sym == target_topic {
                    if let Ok(pid) = u64::try_from_val(&env, &t1) {
                        assert_eq!(pid, pet_id);
                        let ev: WeightRecordedEvent = body.data.clone().try_into_val(&env).unwrap();
                        assert_eq!(ev.pet_id, pet_id);
                        assert_eq!(ev.weight, 15u32);
                        assert_eq!(ev.recorded_by, owner);
                        assert_eq!(ev.timestamp, env.ledger().timestamp());
                        found = true;
                        break;
                    }
                }
            }
        }
    }
    assert!(found, "WeightRecorded event was not emitted");
}

#[test]
#[should_panic(expected = "InvalidInput")]
fn test_log_feeding_rejects_nonexistent_plan() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Charlie"),
        &String::from_str(&env, "2020-05-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Poodle"),
        &String::from_str(&env, "White"),
        &10u32,
        &None,
        &PrivacyLevel::Public,
    );

    let now = env.ledger().timestamp();
    client.log_feeding(&pet_id, &99u64, &1u32, &now);
}

#[test]
fn test_get_weight_history_paged() {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Rex"),
        &String::from_str(&env, "2019-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    for w in 1..=60u32 {
        client.add_weight_entry(&pet_id, &(w * 1_000));
    }

    let first = client.get_weight_history_paged(&pet_id, &0u64, &10u32);
    assert_eq!(first.len(), 10);
    assert_eq!(first.get(0).unwrap().weight, 1_000);
    assert_eq!(first.get(9).unwrap().weight, 10_000);

    let second = client.get_weight_history_paged(&pet_id, &10u64, &10u32);
    assert_eq!(second.len(), 10);
    assert_eq!(second.get(0).unwrap().weight, 11_000);

    // Limit is capped at 50.
    let capped = client.get_weight_history_paged(&pet_id, &0u64, &100u32);
    assert_eq!(capped.len(), 50);

    let tail = client.get_weight_history_paged(&pet_id, &55u64, &50u32);
    assert_eq!(tail.len(), 5);
    assert_eq!(tail.get(4).unwrap().weight, 60_000);

    assert_eq!(client.get_weight_history_paged(&pet_id, &60u64, &10u32).len(), 0);
    assert_eq!(client.get_weight_history_paged(&pet_id, &0u64, &0u32).len(), 0);
    assert_eq!(client.get_weight_history_paged(&999u64, &0u64, &10u32).len(), 0);
}
