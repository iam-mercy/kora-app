use crate::{
    AccessLevel, ConsentScope, ConsentType, Gender, KoraContract, KoraContractClient,
    PrivacyLevel, Species, VaccineType,
};
use soroban_sdk::{testutils::Address as _, Address, Env, String};

fn setup() -> (Env, KoraContractClient, Address) {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.init_admin(&admin);
    (env, client, admin)
}

fn register_pet(
    client: &KoraContractClient,
    env: &Env,
    owner: &Address,
    privacy: PrivacyLevel,
) -> u64 {
    client.register_pet(
        owner,
        &String::from_str(env, "TestPet"),
        &String::from_str(env, "2020-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(env, "Brown"),
        &String::from_str(env, "Labrador"),
        &25,
        &None,
        &privacy,
    )
}

#[test]
fn test_get_pet_full_profile_batch_public_pet() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let caller = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Public);

    // Add a consent
    let grantee = Address::generate(&env);
    client.grant_consent(
        &pet_id,
        &owner,
        &ConsentType::Research,
        &grantee,
        &ConsentScope::ReadMedical,
    );

    // Add a medical record
    let vet = Address::generate(&env);
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Smith"),
        &String::from_str(&env, "VET123"),
        &String::from_str(&env, "General Practice"),
    );
    client.verify_vet_license(&vet, &String::from_str(&env, "VET123"));

    let record_id = client.add_medical_record(
        &pet_id,
        &vet,
        &String::from_str(&env, "Checkup"),
        &String::from_str(&env, "Healthy"),
        &String::from_str(&env, "None"),
    );

    // Get batch profile
    let batch = client.get_pet_full_profile_batch(&pet_id, &caller).unwrap();

    assert_eq!(batch.profile.id, pet_id);
    assert_eq!(batch.owner, owner);
    assert_eq!(batch.active_consents.len(), 1);
    assert!(batch.latest_medical_record.is_some());
    assert_eq!(batch.latest_medical_record.unwrap().id, record_id);
}

#[test]
fn test_get_pet_full_profile_batch_owner_access() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Private);

    // Owner should have access
    let batch = client.get_pet_full_profile_batch(&pet_id, &owner).unwrap();

    assert_eq!(batch.profile.id, pet_id);
    assert_eq!(batch.owner, owner);
}

#[test]
fn test_get_pet_full_profile_batch_private_pet_denied() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let stranger = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Private);

    // Stranger should not have access to private pet
    let result = client.get_pet_full_profile_batch(&pet_id, &stranger);

    assert!(result.is_none());
}

#[test]
fn test_get_pet_full_profile_batch_restricted_with_grant() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let grantee = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Restricted);

    // Grant access
    client.grant_access(&owner, &pet_id, &grantee, &AccessLevel::Basic, &None);

    // Grantee should have access
    let batch = client.get_pet_full_profile_batch(&pet_id, &grantee).unwrap();

    assert_eq!(batch.profile.id, pet_id);
    assert_eq!(batch.owner, owner);
}

#[test]
fn test_get_pet_full_profile_batch_restricted_without_grant() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let stranger = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Restricted);

    // Stranger without grant should not have access
    let result = client.get_pet_full_profile_batch(&pet_id, &stranger);

    assert!(result.is_none());
}

#[test]
fn test_get_pet_full_profile_batch_multiple_consents() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let caller = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Public);

    // Add multiple consents
    let grantee1 = Address::generate(&env);
    let grantee2 = Address::generate(&env);
    let grantee3 = Address::generate(&env);

    client.grant_consent(
        &pet_id,
        &owner,
        &ConsentType::Research,
        &grantee1,
        &ConsentScope::ReadMedical,
    );
    client.grant_consent(
        &pet_id,
        &owner,
        &ConsentType::Insurance,
        &grantee2,
        &ConsentScope::WriteMedical,
    );
    client.grant_consent(
        &pet_id,
        &owner,
        &ConsentType::DataSharing,
        &grantee3,
        &ConsentScope::ReadMedical,
    );

    let batch = client.get_pet_full_profile_batch(&pet_id, &caller).unwrap();

    assert_eq!(batch.active_consents.len(), 3);
}

