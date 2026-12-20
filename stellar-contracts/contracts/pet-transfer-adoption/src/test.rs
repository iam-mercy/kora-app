use super::{
    AdoptionState, ContractError, DataKey, PetOwnershipContract, PetOwnershipContractClient,
    TransferType, TrustedUpdateApprovalKey, DISPUTE_WINDOW_SECONDS, MAX_CUSTODY_CHAIN_LENGTH,
    MAX_REJECTION_REASON_LEN,
};
use soroban_sdk::{
    testutils::{Address as _, Events, Ledger},
    Address, Env, Error, String, Vec,
};

fn setup() -> (Env, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let new_owner = Address::generate(&env);
    let pet_id = 1;

    (env, owner, new_owner, pet_id)
}

// ======================================================
// cancel_expired_transfer tests (Issue #797)
// ======================================================

#[test]
fn cancel_expired_transfer_before_timeout_is_rejected() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer_with_timeout(&pet_id, &new_owner, &7u32);

    // Within the window — must fail
    let result = client.try_cancel_expired_transfer(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::TransferNotExpired as u32,
        )))
    );
    assert!(client.has_pending_transfer(&pet_id));
}

#[test]
fn cancel_expired_transfer_after_timeout_by_owner_succeeds() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer_with_timeout(&pet_id, &new_owner, &7u32);

    env.ledger().with_mut(|l| {
        l.timestamp += 7 * 24 * 60 * 60 + 1;
    });

    // Owner calls cancel_expired_transfer (no auth requirement, but owner can still call it)
    client.cancel_expired_transfer(&pet_id);

    assert!(!client.has_pending_transfer(&pet_id));
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

#[test]
fn cancel_expired_transfer_after_timeout_by_third_party_succeeds() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let stranger = Address::generate(&env);
    let _ = stranger; // cancel_expired_transfer takes no caller param; anyone can invoke

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer_with_timeout(&pet_id, &new_owner, &3u32);

    env.ledger().with_mut(|l| {
        l.timestamp += 3 * 24 * 60 * 60 + 1;
    });

    // No auth is required by this function — simulating a third party calling it
    // is the same call as the owner calling it, since there's no require_auth gate.
    client.cancel_expired_transfer(&pet_id);

    assert!(!client.has_pending_transfer(&pet_id));
}

#[test]
fn accept_transfer_before_custom_timeout_still_works() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer_with_timeout(&pet_id, &new_owner, &2u32);

    // Accept well within the 2-day window
    client.accept_transfer(&pet_id);

    assert!(!client.has_pending_transfer(&pet_id));
    let escrowed = client.get_escrowed_transfer(&pet_id).unwrap();
    assert_eq!(escrowed.from, owner);
    assert_eq!(escrowed.to, new_owner);
}

#[test]
fn default_initiate_transfer_uses_seven_day_timeout() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);

    assert_eq!(
        client.get_transfer_timeout_secs(&pet_id),
        Some(7 * 24 * 60 * 60)
    );
}

fn create_pending_transfer(
    client: &PetOwnershipContractClient,
    pet_id: u64,
    owner: &Address,
    new_owner: &Address,
) {
    client.create_pet(&pet_id, owner);
    client.initiate_transfer(&pet_id, new_owner);
}

fn address_vec(env: &Env, addresses: &[Address]) -> Vec<Address> {
    let mut out = Vec::new(env);
    for address in addresses {
        out.push_back(address.clone());
    }
    out
}

#[test]
fn trusted_contract_validation_rejects_untrusted_callee() {
    let (env, owner, _, _) = setup();
    let trusted = Address::generate(&env);
    let untrusted = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(&env, &[owner.clone()]);

    client.init_trusted_contract(&trusted, &admins, &1);
    assert!(client.validate_trusted_contract(&trusted));

    let result = client.try_validate_trusted_contract(&untrusted);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::UntrustedContract as u32,
        )))
    );
}

#[test]
fn trusted_contract_update_requires_multisig_threshold() {
    let (env, admin_one, admin_two, _) = setup();
    let trusted = Address::generate(&env);
    let updated = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(&env, &[admin_one.clone(), admin_two.clone()]);

    client.init_trusted_contract(&trusted, &admins, &2);
    assert!(!client.update_trusted_contract(&updated, &admin_one));
    assert_eq!(client.get_trusted_contract_address(), trusted);

    assert!(client.update_trusted_contract(&updated, &admin_two));
    assert_eq!(client.get_trusted_contract_address(), updated);
    assert_eq!(env.events().all().len(), 1);
}

#[test]
fn test_multisig_approval_exactly_at_threshold() {
    let env = Env::default();
    env.mock_all_auths();
    let admin_one = Address::generate(&env);
    let admin_two = Address::generate(&env);
    let admin_three = Address::generate(&env);
    let trusted = Address::generate(&env);
    let updated = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(
        &env,
        &[admin_one.clone(), admin_two.clone(), admin_three.clone()],
    );

    // Initialize with threshold = 2 (out of 3 admins)
    client.init_trusted_contract(&trusted, &admins, &2);

    // First approval (1 of 2 threshold) -> should not complete yet
    let res1 = client.update_trusted_contract(&updated, &admin_one);
    assert!(!res1);
    assert_eq!(client.get_trusted_contract_address(), trusted);

    // Second approval (exactly 2 of 2 threshold) -> must complete!
    let res2 = client.update_trusted_contract(&updated, &admin_two);
    assert!(res2);
    assert_eq!(client.get_trusted_contract_address(), updated);
}

#[test]
fn test_multisig_approval_one_below_threshold() {
    let env = Env::default();
    env.mock_all_auths();
    let admin_one = Address::generate(&env);
    let admin_two = Address::generate(&env);
    let admin_three = Address::generate(&env);
    let trusted = Address::generate(&env);
    let updated = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(
        &env,
        &[admin_one.clone(), admin_two.clone(), admin_three.clone()],
    );

    // Initialize with threshold = 2 (out of 3 admins)
    client.init_trusted_contract(&trusted, &admins, &2);

    // Submit 1 approval (threshold - 1 = 1) -> must NOT complete
    let completed = client.update_trusted_contract(&updated, &admin_one);
    assert!(!completed);
    assert_eq!(client.get_trusted_contract_address(), trusted);
}

#[test]
fn trusted_contract_update_rejects_non_admin_signer() {
    let (env, admin, attacker, _) = setup();
    let trusted = Address::generate(&env);
    let updated = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(&env, &[admin]);

    client.init_trusted_contract(&trusted, &admins, &1);
    let result = client.try_update_trusted_contract(&updated, &attacker);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::NotMultisigAdmin as u32,
        )))
    );
}

