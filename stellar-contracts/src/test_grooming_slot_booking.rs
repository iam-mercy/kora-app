//! Booking-bounds and slot-ID tests for `book_grooming_slot`.
//!
//! Issue #216: the incremented `GroomingKey::GroomingRecordCount` must be
//! persisted so every booked slot receives a unique, monotonically
//! increasing `slot_id` (previously every slot was assigned id 1).
//!
//! Issue #217: `start_time` must be strictly in the future and
//! `duration_mins` must lie within 15..=480 minutes.

use crate::{
    ContractError, DataKey, Gender, KoraContract, KoraContractClient, Pet, PrivacyLevel,
    Species,
};
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    Address, Env, String,
};

/// A fixed ledger timestamp (2027-01-15) so "future" start times are
/// unambiguous and after the registered pet's birthday.
const NOW: u64 = 1_800_000_000;

/// `register_pet` persists the pet via `store_pet` (persistent storage) while
/// `book_grooming_slot` reads `DataKey::Pet` from instance storage. Copy the
/// pet entry into instance storage so the booking entrypoint sees it — the
/// same seed-what-the-target-reads convention used by
/// `test_attachment_limit.rs`.
fn mirror_pet_into_instance_storage(env: &Env, contract_id: &Address, pet_id: u64) {
    env.as_contract(contract_id, || {
        if let Some(pet) = env
            .storage()
            .persistent()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            env.storage().instance().set(&DataKey::Pet(pet_id), &pet);
        }
    });
}

fn register_pet(env: &Env, client: &KoraContractClient, owner: &Address) -> u64 {
    client.register_pet(
        owner,
        &String::from_str(env, "Max"),
        &String::from_str(env, "2019-06-15"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(env, "Beagle"),
        &String::from_str(env, "Tricolor"),
        &20u32,
        &None,
        &PrivacyLevel::Public,
    )
}

fn setup() -> (Env, KoraContractClient<'static>, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.budget().reset_unlimited();
    env.ledger().with_mut(|li| li.timestamp = NOW);

    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.init_admin(&admin);
    let groomer = Address::generate(&env);
    client.register_groomer(
        &admin,
        &groomer,
        &String::from_str(&env, "Groomer Tester"),
        &String::from_str(&env, "LIC-GRM-217"),
    );
    client.verify_groomer(&admin, &groomer);

    let owner = Address::generate(&env);
    let pet_id = register_pet(&env, &client, &owner);
    mirror_pet_into_instance_storage(&env, &contract_id, pet_id);

    (env, client, groomer, owner, pet_id)
}

// -------------------------------------------------------
// Issue #216: persisted GroomingRecordCount yields unique IDs
// -------------------------------------------------------

/// Booking several slots in a row must produce monotonically increasing
/// unique IDs (1, 2, 3, ...) instead of assigning every slot id 1.
#[test]
fn test_successive_bookings_receive_unique_increasing_ids() {
    let (_env, client, groomer, owner, pet_id) = setup();

    let slot_a = client.book_grooming_slot(&groomer, &(NOW + 1000), &60u64, &pet_id, &owner);
    let slot_b = client.book_grooming_slot(&groomer, &(NOW + 5000), &60u64, &pet_id, &owner);
    let slot_c = client.book_grooming_slot(&groomer, &(NOW + 9000), &60u64, &pet_id, &owner);

    assert_eq!(slot_a, 1);
    assert_eq!(slot_b, 2);
    assert_eq!(slot_c, 3);

    // The persisted slots must carry the same unique IDs.
    let slots = client.get_groomer_slots(&groomer);
    assert_eq!(slots.len(), 3);
    assert_eq!(slots.get(0).unwrap().slot_id, 1);
    assert_eq!(slots.get(1).unwrap().slot_id, 2);
    assert_eq!(slots.get(2).unwrap().slot_id, 3);
}

// -------------------------------------------------------
// Issue #217: future start time and duration bounds
// -------------------------------------------------------

fn invalid_input() -> soroban_sdk::Error {
    soroban_sdk::Error::from_contract_error(ContractError::InvalidInput as u32)
}

/// A start time equal to "now" must be rejected with InvalidInput.
#[test]
fn test_start_time_now_rejected() {
    let (env, client, groomer, owner, pet_id) = setup();

    let result = client.try_book_grooming_slot(&groomer, &NOW, &60u64, &pet_id, &owner);
    assert_eq!(result, Err(Ok(invalid_input())));
}

/// A past start time must be rejected with InvalidInput.
#[test]
fn test_past_start_time_rejected() {
    let (env, client, groomer, owner, pet_id) = setup();

    let result = client.try_book_grooming_slot(&groomer, &(NOW - 1), &60u64, &pet_id, &owner);
    assert_eq!(result, Err(Ok(invalid_input())));
}

/// A zero-minute slot must be rejected with InvalidInput.
#[test]
fn test_zero_duration_rejected() {
    let (env, client, groomer, owner, pet_id) = setup();

    let result = client.try_book_grooming_slot(&groomer, &(NOW + 1000), &0u64, &pet_id, &owner);
    assert_eq!(result, Err(Ok(invalid_input())));
}

/// A duration below the 15-minute floor must be rejected with InvalidInput.
#[test]
fn test_too_short_duration_rejected() {
    let (env, client, groomer, owner, pet_id) = setup();

    let result = client.try_book_grooming_slot(&groomer, &(NOW + 1000), &14u64, &pet_id, &owner);
    assert_eq!(result, Err(Ok(invalid_input())));
}

/// A duration above the 480-minute (8 hour) cap must be rejected with
/// InvalidInput.
#[test]
fn test_too_long_duration_rejected() {
    let (env, client, groomer, owner, pet_id) = setup();

    let result = client.try_book_grooming_slot(&groomer, &(NOW + 1000), &481u64, &pet_id, &owner);
    assert_eq!(result, Err(Ok(invalid_input())));
}

/// The boundary durations (15 and 480 minutes) must be accepted.
#[test]
fn test_boundary_durations_accepted() {
    let (env, client, groomer, owner, pet_id) = setup();

    let slot_a = client.book_grooming_slot(&groomer, &(NOW + 1000), &15u64, &pet_id, &owner);
    assert_eq!(slot_a, 1);

    let slot_b = client.book_grooming_slot(&groomer, &(NOW + 5000), &480u64, &pet_id, &owner);
    assert_eq!(slot_b, 2);
}

// -------------------------------------------------------
// Issue #283: maximum advance booking window (90 days)
// -------------------------------------------------------

/// A start time 180 days in the future must be rejected with InvalidInput.
#[test]
fn test_booking_180_days_in_advance_rejected() {
    let (env, client, groomer, owner, pet_id) = setup();
    // 180 days * 86400 s/day = 15_552_000 s
    let far_future = NOW + 180 * 86_400;
    let result =
        client.try_book_grooming_slot(&groomer, &far_future, &60u64, &pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(invalid_input())),
        "Booking 180 days ahead must be rejected"
    );
}