#[test]
fn test_get_pet_full_profile_batch_latest_medical_record() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let caller = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Public);

    let vet = Address::generate(&env);
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Smith"),
        &String::from_str(&env, "VET123"),
        &String::from_str(&env, "General Practice"),
    );
    client.verify_vet_license(&vet, &String::from_str(&env, "VET123"));

    // Add multiple medical records
    let _record_id1 = client.add_medical_record(
        &pet_id,
        &vet,
        &String::from_str(&env, "Checkup 1"),
        &String::from_str(&env, "Healthy"),
        &String::from_str(&env, "None"),
    );

    // Advance time
    env.ledger().with_mut(|li| {
        li.timestamp += 1000;
    });

    let record_id2 = client.add_medical_record(
        &pet_id,
        &vet,
        &String::from_str(&env, "Checkup 2"),
        &String::from_str(&env, "Healthy"),
        &String::from_str(&env, "None"),
    );

    let batch = client.get_pet_full_profile_batch(&pet_id, &caller).unwrap();

    // Should return the most recent record
    assert!(batch.latest_medical_record.is_some());
    assert_eq!(batch.latest_medical_record.unwrap().id, record_id2);
}

#[test]
fn test_get_pet_full_profile_batch_no_medical_records() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let caller = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Public);

    let batch = client.get_pet_full_profile_batch(&pet_id, &caller).unwrap();

    assert!(batch.latest_medical_record.is_none());
}

#[test]
fn test_get_pet_full_profile_batch_nonexistent_pet() {
    let (env, client, _admin) = setup();
    let caller = Address::generate(&env);

    let result = client.get_pet_full_profile_batch(&999, &caller);

    assert!(result.is_none());
}

// ============================================================================
// Consent expiry notification regression tests (#476)
// ============================================================================

#[test]
fn test_batch_profile_reads_with_expired_consents_emit_no_events() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let caller = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Public);

    let grantee = Address::generate(&env);
    client.grant_consent(
        &pet_id,
        &owner,
        &ConsentType::Research,
        &grantee,
        &ConsentScope::ReadMedical,
    );

    // Advance past consent expiry so the consent is expired but still stored.
    env.ledger().with_mut(|li| {
        li.timestamp += 365 * 24 * 60 * 60 + 1;
    });

    // Repeated batch profile reads must filter out expired consents and emit no events.
    for _ in 0..3 {
        let batch = client.get_pet_full_profile_batch(&pet_id, &caller).unwrap();
        assert_eq!(batch.active_consents.len(), 0);
    }

    // No cnsnt_exp events should have been emitted by the read-only path.
    let events = env.events().all();
    let expiry_events = events
        .iter()
        .filter(|e| e.1.iter().any(|t| t == &soroban_sdk::symbol_short!("cnsnt_exp")))
        .count();
    assert_eq!(expiry_events, 0);
}

#[test]
fn test_explicit_expiry_processing_emits_at_most_one_notification() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Public);

    let grantee = Address::generate(&env);
    client.grant_consent(
        &pet_id,
        &owner,
        &ConsentType::Research,
        &grantee,
        &ConsentScope::ReadMedical,
    );

    env.ledger().with_mut(|li| {
        li.timestamp += 365 * 24 * 60 * 60 + 1;
    });

    // Explicit expiry processing should emit exactly one notification for the transition.
    client.process_expired_consents(&pet_id);

    let events = env.events().all();
    let expiry_events = events
        .iter()
        .filter(|e| e.1.iter().any(|t| t == &soroban_sdk::symbol_short!("cnsnt_exp")))
        .count();
    assert_eq!(expiry_events, 1);

    // A second explicit processing call must not re-emit for the already-processed transition.
    client.process_expired_consents(&pet_id);

    let events_after = env.events().all();
    let expiry_events_after = events_after
        .iter()
        .filter(|e| e.1.iter().any(|t| t == &soroban_sdk::symbol_short!("cnsnt_exp")))
        .count();
    assert_eq!(expiry_events_after, 1);
}