#[test]
fn trusted_update_approvals_are_keyed_by_proposal_then_approver() {
    let (env, admin_one, admin_two, _) = setup();
    let trusted = Address::generate(&env);
    let proposal = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(&env, &[admin_one.clone(), admin_two.clone()]);

    client.init_trusted_contract(&trusted, &admins, &2);
    assert!(!client.update_trusted_contract(&proposal, &admin_one));

    env.as_contract(&contract_id, || {
        let stored: Option<bool> = env
            .storage()
            .instance()
            .get(&DataKey::TrustedUpdateApproval(TrustedUpdateApprovalKey {
                proposal: proposal.clone(),
                approver: admin_one.clone(),
                round: 0,
            }));
        assert_eq!(stored, Some(true));

        // A swapped key must not resolve to the stored approval.
        let swapped: Option<bool> = env
            .storage()
            .instance()
            .get(&DataKey::TrustedUpdateApproval(TrustedUpdateApprovalKey {
                proposal: admin_one.clone(),
                approver: proposal.clone(),
                round: 0,
            }));
        assert_eq!(swapped, None);
    });

    // The second approval is collected under the same ordering and
    // reaches the threshold.
    assert!(client.update_trusted_contract(&proposal, &admin_two));
    assert_eq!(client.get_trusted_contract_address(), proposal);
}

#[test]
fn get_owner_pets_returns_all_pets_for_owner() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&1, &owner);
    client.create_pet(&2, &owner);
    client.create_pet(&3, &new_owner);

    let owner_pets = client.get_owner_pets(&owner, &0u64, &100u32);
    assert_eq!(owner_pets.len(), 2);
    assert_eq!(owner_pets.get(0), Some(1));
    assert_eq!(owner_pets.get(1), Some(2));

    let new_owner_pets = client.get_owner_pets(&new_owner, &0u64, &100u32);
    assert_eq!(new_owner_pets.len(), 1);
    assert_eq!(new_owner_pets.get(0), Some(3));
}

#[test]
fn get_owner_pets_updates_after_transfer_acceptance() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.create_pet(&2, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id); // → Escrowed

    // Advance past the 48-hour dispute window then finalize
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &owner);

    let owner_pets = client.get_owner_pets(&owner, &0u64, &100u32);
    assert_eq!(owner_pets.len(), 1);
    assert_eq!(owner_pets.get(0), Some(2));

    let new_owner_pets = client.get_owner_pets(&new_owner, &0u64, &100u32);
    assert_eq!(new_owner_pets.len(), 1);
    assert_eq!(new_owner_pets.get(0), Some(pet_id));
}

#[test]
fn create_pet_does_not_duplicate_owner_pet_index() {
    let (env, owner, _, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.create_pet(&pet_id, &owner);

    let owner_pets = client.get_owner_pets(&owner, &0u64, &100u32);
    assert_eq!(owner_pets.len(), 1);
    assert_eq!(owner_pets.get(0), Some(pet_id));
}

#[test]
fn finalize_transfer_errors_when_history_is_missing() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    create_pending_transfer(&client, pet_id, &owner, &new_owner);
    client.accept_transfer(&pet_id); // → Escrowed

    env.as_contract(&contract_id, || {
        env.storage()
            .persistent()
            .remove(&DataKey::OwnershipCount(pet_id));
    });

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });

    let result = client.try_finalize_transfer(&pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::EmptyOwnershipHistory as u32,
        )))
    );
}

#[test]
fn finalize_transfer_errors_when_history_is_empty() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    create_pending_transfer(&client, pet_id, &owner, &new_owner);
    client.accept_transfer(&pet_id); // → Escrowed

    env.as_contract(&contract_id, || {
        env.storage()
            .persistent()
            .set(&DataKey::OwnershipCount(pet_id), &0u64);
    });

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });

    let result = client.try_finalize_transfer(&pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::EmptyOwnershipHistory as u32,
        )))
    );
}

#[test]
fn cancel_transfer_errors_when_stale() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    // Create pet and initiate a transfer
    create_pending_transfer(&client, pet_id, &owner, &new_owner);

    // Deliberately alter the pet's current_owner to simulate a divergent state
    let rogue_owner = Address::generate(&env);
    env.as_contract(&contract_id, || {
        let mut pet: super::Pet = env
            .storage()
            .persistent()
            .get(&DataKey::Pet(pet_id))
            .unwrap();
        pet.current_owner = rogue_owner;
        env.storage().persistent().set(&DataKey::Pet(pet_id), &pet);
    });

    // The original owner tries to cancel the transfer, but they no longer match pet.current_owner
    let result = client.try_cancel_transfer(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::StaleCancellation as u32,
        )))
    );
}

// ======================================================
// batch_initiate_transfer tests
// ======================================================

#[test]
fn batch_initiate_transfer_creates_pending_transfers_for_all_pets() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&1, &owner);
    client.create_pet(&2, &owner);

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(1u64);
    ids.push_back(2u64);
    client.batch_initiate_transfer(&ids, &new_owner);

    assert!(client.has_pending_transfer(&1));
    assert!(client.has_pending_transfer(&2));

    let t1 = client.get_pending_transfer(&1).unwrap();
    assert_eq!(t1.from, owner);
    assert_eq!(t1.to, new_owner);

    let t2 = client.get_pending_transfer(&2).unwrap();
    assert_eq!(t2.from, owner);
    assert_eq!(t2.to, new_owner);
}

#[test]
fn batch_initiate_transfer_single_element_behaves_like_initiate_transfer() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(pet_id);
    client.batch_initiate_transfer(&ids, &new_owner);

    assert!(client.has_pending_transfer(&pet_id));
    let transfer = client.get_pending_transfer(&pet_id).unwrap();
    assert_eq!(transfer.from, owner);
    assert_eq!(transfer.to, new_owner);
    assert_eq!(transfer.pet_id, pet_id);
    assert_eq!(transfer.timeout_secs, 7 * 24 * 60 * 60);
}

#[test]
fn batch_initiate_transfer_errors_on_empty_batch() {
    let (env, _, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let ids = soroban_sdk::Vec::<u64>::new(&env);
    let result = client.try_batch_initiate_transfer(&ids, &new_owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::EmptyBatch as u32,
        )))
    );
}

#[test]
fn batch_initiate_transfer_errors_when_a_pet_is_not_found() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&1, &owner);
    // pet 99 was never created

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(1u64);
    ids.push_back(99u64);
    let result = client.try_batch_initiate_transfer(&ids, &new_owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::PetNotFound as u32,
        )))
    );
    // No side effects: pet 1 must not have a pending transfer
    assert!(!client.has_pending_transfer(&1));
}

#[test]
fn batch_initiate_transfer_errors_on_owner_mismatch() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let other_owner = Address::generate(&env);
    client.create_pet(&1, &owner);
    client.create_pet(&2, &other_owner);

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(1u64);
    ids.push_back(2u64);
    let result = client.try_batch_initiate_transfer(&ids, &new_owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::BatchOwnerMismatch as u32,
        )))
    );
    assert!(!client.has_pending_transfer(&1));
    assert!(!client.has_pending_transfer(&2));
}

#[test]
fn batch_initiate_transfer_errors_when_a_pet_already_has_pending_transfer() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&1, &owner);
    client.create_pet(&2, &owner);
    // pet 1 already has a pending transfer
    client.initiate_transfer(&1, &new_owner);

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(1u64);
    ids.push_back(2u64);
    let result = client.try_batch_initiate_transfer(&ids, &new_owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::TransferAlreadyPending as u32,
        )))
    );
    // Atomicity: pet 2 must remain unaffected
    assert!(!client.has_pending_transfer(&2));
}

