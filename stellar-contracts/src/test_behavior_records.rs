use crate::*;
use soroban_sdk::{testutils::Address as _, Address, Env, String};

fn setup() -> (Env, KoraContractClient<'static>, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();

    let admin = Address::generate(&env);
    let owner = Address::generate(&env);

    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);
    client.init_admin(&admin);

    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy"),
        &String::from_str(&env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Golden Retriever"),
        &String::from_str(&env, "Golden"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    (env, client, owner, admin, pet_id)
}

#[test]
fn test_get_behavior_records_pagination() {
    let (env, client, owner, _admin, pet_id) = setup();

    for i in 0..5u32 {
        client.add_behavior_record(
            &pet_id,
            &owner,
            &BehaviorType::Training,
            &((i % 5) + 1),
            &String::from_str(&env, "Training session"),
        );
    }

    // Page 0, size 2 → first 2 records
    let page0 = client.get_behavior_records(&pet_id, &owner, &0u32, &2u32, &None);
    assert_eq!(page0.items.len(), 2);
    assert_eq!(page0.total, 5);
    assert_eq!(page0.page, 0);
    assert_eq!(page0.page_size, 2);

    // Page 2, size 2 → records 5 (only one left)
    let page2 = client.get_behavior_records(&pet_id, &owner, &2u32, &2u32, &None);
    assert_eq!(page2.items.len(), 1);

    // Page 3, size 2 → empty
    let page3 = client.get_behavior_records(&pet_id, &owner, &3u32, &2u32, &None);
    assert_eq!(page3.items.len(), 0);
}

#[test]
fn test_get_behavior_records_type_filter() {
    let (env, client, owner, _admin, pet_id) = setup();

    client.add_behavior_record(
        &pet_id,
        &owner,
        &BehaviorType::Training,
        &5,
        &String::from_str(&env, "Sit"),
    );
    client.add_behavior_record(
        &pet_id,
        &owner,
        &BehaviorType::Aggression,
        &3,
        &String::from_str(&env, "Barking"),
    );
    client.add_behavior_record(
        &pet_id,
        &owner,
        &BehaviorType::Training,
        &4,
        &String::from_str(&env, "Stay"),
    );

    let training = client.get_behavior_records(
        &pet_id,
        &owner,
        &0u32,
        &10u32,
        &Some(BehaviorType::Training),
    );
    assert_eq!(training.items.len(), 2);
    assert_eq!(training.total, 2);
    for i in 0..training.items.len() {
        assert_eq!(
            training.items.get(i).unwrap().behavior_type,
            BehaviorType::Training
        );
    }

    let aggression = client.get_behavior_records(
        &pet_id,
        &owner,
        &0u32,
        &10u32,
        &Some(BehaviorType::Aggression),
    );
    assert_eq!(aggression.items.len(), 1);
    assert_eq!(aggression.total, 1);
}

#[test]
fn test_get_behavior_records_pagination_with_type_filter() {
    let (env, client, owner, _admin, pet_id) = setup();

    // 4 training records, 2 anxiety records
    for i in 0..4u32 {
        client.add_behavior_record(
            &pet_id,
            &owner,
            &BehaviorType::Training,
            &(i + 1),
            &String::from_str(&env, "Training"),
        );
    }
    for i in 0..2u32 {
        client.add_behavior_record(
            &pet_id,
            &owner,
            &BehaviorType::Anxiety,
            &(i + 1),
            &String::from_str(&env, "Anxiety"),
        );
    }

    // Page size 3 on Training → 3 of 4
    let page =
        client.get_behavior_records(&pet_id, &owner, &0u32, &3u32, &Some(BehaviorType::Training));
    assert_eq!(page.items.len(), 3);
    assert_eq!(page.total, 4);

    // Second page of Training → 1 remaining
    let page2 =
        client.get_behavior_records(&pet_id, &owner, &1u32, &3u32, &Some(BehaviorType::Training));
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.total, 4);
}

/// Issue #551: filtered behavior history paging must stay stable when
/// same-ledger entries share identical timestamps. The secondary ordering
/// key (record id) guarantees every matching entry is reachable exactly once
/// across pages regardless of timestamp ties.
#[test]
fn test_get_behavior_records_filtered_paging_tied_timestamps() {
    let (env, client, owner, _admin, pet_id) = setup();

    // Insert same-ledger entries with mixed categories. All entries are
    // created within the same ledger, so their timestamps tie.
    let mut expected_training_ids: Vec<u64> = Vec::new();
    for i in 0..6u32 {
        let behavior_type = if i % 2 == 0 {
            BehaviorType::Training
        } else {
            BehaviorType::Aggression
        };
        let record = client.add_behavior_record(
            &pet_id,
            &owner,
            &behavior_type,
            &((i % 5) + 1),
            &String::from_str(&env, "Tied timestamp record"),
        );
        if behavior_type == BehaviorType::Training {
            expected_training_ids.push(record.id);
        }
    }

    // Traverse two pages of the filtered view (page size 2).
    let page0 = client.get_behavior_records(
        &pet_id,
        &owner,
        &0u32,
        &2u32,
        &Some(BehaviorType::Training),
    );
    let page1 = client.get_behavior_records(
        &pet_id,
        &owner,
        &1u32,
        &2u32,
        &Some(BehaviorType::Training),
    );

    assert_eq!(page0.total, 3);
    assert_eq!(page1.total, 3);
    assert_eq!(page0.items.len(), 2);
    assert_eq!(page1.items.len(), 1);

    // Collect ids across both pages and verify each matching entry appears
    // exactly once, with no duplicates or omissions.
    let mut seen: Vec<u64> = Vec::new();
    for i in 0..page0.items.len() {
        let item = page0.items.get(i).unwrap();
        assert_eq!(item.behavior_type, BehaviorType::Training);
        assert!(!seen.contains(&item.id));
        seen.push(item.id);
    }
    for i in 0..page1.items.len() {
        let item = page1.items.get(i).unwrap();
        assert_eq!(item.behavior_type, BehaviorType::Training);
        assert!(!seen.contains(&item.id));
        seen.push(item.id);
    }

    assert_eq!(seen.len(), expected_training_ids.len());
    for id in expected_training_ids.iter() {
        assert!(seen.contains(id));
    }
}