#[test]
fn test_rejected_mutation_leaves_stored_state_unchanged() {
    let (env, client, _admin) = setup();
    let owner = Address::generate(&env);
    let stranger = Address::generate(&env);

    let pet_id = register_pet(&client, &env, &owner, PrivacyLevel::Private);

    // A stranger attempting to revoke a consent they do not own must be rejected.
    let grantee = Address::generate(&env);
    client.grant_consent(
        &pet_id,
        &owner,
        &ConsentType::Research,
        &grantee,
        &ConsentScope::ReadMedical,
    );

    let before = client.get_pet_full_profile_batch(&pet_id, &owner).unwrap();
    assert_eq!(before.active_consents.len(), 1);

    let result = client.try_revoke_consent(&pet_id, &stranger, &grantee, &ConsentType::Research);
    assert!(result.is_err());

    let after = client.get_pet_full_profile_batch(&pet_id, &owner).unwrap();
    assert_eq!(after.active_consents.len(), 1);
}

// ============================================================================
// Issue #614: batch profile must exclude soft-deleted medical records
// ============================================================================

#[test]
fn test_batch_latest_record_skips_deleted() {
    use soroban_sdk::Vec;

    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let vet = Address::generate(&env);
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Del"),
        &String::from_str(&env, "LIC-DEL"),
        &String::from_str(&env, "General"),
    );
    client.verify_vet(&admin, &vet);

    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Fluffy"),
        &String::from_str(&env, "2021-01-01"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Siamese"),
        &String::from_str(&env, "White"),
        &5,
        &None,
        &PrivacyLevel::Public,
    );

    // Create two records at distinct ledger timestamps.
    let r1 = client.add_medical_record(
        &pet_id,
        &vet,
        &String::from_str(&env, "Checkup A"),
        &String::from_str(&env, "Treatment"),
        &Vec::new(&env),
        &String::from_str(&env, "notes"),
    );

    env.ledger().with_mut(|li| li.timestamp += 1000);
    let r2 = client.add_medical_record(
        &pet_id,
        &vet,
        &String::from_str(&env, "Checkup B"),
        &String::from_str(&env, "Treatment"),
        &Vec::new(&env),
        &String::from_str(&env, "notes"),
    );

    // Delete the newer record.
    client.delete_medical_record(&pet_id, &r2, &owner);

    // Batch must now point to r1, not the deleted r2.
    let batch = client.get_pet_full_profile_batch(&pet_id, &owner).unwrap();
    assert!(batch.latest_medical_record.is_some());
    assert_eq!(batch.latest_medical_record.unwrap().id, r1);
}

#[test]
fn test_batch_no_latest_record_when_all_deleted() {
    use soroban_sdk::Vec;

    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let vet = Address::generate(&env);
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Del2"),
        &String::from_str(&env, "LIC-DEL2"),
        &String::from_str(&env, "General"),
    );
    client.verify_vet(&admin, &vet);

    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Buddy2"),
        &String::from_str(&env, "2021-01-01"),
        &Gender::Male,
        &Species::Dog,
        &String::from_str(&env, "Labrador"),
        &String::from_str(&env, "Black"),
        &20,
        &None,
        &PrivacyLevel::Public,
    );

    let r1 = client.add_medical_record(
        &pet_id,
        &vet,
        &String::from_str(&env, "Checkup C"),
        &String::from_str(&env, "Treatment"),
        &Vec::new(&env),
        &String::from_str(&env, "notes"),
    );
    env.ledger().with_mut(|li| li.timestamp += 1000);
    let r2 = client.add_medical_record(
        &pet_id,
        &vet,
        &String::from_str(&env, "Checkup D"),
        &String::from_str(&env, "Treatment"),
        &Vec::new(&env),
        &String::from_str(&env, "notes"),
    );

    // Delete both records.
    client.delete_medical_record(&pet_id, &r2, &owner);
    client.delete_medical_record(&pet_id, &r1, &owner);

    // Batch must return None for latest_medical_record.
    let batch = client.get_pet_full_profile_batch(&pet_id, &owner).unwrap();
    assert!(batch.latest_medical_record.is_none());
}