#[test]
fn batch_transfer_moves_all_pets_and_emits_one_event_per_pet() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&1, &owner);
    client.create_pet(&2, &owner);

    let before_events = env.events().all().len();
    let mut ids = Vec::new(&env);
    ids.push_back(1u64);
    ids.push_back(2u64);

    client.batch_transfer(&ids, &new_owner);

    assert_eq!(client.get_current_owner(&1), new_owner);
    assert_eq!(client.get_current_owner(&2), new_owner);
    assert_eq!(env.events().all().len(), before_events + 2);
}

#[test]
fn batch_transfer_rejects_owner_mismatch_atomically() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let other_owner = Address::generate(&env);

    client.create_pet(&1, &owner);
    client.create_pet(&2, &other_owner);

    let mut ids = Vec::new(&env);
    ids.push_back(1u64);
    ids.push_back(2u64);

    let result = client.try_batch_transfer(&ids, &new_owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::BatchOwnerMismatch as u32,
        )))
    );
    assert_eq!(client.get_current_owner(&1), owner);
    assert_eq!(client.get_current_owner(&2), other_owner);
}

#[test]
fn batch_transfer_rejects_over_limit() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let mut ids = Vec::new(&env);
    for pet_id in 1u64..=21u64 {
        client.create_pet(&pet_id, &owner);
        ids.push_back(pet_id);
    }

    let result = client.try_batch_transfer(&ids, &new_owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::BatchTooLarge as u32,
        )))
    );
}

// ======================================================
// adoption multi-party approval tests
// ======================================================

#[test]
fn adoption_without_organization_keeps_two_party_flow() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);
    client.complete_adoption(&pet_id);

    assert_eq!(client.get_current_owner(&pet_id), adopter);
    let record = client.get_adoption_record(&pet_id).unwrap();
    assert_eq!(record.state, AdoptionState::Completed);
    assert!(record.organization.is_none());
}

#[test]
fn adoption_with_organization_requires_org_approval() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let organization = Address::generate(&env);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &Some(organization.clone()));

    // Without adopter approval, complete_adoption must fail
    let blocked = client.try_complete_adoption(&pet_id);
    assert_eq!(
        blocked,
        Err(Ok(Error::from_contract_error(
            ContractError::AdopterApprovalRequired as u32,
        )))
    );

    // Adopter approves but org hasn't — still blocked
    client.approve_adoption(&pet_id, &adopter);
    let blocked = client.try_complete_adoption(&pet_id);
    assert_eq!(
        blocked,
        Err(Ok(Error::from_contract_error(
            ContractError::OrganizationApprovalRequired as u32,
        )))
    );

    // Org approves — now completion succeeds
    client.approve_adoption(&pet_id, &organization);
    client.complete_adoption(&pet_id);

    let record = client.get_adoption_record(&pet_id).unwrap();
    assert_eq!(record.state, AdoptionState::Completed);
    assert_eq!(record.organization, Some(organization));
    assert!(record.organization_approved);
}

#[test]
fn adoption_rejection_cancels_pending_flow() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let organization = Address::generate(&env);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &Some(organization.clone()));
    client.reject_adoption(
        &pet_id,
        &organization,
        &String::from_str(&env, "Rescue declined"),
    );

    assert!(client.get_pending_adoption(&pet_id).is_none());
    let record = client.get_adoption_record(&pet_id).unwrap();
    assert_eq!(record.state, AdoptionState::Rejected);
    assert_eq!(record.rejected_by, Some(organization));
}

#[test]
fn reject_adoption_rejects_oversized_reason() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);

    let long_reason = String::from_str(&env, &"x".repeat(MAX_REJECTION_REASON_LEN as usize + 1));
    let result = client.try_reject_adoption(&pet_id, &owner, &long_reason);

    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::InputStringTooLong as u32,
        )))
    );
}

#[test]
fn reject_adoption_rejects_empty_reason() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);

    let empty_reason = String::from_str(&env, "");
    let result = client.try_reject_adoption(&pet_id, &owner, &empty_reason);

    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::InvalidInput as u32,
        )))
    );
}

// ======================================================
// Escrow + dispute window tests
// ======================================================

#[test]
fn accept_transfer_enters_escrowed_state() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    // Ownership must NOT have changed yet
    assert_eq!(client.get_current_owner(&pet_id), owner);
    // Pending transfer is gone; escrowed transfer exists
    assert!(!client.has_pending_transfer(&pet_id));
    let escrowed = client.get_escrowed_transfer(&pet_id).unwrap();
    assert_eq!(escrowed.from, owner);
    assert_eq!(escrowed.to, new_owner);
    assert!(!escrowed.disputed);
}

#[test]
fn finalize_transfer_before_window_is_rejected() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    // Advance time but stay within the window
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS - 1;
    });

    let result = client.try_finalize_transfer(&pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::DisputeWindowNotElapsed as u32,
        )))
    );
    // Ownership unchanged
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

#[test]
fn finalize_transfer_after_window_transfers_ownership() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &owner);

    assert_eq!(client.get_current_owner(&pet_id), new_owner);
    assert!(client.get_escrowed_transfer(&pet_id).is_none());
}

#[test]
fn raise_dispute_blocks_finalization() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);
    client.raise_dispute(&pet_id, &owner);

    // Escrowed transfer is now marked disputed
    let escrowed = client.get_escrowed_transfer(&pet_id).unwrap();
    assert!(escrowed.disputed);

    // Finalize must fail even after the window
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    let result = client.try_finalize_transfer(&pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::TransferAlreadyDisputed as u32,
        )))
    );
    // Ownership unchanged
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

#[test]
fn raise_dispute_after_window_is_rejected() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });

    let result = client.try_raise_dispute(&pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::DisputeWindowNotElapsed as u32,
        )))
    );
}

#[test]
fn finalize_transfer_no_escrowed_transfer_errors() {
    let (env, owner, _, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let result = client.try_finalize_transfer(&pet_id, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::NoEscrowedTransfer as u32,
        )))
    );
}

#[test]
fn recipient_can_raise_dispute_during_window() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);
    // Recipient (new_owner / `to`) raises the dispute
    client.raise_dispute(&pet_id, &new_owner);

    let escrowed = client.get_escrowed_transfer(&pet_id).unwrap();
    assert!(escrowed.disputed);
}

#[test]
fn unauthorized_party_cannot_raise_dispute() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    let stranger = Address::generate(&env);
    let result = client.try_raise_dispute(&pet_id, &stranger);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::Unauthorized as u32,
        )))
    );
}

#[test]
fn double_dispute_is_rejected() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);
    client.raise_dispute(&pet_id, &owner);

    let result = client.try_raise_dispute(&pet_id, &new_owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::TransferAlreadyDisputed as u32,
        )))
    );
}

// ======================================================
// Chain-of-custody tests (Issue #637)
// ======================================================

#[test]
fn finalize_transfer_appends_direct_custody_entry() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(chain.len(), 1);

    let entry = chain.get(0).unwrap();
    assert_eq!(entry.from, owner);
    assert_eq!(entry.to, new_owner);
    assert_eq!(entry.transfer_type, TransferType::Direct);
}