#[test]
fn test_get_behavior_records_page_size_capped() {
    let (env, client, owner, _admin, pet_id) = setup();

    for _ in 0..60u32 {
        client.add_behavior_record(
            &pet_id,
            &owner,
            &BehaviorType::Other,
            &1,
            &String::from_str(&env, "Record"),
        );
    }

    let page = client.get_behavior_records(&pet_id, &owner, &0u32, &100u32, &None);
    assert_eq!(page.items.len(), 50);
    assert_eq!(page.page_size, 50);
    assert_eq!(page.total, 60);
}

/// Issue #303: an oversized `page_size` (e.g. 500) must be clamped to 50 so
/// callers cannot force unbounded slice allocations.
#[test]
fn test_get_behavior_records_page_size_500_capped() {
    let (env, client, owner, _admin, pet_id) = setup();

    for _ in 0..60u32 {
        client.add_behavior_record(
            &pet_id,
            &owner,
            &BehaviorType::Other,
            &1,
            &String::from_str(&env, "Record"),
        );
    }

    let page = client.get_behavior_records(&pet_id, &owner, &0u32, &500u32, &None);
    assert!(page.items.len() <= 50);
    assert_eq!(page.items.len(), 50);
    assert_eq!(page.page_size, 50);
    assert_eq!(page.total, 60);
}

/// Issue #552: behavior count must stay consistent across the count accessor,
/// the legacy history view, and the paginated history view, even when two
/// pets have disjoint records and older records were written via legacy
/// storage.
#[test]
fn test_behavior_count_consistency_across_history_accessors() {
    let (env, client, owner, _admin, pet_id_a) = setup();

    // Second pet with a disjoint set of behavior records.
    let pet_id_b = client.register_pet(
        &owner,
        &String::from_str(&env, "Milo"),
        &String::from_str(&env, "2021-06-15"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Tabby"),
        &String::from_str(&env, "Brown"),
        &25u32,
        &None,
        &PrivacyLevel::Public,
    );

    // Pet A: 3 records via the current storage path.
    for i in 0..3u32 {
        client.add_behavior_record(
            &pet_id_a,
            &owner,
            &BehaviorType::Training,
            &((i % 5) + 1),
            &String::from_str(&env, "Current record"),
        );
    }

    // Pet B: 2 records via the current storage path.
    for i in 0..2u32 {
        client.add_behavior_record(
            &pet_id_b,
            &owner,
            &BehaviorType::Anxiety,
            &((i % 5) + 1),
            &String::from_str(&env, "Current record"),
        );
    }

    // Legacy storage fixture: write an older record directly into the legacy
    // behavior history key for pet A, simulating pre-migration data.
    let legacy_record = BehaviorRecord {
        id: 9001u64,
        pet_id: pet_id_a,
        behavior_type: BehaviorType::Aggression,
        severity: 2u32,
        notes: String::from_str(&env, "Legacy record"),
        recorded_at: 1_600_000_000u64,
    };
    env.as_contract(&client.address, || {
        let key = DataKey::BehaviorHistory(pet_id_a);
        let mut legacy: Vec<BehaviorRecord> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(&env));
        legacy.push_back(legacy_record);
        env.storage().persistent().set(&key, &legacy);
    });

    // Documented totals: pet A has 4 (3 current + 1 legacy), pet B has 2.
    let expected_a = 4u32;
    let expected_b = 2u32;

    // Count accessor.
    assert_eq!(client.get_behavior_count(&pet_id_a), expected_a);
    assert_eq!(client.get_behavior_count(&pet_id_b), expected_b);

    // Legacy history view.
    let legacy_a = client.get_behavior_history(&pet_id_a, &owner);
    let legacy_b = client.get_behavior_history(&pet_id_b, &owner);
    assert_eq!(legacy_a.len(), expected_a);
    assert_eq!(legacy_b.len(), expected_b);

    // Paginated history view.
    let page_a = client.get_behavior_records(&pet_id_a, &owner, &0u32, &50u32, &None);
    let page_b = client.get_behavior_records(&pet_id_b, &owner, &0u32, &50u32, &None);
    assert_eq!(page_a.total, expected_a);
    assert_eq!(page_a.items.len(), expected_a);
    assert_eq!(page_b.total, expected_b);
    assert_eq!(page_b.items.len(), expected_b);
}

/// Issue #71: get_behavior_history_paginated must return the correct slice
/// across multiple pages, and cap `limit` at 50 regardless of what's asked.
#[test]
fn test_get_behavior_history_paginated_across_pages() {
    let (env, client, owner, _admin,

/* … truncated 2456 chars — edit only what you need near the top … */