// ============================================================================
// Issue #614: batch profile must exclude soft-deleted medical records
// ============================================================================

fn setup_with_vet() -> (Env, KoraContractClient<'static>, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register_contract(None, KoraContract);
    let client = KoraContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.init_admin(&admin);

    let owner = Address::generate(&env);
    let vet = Address::generate(&env);
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Test"),
        &String::from_str(&env, "LIC-TEST"),
        &String::from_str(&env, "General"),
    );
    client.verify_vet(&admin, &vet);

    let pet_id = client.register_pet(
        &owner,
        &String::from_str(&env, "Fluffy"),
        &String::from_str(&env, "2021-01-01"),
        &Gender::Female,
        &Species::Cat,
        &String::from_str(&env, "Siamese"),
        &String::from_str(&env, "White"),
        &5,
        &None,
        &PrivacyLevel::Public,
    );

    (env, client, admin, owner, pet_id)
}

fn add_record_full<'a>(
    client: &KoraContractClient<'a>,
    env: &Env,
    vet: &Address,
    pet_id: u64,
    diagnosis: &str,
) -> u64 {
    use soroban_sdk::Vec;
    client.add_medical_record(
        &pet_id,
        vet,
        &String::from_str(env, diagnosis),
        &String::from_str(env, "Treatment"),
        &Vec::new(env),
        &String::from_str(env, "notes"),
    )
}

#[test]
fn test_batch_latest_record_skips_deleted() {
    let (env, client, _admin, owner, pet_id) = setup_with_vet();
    let vet = Address::generate(&env);
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Del"),
        &String::from_str(&env, "LIC-DEL"),
        &String::from_str(&env, "General"),
    );
    client.verify_vet(&_admin, &vet);

    // Create two records at distinct timestamps.
    let r1 = add_record_full(&client, &env, &vet, pet_id, "Checkup A");

    env.ledger().with_mut(|li| li.timestamp += 1000);
    let r2 = add_record_full(&client, &env, &vet, pet_id, "Checkup B");

    // Delete the newer record.
    client.delete_medical_record(&pet_id, &r2, &owner);

    // Batch must now point to r1, not the deleted r2.
    let batch = client.get_pet_full_profile_batch(&pet_id, &owner).unwrap();
    assert!(batch.latest_medical_record.is_some());
    assert_eq!(batch.latest_medical_record.unwrap().id, r1);
}

#[test]
fn test_batch_no_latest_record_when_all_deleted() {
    let (env, client, _admin, owner, pet_id) = setup_with_vet();
    let vet = Address::generate(&env);
    client.register_vet(
        &vet,
        &String::from_str(&env, "Dr. Del2"),
        &String::from_str(&env, "LIC-DEL2"),
        &String::from_str(&env, "General"),
    );
    client.verify_vet(&_admin, &vet);

    let r1 = add_record_full(&client, &env, &vet, pet_id, "Checkup C");
    env.ledger().with_mut(|li| li.timestamp += 1000);
    let r2 = add_record_full(&client, &env, &vet, pet_id, "Checkup D");

    // Delete both records.
    client.delete_medical_record(&pet_id, &r2, &owner);
    client.delete_medical_record(&pet_id, &r1, &owner);

    // Batch must return None for latest_medical_record.
    let batch = client.get_pet_full_profile_batch(&pet_id, &owner).unwrap();
    assert!(batch.latest_medical_record.is_none());
}