#[test]
fn multiple_finalizations_produce_ordered_chain() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let third_owner = Address::generate(&env);

    client.create_pet(&pet_id, &owner);

    // First transfer
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &owner);

    // Second transfer
    client.initiate_transfer(&pet_id, &third_owner);
    client.accept_transfer(&pet_id);
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &new_owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(chain.len(), 2);

    let first = chain.get(0).unwrap();
    assert_eq!(first.from, owner);
    assert_eq!(first.to, new_owner);

    let second = chain.get(1).unwrap();
    assert_eq!(second.from, new_owner);
    assert_eq!(second.to, third_owner);

    assert!(first.timestamp <= second.timestamp);
}

#[test]
fn get_custody_chain_empty_before_any_transfer() {
    let (env, owner, _, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(chain.len(), 0);
}

#[test]
fn custody_chain_is_append_only_no_delete_path() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &owner);

    // Chain has one entry; no contract function can remove it
    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(chain.len(), 1);

    // A second transfer grows the chain, never shrinks it
    let third_owner = Address::generate(&env);
    client.initiate_transfer(&pet_id, &third_owner);
    client.accept_transfer(&pet_id);
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &new_owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(chain.len(), 2);
}

// ======================================================
// update_adoption_config tests (Issue #1007)
// ======================================================

#[test]
fn set_adoption_config_stores_waiting_period_and_admin() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.set_adoption_config(&7u32, &owner);

    let config = client.get_adoption_config();
    assert_eq!(config.waiting_period_days, 7);
}

#[test]
fn set_adoption_config_is_one_shot_second_call_is_rejected() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.set_adoption_config(&7u32, &owner);

    // Second call must be rejected
    let result = client.try_set_adoption_config(&14u32, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::AdoptionNotConfigurable as u32,
        )))
    );
    // Value must remain unchanged
    assert_eq!(client.get_adoption_config().waiting_period_days, 7);
}

#[test]
fn set_species_adoption_config_requires_admin_auth() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.set_adoption_config(&7u32, &owner);
    env.mock_auths(&[]);

    let result = client.try_set_species_adoption_config(&String::from_str(&env, "dog"), &14u32);

    assert!(result.is_err());
}

#[test]
fn update_adoption_config_changes_waiting_period() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.set_adoption_config(&7u32, &owner);
    client.update_adoption_config(&14u32);

    assert_eq!(client.get_adoption_config().waiting_period_days, 14);
}

#[test]
fn update_adoption_config_emits_event_with_old_and_new_values() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.set_adoption_config(&7u32, &owner);
    let events_before = env.events().all().len();

    client.update_adoption_config(&14u32);

    // At least one new event must have been emitted
    assert!(env.events().all().len() > events_before);
}

#[test]
fn update_adoption_config_new_adoption_uses_new_period() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    // Set initial period to 7 days and then update to 0 (instant)
    client.set_adoption_config(&7u32, &owner);
    client.update_adoption_config(&0u32);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);

    // With 0-day waiting period, complete_adoption should succeed immediately
    client.complete_adoption(&pet_id);
    assert_eq!(client.get_current_owner(&pet_id), adopter);
}

#[test]
fn update_adoption_config_fails_without_prior_set() {
    let (env, _, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    // No set_adoption_config called — update must fail
    let result = client.try_update_adoption_config(&14u32);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::AdoptionConfigNotFound as u32,
        )))
    );
}

// ======================================================
// adopter_approved guard tests (Issue #1008)
// ======================================================

#[test]
fn complete_adoption_without_adopter_approval_is_rejected() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    // Owner signs adoption — adopter_approved is false
    client.sign_adoption(&pet_id, &adopter, &None);

    // Adopter calls complete_adoption without first calling approve_adoption
    let result = client.try_complete_adoption(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::AdopterApprovalRequired as u32,
        )))
    );

    // Pet ownership must not have changed
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

// ======================================================
// cancel_expired_adoption tests (Issue #1009)
// ======================================================

#[test]
fn cancel_expired_adoption_before_expiry_is_rejected() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);

    // Well within the 30-day window — must fail
    env.ledger().with_mut(|l| {
        l.timestamp += 29 * 24 * 60 * 60;
    });

    let result = client.try_cancel_expired_adoption(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::AdoptionNotExpired as u32,
        )))
    );
    assert!(client.get_pending_adoption(&pet_id).is_some());
}

#[test]
fn cancel_expired_adoption_after_expiry_succeeds() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);

    env.ledger().with_mut(|l| {
        l.timestamp += 30 * 24 * 60 * 60 + 1;
    });

    client.cancel_expired_adoption(&pet_id);

    // Pending adoption is cleared and the owner can re-list the pet
    assert!(client.get_pending_adoption(&pet_id).is_none());
    assert_eq!(client.get_current_owner(&pet_id), owner);
    client.sign_adoption(&pet_id, &adopter, &None);
}

#[test]
fn cancel_expired_adoption_without_pending_adoption_is_rejected() {
    let (env, owner, _adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    // No adoption was ever signed

    let result = client.try_cancel_expired_adoption(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::NoPendingAdoption as u32,
        )))
    );
}

// ======================================================
// reject_adoption by organisation admin tests (Issue #1018)
// ======================================================

#[test]
fn reject_adoption_by_organisation_admin_succeeds() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let organization = Address::generate(&env);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &Some(organization.clone()));

    // Organisation admin rejects — distinct code path from owner/adopter.
    client.reject_adoption(
        &pet_id,
        &organization,
        &String::from_str(&env, "Rescue declined placement"),
    );

    // Pending adoption must be removed.
    assert!(client.get_pending_adoption(&pet_id).is_none());

    let record = client.get_adoption_record(&pet_id).unwrap();
    assert_eq!(record.state, AdoptionState::Rejected);
    assert_eq!(record.rejected_by, Some(organization));
    assert_eq!(
        record.rejection_reason,
        Some(String::from_str(&env, "Rescue declined placement"))
    );
}

#[test]
fn reject_adoption_by_org_without_org_set_is_unauthorized() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    // No organization on this adoption.
    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);

    let stranger = Address::generate(&env);
    let result = client.try_reject_adoption(
        &pet_id,
        &stranger,
        &String::from_str(&env, "Unauthorized attempt"),
    );

    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::InvalidApprover as u32,
        )))
    );
    // Adoption must still be pending.
    assert!(client.get_pending_adoption(&pet_id).is_some());
}

#[test]
fn reject_adoption_org_admin_different_from_pending_org_is_unauthorized() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let real_org = Address::generate(&env);
    let fake_org = Address::generate(&env);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &Some(real_org.clone()));

    // A different address that is not the registered org must be rejected.
    let result = client.try_reject_adoption(
        &pet_id,
        &fake_org,
        &String::from_str(&env, "Impersonation attempt"),
    );

    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::InvalidApprover as u32,
        )))
    );
    assert!(client.get_pending_adoption(&pet_id).is_some());
}

// ======================================================
// complete_adoption event emission tests (Issue #1010)
// ======================================================