/// A start time exactly at the 90-day boundary must be accepted.
#[test]
fn test_booking_at_90_day_boundary_accepted() {
    let (env, client, groomer, owner, pet_id) = setup();
    // Exactly 90 days from now (within the window)
    let boundary = NOW + 90 * 86_400;
    let slot_id =
        client.book_grooming_slot(&groomer, &boundary, &60u64, &pet_id, &owner);
    assert!(slot_id > 0, "Booking at the 90-day boundary should succeed");
}

/// A start time one second past the 90-day limit must be rejected.
#[test]
fn test_booking_one_second_past_90_day_limit_rejected() {
    let (env, client, groomer, owner, pet_id) = setup();
    let just_over = NOW + 90 * 86_400 + 1;
    let result =
        client.try_book_grooming_slot(&groomer, &just_over, &60u64, &pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(invalid_input())),
        "Booking one second past the 90-day limit must be rejected"
    );
}

#[test]
fn grooming_count_tracks_generated_records() {
    let (env, client, groomer, owner, pet) = setup();
    let other = register_pet(&env, &client, &owner);
    assert_eq!(client.get_grooming_count(&other), 0);
    let label = String::from_str(&env, "Trim");
    let schedule = client.create_grooming_schedule(
        &pet,
        &crate::GroomingFrequency::Weekly,
        &NOW,
        &(NOW + 90 * 86400),
        &label,
        &label,
        &10,
    );
    assert_eq!(client.get_grooming_count(&pet), 4);
    assert_ne!(client.advance_schedule(&owner, &schedule), 0);
    assert_eq!(client.get_grooming_count(&pet), 5);
    client.book_grooming_slot(&groomer, &(NOW + 900), &15, &pet, &owner);
    assert_eq!(client.get_grooming_count(&pet), 5);
    assert!(client.cancel_grooming_schedule(&schedule));
    assert_eq!(client.get_grooming_count(&pet), 5);
    assert_eq!(client.get_grooming_count(&other), 0);
}

#[test]
fn booking_window_includes_both_endpoints() {
    let (env, client, groomer, owner, pet) = setup();
    for offset in [900, 1800, 2700, 3600] {
        client.book_grooming_slot(&groomer, &(NOW + offset), &15, &pet, &owner);
    }
    env.ledger().with_mut(|l| l.timestamp = NOW + 1800);
    let page = |cursor| {
        client.get_groomer_slots_window(&groomer, &(NOW + 1800), &(NOW + 2700), &cursor, &2)
    };
    let (first, next) = page(0);
    assert_eq!(first.len(), 1);
    assert_eq!(first.first().unwrap().start_time, NOW + 1800);
    let (last, next) = page(next.unwrap());
    assert_eq!(last.len(), 1);
    assert_eq!(last.first().unwrap().start_time, NOW + 2700);
    assert_eq!(next, None);
}

#[test]
fn diet_pages_reconstruct_each_pets_history() {
    let (env, client, _, owner, pet) = setup();
    let other = register_pet(&env, &client, &owner);
    let food = String::from_str(&env, "Kibble");
    let empty = soroban_sdk::Vec::new(&env);
    let add = |id, calories| {
        client.set_diet_plan(&id, &food, &food, &food, &calories, &1200, &empty, &empty)
    };
    for i in 0..51 {
        assert!(add(pet, 300 + i));
        if i == 1 {
            assert!(add(other, 500));
        }
    }
    let (mut plans, next) = client.get_diet_history_page(&pet, &0, &u32::MAX);
    assert_eq!(plans.len(), 50);
    let (tail, done) = client.get_diet_history_page(&pet, &next.unwrap(), &2);
    plans.append(&tail);
    assert_eq!(plans, client.get_diet_history(&pet));
    assert_eq!(done, None);
    assert_eq!(
        client.get_diet_history_page(&other, &0, &2).0,
        client.get_diet_history(&other)
    );
    for (cursor, limit) in [(0, 0), (51, 2), (u64::MAX, 2)] {
        let (page, next) = client.get_diet_history_page(&pet, &cursor, &limit);
        assert!(page.is_empty());
        assert_eq!(next, None);
    }
}
