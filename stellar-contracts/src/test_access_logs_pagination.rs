use crate::*;
use soroban_sdk::testutils::{Address as _, Ledger as _};
use soroban_sdk::Env;

#[test]
fn test_get_access_logs_pagination() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Rex"),
        &String::from_str(&env, "2021-06-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    // Request first page: offset=0, limit=10
    let page1 = client.get_access_logs(&pet_id, &owner, &0u64, &10u32);
    // No logs yet, but call should succeed
    assert_eq!(page1.len(), 0);

    // Request with limit larger than max (50) should still succeed and clamp
    let page2 = client.get_access_logs(&pet_id, &owner, &0u64, &100u32);
    assert_eq!(page2.len(), 0);
}

#[test]
fn test_get_access_logs_offset_beyond_end() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Rex"),
        &String::from_str(&env, "2021-06-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    // Offset beyond end should return empty, not panic
    let page = client.get_access_logs(&pet_id, &owner, &9999u64, &10u32);
    assert_eq!(page.len(), 0);
}

#[test]
fn test_export_access_log_inclusive_bounds_across_pages() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(KoraContract, ());
    let client = KoraContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Rex"),
        &String::from_str(&env, "2021-06-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );

    // Build a fixture spanning both inclusive endpoints with ties and enough
    // matches to force a short final page. Timestamps: 99 (out), 100 (in),
    // 100 (in, tie), 101..105 (in), 105 (in, tie), 106 (out).
    let timestamps: [u64; 9] = [99, 100, 100, 101, 102, 103, 104, 105, 106];
    for ts in timestamps.iter() {
        env.ledger().set_timestamp(*ts);
        client.record_access(&pet_id, &owner, &AccessType::View);
    }

    let start_ts = 100u64;
    let end_ts = 105u64;
    let page_size = 3u32;

    // Collect all pages until an empty/short final page is reached.
    let mut collected: Vec<u64> = Vec::new();
    let mut offset = 0u64;
    loop {
        let page = client.export_access_log(&pet_id, &owner, &start_ts, &end_ts, &offset, &page_size);
        if page.is_empty() {
            break;
        }
        for entry in page.iter() {
            collected.push(entry.timestamp);
        }
        if page.len() < page_size {
            break;
        }
        offset += page.len() as u64;
    }

    // Expected: all in-range entries (inclusive bounds), ties preserved, no out-of-range.
    let expected: Vec<u64> = vec![100, 100, 101, 102, 103, 104, 105];
    assert_eq!(collected, expected);

    // Boundary entries appear exactly once.
    assert_eq!(collected.iter().filter(|&&t| t == start_ts).count(), 2);
    assert_eq!(collected.iter().filter(|&&t| t == end_ts).count(), 1);
    // Out-of-range entries excluded.
    assert!(!collected.contains(&99));
    assert!(!collected.contains(&106));
}