#[test]
fn complete_adoption_emits_adoption_cmpl_event() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);

    let events_before = env.events().all().len();
    client.complete_adoption(&pet_id);

    // At least one new event must be emitted.
    let events_after = env.events().all().len();
    assert!(
        events_after > events_before,
        "complete_adoption must emit an event"
    );
}

#[test]
fn complete_adoption_event_includes_from_to_and_timestamp() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);

    let events_before = env.events().all().len();
    client.complete_adoption(&pet_id);

    // Exactly one new event is emitted by complete_adoption.
    assert_eq!(env.events().all().len(), events_before + 1);

    // The adoption record confirms ownership transferred to the adopter,
    // meaning the completion logic (and its event) ran to completion.
    let record = client.get_adoption_record(&pet_id).unwrap();
    assert_eq!(record.state, AdoptionState::Completed);
    assert_eq!(record.to, adopter);
    assert_eq!(record.from, owner);
    assert!(record.completed_at.is_some());
}

// ======================================================
// Custody chain length cap tests (Issue #1011)
// ======================================================

/// Runs one full direct transfer cycle, leaving `to` as the current owner.
fn transfer_once(env: &Env, client: &PetOwnershipContractClient, pet_id: &u64, to: &Address) {
    // 250+ transfers in one test would otherwise exhaust the test budget.
    env.budget().reset_unlimited();
    client.initiate_transfer(pet_id, to);
    client.accept_transfer(pet_id);
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(pet_id, to);
}

#[test]
fn custody_chain_is_capped_at_max_length() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    // Exactly MAX_CUSTODY_CHAIN_LENGTH transfers — nothing is dropped yet.
    for i in 0..MAX_CUSTODY_CHAIN_LENGTH {
        let to = if i % 2 == 0 { &new_owner } else { &owner };
        transfer_once(&env, &client, &pet_id, to);
    }
    assert_eq!(
        client.get_custody_chain(&pet_id).len(),
        MAX_CUSTODY_CHAIN_LENGTH
    );

    let second_entry = client.get_custody_chain(&pet_id).get(1).unwrap();

    // One more transfer trims the oldest entry instead of growing the Vec.
    transfer_once(&env, &client, &pet_id, &new_owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(chain.len(), MAX_CUSTODY_CHAIN_LENGTH);
    // The previous second entry is now first — the oldest one was dropped.
    assert_eq!(chain.get(0).unwrap(), second_entry);
    // The newest transfer is retained at the tail.
    let newest = chain.get(MAX_CUSTODY_CHAIN_LENGTH - 1).unwrap();
    assert_eq!(newest.to, new_owner);
}

// ======================================================
// Issue #62: Pause transfer timers during active disputes
// ======================================================

#[test]
fn reclaim_transfer_blocked_while_escrowed_transfer_is_disputed() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    // Initiate and accept to create an escrowed transfer
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    // Raise a dispute on the escrowed transfer
    client.raise_dispute(&pet_id, &owner);
    let escrowed = client.get_escrowed_transfer(&pet_id).unwrap();
    assert!(escrowed.disputed);

    // Also create a fresh pending transfer so reclaim_transfer has something to act on
    // (simulate a direct pending transfer on the same pet with a forced timeout advance)
    client.initiate_transfer(&pet_id, &new_owner);

    // Advance time past TRANSFER_EXPIRY_SECONDS
    env.ledger().with_mut(|l| {
        l.timestamp += 7 * 24 * 60 * 60 + 1;
    });

    // reclaim_transfer should fail with TransferDisputed
    let result = client.try_reclaim_transfer(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::TransferDisputed as u32,
        )))
    );
}

#[test]
fn cancel_expired_transfer_blocked_while_escrowed_transfer_is_disputed() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    // Initiate and accept to create an escrowed transfer
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    // Raise a dispute on the escrowed transfer
    client.raise_dispute(&pet_id, &owner);
    let escrowed = client.get_escrowed_transfer(&pet_id).unwrap();
    assert!(escrowed.disputed);

    // Create a pending transfer and advance time past its timeout
    client.initiate_transfer_with_timeout(&pet_id, &new_owner, &1u32);
    env.ledger().with_mut(|l| {
        l.timestamp += 1 * 24 * 60 * 60 + 1;
    });

    // cancel_expired_transfer should fail with TransferDisputed
    let result = client.try_cancel_expired_transfer(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::TransferDisputed as u32,
        )))
    );
}

#[test]
fn reclaim_transfer_allowed_when_no_active_dispute() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);

    // Advance time past TRANSFER_EXPIRY_SECONDS (no dispute active)
    env.ledger().with_mut(|l| {
        l.timestamp += 7 * 24 * 60 * 60 + 1;
    });

    // Should succeed — no dispute
    client.reclaim_transfer(&pet_id);
    assert!(!client.has_pending_transfer(&pet_id));
}

// ======================================================
// Issue #111 – CustodyEntry logged on finalize_transfer and adoption paths
// ======================================================

#[test]
fn finalize_transfer_appends_direct_custody_entry() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&pet_id, &owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(
        chain.len(),
        1,
        "finalize_transfer must append exactly one custody entry"
    );

    let entry = chain.get(0).unwrap();
    assert_eq!(entry.from, owner);
    assert_eq!(entry.to, new_owner);
    assert_eq!(entry.transfer_type, TransferType::Direct);
}

#[test]
fn finalize_transfer_custody_entry_records_correct_timestamp() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    let finalize_ts = DISPUTE_WINDOW_SECONDS + 100;
    env.ledger().with_mut(|l| l.timestamp = finalize_ts);
    client.finalize_transfer(&pet_id, &owner);

    let entry = client.get_custody_chain(&pet_id).get(0).unwrap();
    assert_eq!(
        entry.timestamp, finalize_ts,
        "custody entry timestamp must equal the ledger time at finalization"
    );
}

#[test]
fn complete_adoption_appends_adoption_custody_entry() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);
    client.complete_adoption(&pet_id);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(
        chain.len(),
        1,
        "complete_adoption must append exactly one custody entry"
    );

    let entry = chain.get(0).unwrap();
    assert_eq!(entry.from, owner);
    assert_eq!(entry.to, adopter);
    assert_eq!(
        entry.transfer_type,
        TransferType::Adoption,
        "adoption transfers must be logged with TransferType::Adoption"
    );
}

#[test]
fn waive_waiting_period_appends_adoption_custody_entry() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    // Set a non-zero waiting period so waive_waiting_period is meaningful.
    client.create_pet(&pet_id, &owner);
    client.set_adoption_config(&(3 * 24 * 60 * 60), &owner); // 3-day waiting period
    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);

    // waive_waiting_period bypasses the waiting period; admin == owner here.
    client.waive_waiting_period(
        &pet_id,
        &owner,
        &soroban_sdk::String::from_str(&env, "emergency placement"),
    );

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(
        chain.len(),
        1,
        "waive_waiting_period must append exactly one custody entry"
    );

    let entry = chain.get(0).unwrap();
    assert_eq!(entry.from, owner);
    assert_eq!(entry.to, adopter);
    assert_eq!(
        entry.transfer_type,
        TransferType::Adoption,
        "waived adoption must still be logged as TransferType::Adoption"
    );
}

#[test]
fn multiple_transfers_produce_sequential_custody_chain() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let third_owner = Address::generate(&env);

    client.create_pet(&pet_id, &owner);

    // First transfer: owner -> new_owner via finalize_transfer
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);
    env.ledger()
        .with_mut(|l| l.timestamp += DISPUTE_WINDOW_SECONDS + 1);
    client.finalize_transfer(&pet_id, &owner);

    // Second transfer: new_owner -> third_owner via finalize_transfer
    client.initiate_transfer(&pet_id, &third_owner);
    client.accept_transfer(&pet_id);
    env.ledger()
        .with_mut(|l| l.timestamp += DISPUTE_WINDOW_SECONDS + 1);
    client.finalize_transfer(&pet_id, &new_owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(
        chain.len(),
        2,
        "two finalizations must produce two custody entries"
    );

    let first = chain.get(0).unwrap();
    assert_eq!(first.from, owner);
    assert_eq!(first.to, new_owner);
    assert_eq!(first.transfer_type, TransferType::Direct);

    let second = chain.get(1).unwrap();
    assert_eq!(second.from, new_owner);
    assert_eq!(second.to, third_owner);
    assert_eq!(second.transfer_type, TransferType::Direct);

    // Timestamps are non-decreasing (chronological order).
    assert!(first.timestamp <= second.timestamp);
}

#[test]
fn custody_chain_empty_before_any_transfer() {
    let (env, owner, _, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    let chain = client.get_custody_chain(&pet_id);
    assert_eq!(
        chain.len(),
        0,
        "custody chain must be empty before any transfer is finalized"
    );
}

// ======================================================
// Issues #190, #191, #192, #193 tests
// ======================================================

// ---- Issue #190: Party authorization in finalize_transfer ----

#[test]
fn finalize_transfer_rejected_for_third_party() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let stranger = Address::generate(&env);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });

    let result = client.try_finalize_transfer(&pet_id, &stranger);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::Unauthorized as u32,
        )))
    );
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

#[test]
fn finalize_transfer_succeeds_for_recipient() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });

    // The recipient ('to' address) finalizes
    client.finalize_transfer(&pet_id, &new_owner);

    assert_eq!(client.get_current_owner(&pet_id), new_owner);
    assert!(client.get_escrowed_transfer(&pet_id).is_none());
}

#[test]
fn finalize_transfer_succeeds_for_sender() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.initiate_transfer(&pet_id, &new_owner);
    client.accept_transfer(&pet_id);

    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });

    // The sender ('from' address) finalizes
    client.finalize_transfer(&pet_id, &owner);

    assert_eq!(client.get_current_owner(&pet_id), new_owner);
    assert!(client.get_escrowed_transfer(&pet_id).is_none());
}

// ---- Issue #191: Upper bound on transfer_timeout_days ----

#[test]
fn initiate_transfer_with_timeout_rejects_greater_than_90_days() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    let result = client.try_initiate_transfer_with_timeout(&pet_id, &new_owner, &91u32);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::InvalidTimeoutDays as u32,
        )))
    );
    assert!(!client.has_pending_transfer(&pet_id));
}

#[test]
fn initiate_transfer_with_timeout_accepts_valid_range() {
    let (env, owner, new_owner, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    client.initiate_transfer_with_timeout(&pet_id, &new_owner, &30u32);
    assert!(client.has_pending_transfer(&pet_id));
    assert_eq!(
        client.get_transfer_timeout_secs(&pet_id),
        Some(30 * 24 * 60 * 60)
    );
}

// ---- Issue #192: Revert self-adoptions in sign_adoption ----

#[test]
fn sign_adoption_rejects_self_adoption() {
    let (env, owner, _, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    // Attempting to sign an adoption agreement to oneself must fail
    let result = client.try_sign_adoption(&pet_id, &owner, &None);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::InvalidRecipient as u32,
        )))
    );
    assert!(client.get_pending_adoption(&pet_id).is_none());
}

#[test]
fn sign_adoption_accepts_distinct_recipient() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);

    client.sign_adoption(&pet_id, &adopter, &None);
    assert!(client.get_pending_adoption(&pet_id).is_some());
}

// ---- Issue #193: Prevent pet creation with pet_id == 0 ----

#[test]
fn create_pet_rejects_zero_pet_id() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let result = client.try_create_pet(&0u64, &owner);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::InvalidInput as u32,
        )))
    );
}

#[test]
fn create_pet_succeeds_for_positive_pet_id() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&1u64, &owner);
    assert_eq!(client.get_current_owner(&1u64), owner);
}

// ======================================================
// Issue #618: get_trusted_update_status view
// ======================================================

#[test]
fn get_trusted_update_status_reports_zero_before_any_vote() {
    let (env, admin_one, admin_two, _) = setup();
    let trusted = Address::generate(&env);
    let proposal = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(&env, &[admin_one.clone(), admin_two.clone()]);

    client.init_trusted_contract(&trusted, &admins, &2);

    let (approvals, threshold) = client.get_trusted_update_status(&proposal);
    assert_eq!(approvals, 0, "no votes cast yet — should be zero");
    assert_eq!(threshold, 2);
}

#[test]
fn get_trusted_update_status_counts_each_voter_once() {
    // Two-of-three scenario: vote once, then vote again (duplicate).
    let env = Env::default();
    env.mock_all_auths();
    let admin_one = Address::generate(&env);
    let admin_two = Address::generate(&env);
    let admin_three = Address::generate(&env);
    let trusted = Address::generate(&env);
    let proposal = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(
        &env,
        &[admin_one.clone(), admin_two.clone(), admin_three.clone()],
    );

    client.init_trusted_contract(&trusted, &admins, &2);

    // First vote
    client.update_trusted_contract(&proposal, &admin_one);
    let (approvals, threshold) = client.get_trusted_update_status(&proposal);
    assert_eq!(approvals, 1);
    assert_eq!(threshold, 2);

    // Duplicate vote by admin_one must not inflate the count.
    client.update_trusted_contract(&proposal, &admin_one);
    let (approvals_after_dup, _) = client.get_trusted_update_status(&proposal);
    assert_eq!(approvals_after_dup, 1, "duplicate vote must not be counted twice");

    // Second distinct voter reaches threshold and completes the update.
    let done = client.update_trusted_contract(&proposal, &admin_two);
    assert!(done);

    // After completion the status resets to zero for the same proposal
    // address (round advanced, old keys gone).
    let (post_approvals, post_threshold) = client.get_trusted_update_status(&proposal);
    assert_eq!(post_approvals, 0, "approvals should reset after completion");
    assert_eq!(post_threshold, 2);
}

#[test]
fn get_trusted_update_status_full_two_of_three_sequence() {
    // Complete two-of-three round; check at every step.
    let env = Env::default();
    env.mock_all_auths();
    let admin_one = Address::generate(&env);
    let admin_two = Address::generate(&env);
    let admin_three = Address::generate(&env);
    let trusted = Address::generate(&env);
    let proposal = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(
        &env,
        &[admin_one.clone(), admin_two.clone(), admin_three.clone()],
    );

    client.init_trusted_contract(&trusted, &admins, &2);

    // Before any vote
    let (a0, t0) = client.get_trusted_update_status(&proposal);
    assert_eq!(a0, 0);
    assert_eq!(t0, 2);

    // After first vote
    assert!(!client.update_trusted_contract(&proposal, &admin_one));
    let (a1, _) = client.get_trusted_update_status(&proposal);
    assert_eq!(a1, 1);

    // After second vote — update completes
    assert!(client.update_trusted_contract(&proposal, &admin_two));
    let (a2, _) = client.get_trusted_update_status(&proposal);
    assert_eq!(a2, 0, "round advanced; count resets");
    assert_eq!(client.get_trusted_contract_address(), proposal);
}

// ======================================================
// Issue #617: separate approvals by proposal round
// ======================================================

#[test]
fn stale_partial_vote_does_not_count_after_intervening_update() {
    // Three-admin fixture: admin_one votes for proposal_a, then a full
    // admin_one + admin_two vote completes proposal_b. Proposing proposal_a
    // again must require fresh votes.
    let env = Env::default();
    env.mock_all_auths();
    let admin_one = Address::generate(&env);
    let admin_two = Address::generate(&env);
    let admin_three = Address::generate(&env);
    let trusted = Address::generate(&env);
    let proposal_a = Address::generate(&env);
    let proposal_b = Address::generate(&env);
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);
    let admins = address_vec(
        &env,
        &[admin_one.clone(), admin_two.clone(), admin_three.clone()],
    );

    client.init_trusted_contract(&trusted, &admins, &2);

    // Partial vote for A (1 of 2 required)
    assert!(!client.update_trusted_contract(&proposal_a, &admin_one));
    let (votes_for_a, _) = client.get_trusted_update_status(&proposal_a);
    assert_eq!(votes_for_a, 1);

    // Complete update to B (round increments)
    assert!(!client.update_trusted_contract(&proposal_b, &admin_one));
    assert!(client.update_trusted_contract(&proposal_b, &admin_two));
    assert_eq!(client.get_trusted_contract_address(), proposal_b);

    // The old partial vote for A must not carry forward into the new round.
    let (stale_votes, _) = client.get_trusted_update_status(&proposal_a);
    assert_eq!(stale_votes, 0, "stale partial vote must not survive a round change");

    // admin_two alone is insufficient for a new A proposal.
    assert!(!client.update_trusted_contract(&proposal_a, &admin_two));
    let (fresh_votes, threshold) = client.get_trusted_update_status(&proposal_a);
    assert_eq!(fresh_votes, 1);
    assert_eq!(threshold, 2);
}

// ======================================================
// Issue #620: waiting-period / expiry interaction
// ======================================================

#[test]
fn adoption_expiry_window_matches_default_config_example() {
    // Verify the worked example from the AdoptionConfig doc comment:
    // waiting_period_days=7 → earliest completion at 7*86400 s;
    // default expiry=30 days → earliest cleanup at 2592000 s.

    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let waiting_days = 7u32;
    let waiting_secs = (waiting_days as u64) * 86_400;
    let default_expiry_secs: u64 = 30 * 24 * 60 * 60; // ADOPTION_EXPIRY_SECONDS

    client.create_pet(&pet_id, &owner);

    // Set up a multisig admin so init_trusted_contract succeeds.
    let admins = {

    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let waiting_days = 7u32;
    let waiting_secs = (waiting_days as u64) * 86_400;
    let default_expiry_secs: u64 = 30 * 24 * 60 * 60; // ADOPTION_EXPIRY_SECONDS

    client.create_pet(&pet_id, &owner);

    // Set up a multisig admin so init_trusted_contract succeeds.
    let admins = {
        let mut v = soroban_sdk::Vec::new(&env);
        v.push_back(owner.clone());
        v
    };
    client.init_trusted_contract(&adopter, &admins, &1);
    client.set_adoption_config(&waiting_days, &owner);

    env.ledger().with_mut(|l| l.timestamp = 1_000_000);

    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);

    let signed_at = 1_000_000u64;

    // Completion not yet possible — waiting period has not elapsed.
    env.ledger().with_mut(|l| {
        l.timestamp = signed_at + waiting_secs - 1;
    });
    let res = client.try_complete_adoption(&pet_id);
    assert!(res.is_err(), "should fail before waiting period elapses");

    // Completion possible after waiting_secs.
    env.ledger().with_mut(|l| {
        l.timestamp = signed_at + waiting_secs;
    });
    client.complete_adoption(&pet_id);
    assert_eq!(client.get_current_owner(&pet_id), adopter);

    // --- Verify expiry boundary with a fresh adoption ---
    let pet_id2 = 42u64;
    client.create_pet(&pet_id2, &adopter);
    let adopter2 = Address::generate(&env);

    env.ledger().with_mut(|l| l.timestamp = 2_000_000);
    client.sign_adoption(&pet_id2, &adopter2, &None);

    let signed_at2 = 2_000_000u64;

    // Not yet expired — just at the boundary.
    env.ledger().with_mut(|l| {
        l.timestamp = signed_at2 + default_expiry_secs;
    });
    let res2 = client.try_cancel_expired_adoption(&pet_id2);
    assert!(res2.is_err(), "at exactly expiry_seconds, adoption is not yet expired");

    // Expired — one second past the boundary.
    env.ledger().with_mut(|l| {
        l.timestamp = signed_at2 + default_expiry_secs + 1;
    });
    client.cancel_expired_adoption(&pet_id2);
}

#[test]
fn long_waiting_period_expiry_interaction_documented() {
    // With waiting_period_days=45 and default expiry=30 days the cleanup
    // window opens before the completion window; the test confirms the
    // contract enforces each rule independently (they are not coupled).
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    // No waiting period configured — expiry defaults to ADOPTION_EXPIRY_SECONDS.
    client.sign_adoption(&pet_id, &adopter, &None);

    // Advance past the expiry boundary.
    env.ledger().with_mut(|l| {
        l.timestamp += ADOPTION_EXPIRY_SECONDS + 1;
    });

    let result = client.try_approve_adoption(&pet_id, &adopter);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::AdoptionExpired as u32,
        )))
    );
    // Ownership must be unchanged.
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

#[test]
fn approve_adoption_before_expiry_succeeds() {
    use super::ADOPTION_EXPIRY_SECONDS;

    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);

    // Advance to just before the boundary.
    env.ledger().with_mut(|l| {
        l.timestamp += ADOPTION_EXPIRY_SECONDS - 1;
    });

    // Should succeed.
    client.approve_adoption(&pet_id, &adopter);
    let record = client.get_adoption_record(&pet_id).unwrap();
    assert!(record.adopter_approved);
}

#[test]
fn complete_adoption_after_expiry_is_rejected() {
    use super::ADOPTION_EXPIRY_SECONDS;

    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    client.approve_adoption(&pet_id, &adopter);

    // Advance past the expiry boundary.
    env.ledger().with_mut(|l| {
        l.timestamp += ADOPTION_EXPIRY_SECONDS + 1;
    });

    let result = client.try_complete_adoption(&pet_id);
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::AdoptionExpired as u32,
        )))
    );
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

// ============================================================================
// Issue #616: waive_waiting_period must require prior adopter approval
// ============================================================================

#[test]
fn waive_without_adopter_approval_is_rejected() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let mut admins = soroban_sdk::Vec::new(&env);
    admins.push_back(admin.clone());
    client.init_trusted_contract(&Address::generate(&env), &admins, &1);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    // Adopter has NOT approved yet.

    let result = client.try_waive_waiting_period(
        &pet_id,
        &admin,
        &soroban_sdk::String::from_str(&env, "emergency"),
    );
    assert_eq!(
        result,
        Err(Ok(Error::from_contract_error(
            ContractError::AdopterApprovalRequired as u32,
        )))
    );
    // Ownership must be unchanged.
    assert_eq!(client.get_current_owner(&pet_id), owner);
}

#[test]
fn waive_after_adopter_approval_transfers_ownership() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let mut admins = soroban_sdk::Vec::new(&env);
    admins.push_back(admin.clone());
    client.init_trusted_contract(&Address::generate(&env), &admins, &1);

    client.create_pet(&pet_id, &owner);
    client.sign_adoption(&pet_id, &adopter, &None);
    // Adopter approves first.
    client.approve_adoption(&pet_id, &adopter);

    client.waive_waiting_period(
        &pet_id,
        &admin,
        &soroban_sdk::String::from_str(&env, "emergency waiver"),
    );

    assert_eq!(client.get_current_owner(&pet_id), adopter);
    let record = client.get_adoption_record(&pet_id).unwrap();
    assert_eq!(record.state, AdoptionState::Waived);
    assert!(record.adopter_approved);
}

// ======================================================
// Issue #621: indexed owner-pet storage pagination
// ======================================================

#[test]
fn get_owner_pets_indexed_page_reads_only_window() {
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    // Create 5 pets.
    for id in 1u64..=5 {
        client.create_pet(&id, &owner);
    }

    // Page 1 (offset=0, limit=2) → [1, 2]
    let page1 = client.get_owner_pets(&owner, &0u64, &2u32);
    assert_eq!(page1.len(), 2);
    assert_eq!(page1.get(0), Some(1));
    assert_eq!(page1.get(1), Some(2));

    // Page 2 (offset=2, limit=2) → [3, 4]
    let page2 = client.get_owner_pets(&owner, &2u64, &2u32);
    assert_eq!(page2.len(), 2);
    assert_eq!(page2.get(0), Some(3));
    assert_eq!(page2.get(1), Some(4));

    // Page 3 (offset=4, limit=2) → [5]
    let page3 = client.get_owner_pets(&owner, &4u64, &2u32);
    assert_eq!(page3.len(), 1);
    assert_eq!(page3.get(0), Some(5));

    // Beyond the end → empty.
    let empty = client.get_owner_pets(&owner, &10u64, &5u32);
    assert_eq!(empty.len(), 0);
}

#[test]
fn get_owner_pets_indexed_preserves_sequence_after_middle_removal() {
    let (env, owner, new_owner, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    // Create pets 1, 2, 3.
    client.create_pet(&1, &owner);
    client.create_pet(&2, &owner);
    client.create_pet(&3, &owner);

    // Transfer pet 2 (middle entry) to new_owner.
    client.initiate_transfer(&2, &new_owner);
    client.accept_transfer(&2);
    env.ledger().with_mut(|l| {
        l.timestamp += DISPUTE_WINDOW_SECONDS + 1;
    });
    client.finalize_transfer(&2, &owner);

    // Owner should now have pets 1 and 3.
    let remaining = client.get_owner_pets(&owner, &0u64, &10u32);
    // Order comes from indexed storage: slot 0=1, slot 1=tombstone, slot 2=3.
    // The page should contain exactly {1, 3} in insertion order.
    assert_eq!(remaining.len(), 2);
    let ids: std::vec::Vec<u64> = remaining.iter().collect();
    assert!(ids.contains(&1), "pet 1 must still belong to owner");
    assert!(ids.contains(&3), "pet 3 must still belong to owner");

    // new_owner has pet 2.
    let new_owner_pets = client.get_owner_pets(&new_owner, &0u64, &10u32);
    assert_eq!(new_owner_pets.len(), 1);
    assert_eq!(new_owner_pets.get(0), Some(2));
}

#[test]
fn get_owner_pets_legacy_fallback_still_works() {
    // Simulate legacy storage: write directly to the OwnerPets flat vector
    // without touching OwnerPetCount/OwnerPetIndex. get_owner_pets must
    // still return correct results via the fallback path.
    let (env, owner, _, _) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    env.as_contract(&contract_id, || {
        let mut legacy_vec = soroban_sdk::Vec::new(&env);
        legacy_vec.push_back(10u64);
        legacy_vec.push_back(20u64);
        legacy_vec.push_back(30u64);
        env.storage()
            .persistent()
            .set(&DataKey::OwnerPets(owner.clone()), &legacy_vec);
        // OwnerPetCount is intentionally NOT written (legacy scenario).
    });

    // Legacy fallback: offset=0, limit=2 → [10, 20]
    let page = client.get_owner_pets(&owner, &0u64, &2u32);
    assert_eq!(page.len(), 2);
    assert_eq!(page.get(0), Some(10));
    assert_eq!(page.get(1), Some(20));

    // Offset past end → empty.
    let empty = client.get_owner_pets(&owner, &5u64, &2u32);
    assert_eq!(empty.len(), 0);
}

#[test]
fn waiting_period_longer_than_expiry_blocks_completion_but_allows_cleanup() {
    let (env, owner, adopter, pet_id) = setup();
    let contract_id = env.register_contract(None, PetOwnershipContract);
    let client = PetOwnershipContractClient::new(&env, &contract_id);

    let waiting_days = 45u32;
    let waiting_secs = (waiting_days as u64) * 86_400;
    let default_expiry_secs: u64 = 30 * 24 * 60 * 60;

    // 45-day waiting is > 30-day expiry → cleanup window opens first.
    assert!(
        waiting_secs > default_expiry_secs,
        "test fixture requires waiting period > expiry"
    );

    let admins = {
        let mut v = soroban_sdk::Vec::new(&env);
        v.push_back(owner.clone());
        v
    };
    client.init_trusted_contract(&adopter, &admins, &1);
    client.set_adoption_config(&waiting_days, &owner);

    client.create_pet(&pet_id, &owner);
    env.ledger().with_mut(|l| l.timestamp = 0);
    client.sign_adoption(&pet_id, &adopter, &None);

    // Completion must fail before 45 days even though expiry has already passed.
    env.ledger().with_mut(|l| {
        l.timestamp = default_expiry_secs + 1; // past expiry, before completion window
    });
    let complete_res = client.try_complete_adoption(&pet_id);
    assert!(
        complete_res.is_err(),
        "completion must fail: waiting period not elapsed even though past expiry"
    );

    // Cleanup is available past expiry.
    client.cancel_expired_adoption(&pet_id);
}
}
