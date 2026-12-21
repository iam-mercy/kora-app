//! Regression tests for Issue #214: a pet's recovery tag must report the
//! current legal owner after an accepted ownership transfer.
//!
//! `PetTag.owner` is snapshotted when the tag is linked, so before this fix a
//! lost pet's `get_tag` kept reporting the former owner once ownership moved.

use crate::{DataKey, Gender, KoraContract, KoraContractClient, Pet, PrivacyLevel, Species, TransferType};
use soroban_sdk::{testutils::Address as _, Address, Env, String};

/// `register_pet` persists the pet via `store_pet` (persistent storage) while
/// the transfer/tag entrypoints read `DataKey::Pet` from instance storage.
/// Copy the pet entry into instance storage so both halves observe the same
/// pet — the same seed-what-the-target-reads convention used by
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

fn setup() -> (Env, KoraContractClient<'static>, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.budget().reset_unlimited();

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
        &30u32,
        &None,
        &PrivacyLevel::Public,
    );
    mirror_pet_into_instance_storage(&env, &contract_id, pet_id);

    (env, client, owner, pet_id)
}

/// Transfer acceptance must update the linked tag's owner so `get_tag`
/// reports the current legal owner, not the former one.
#[test]
fn test_tag_owner_updates_on_transfer_acceptance() {
    let (env, client, owner, pet_id) = setup();

    let tag_id = client.link_tag_to_pet(&pet_id);
    assert_eq!(client.get_tag(&tag_id).unwrap().owner, owner);

    let new_owner = Address::generate(&env);
    client.transfer_pet_ownership(&pet_id, &new_owner, &0);
    client.accept_pet_transfer(&pet_id, &TransferType::Direct, &None);

    let tag = client.get_tag(&tag_id).unwrap();
    assert_eq!(
        tag.owner, new_owner,
        "get_tag must report the current legal owner after acceptance",
    );
}

/// A pending (not yet accepted) transfer must NOT change the tag owner — the
/// former owner stays legally responsible until the recipient accepts.
#[test]
fn test_tag_owner_unchanged_while_transfer_pending() {
    let (env, client, owner, pet_id) = setup();

    let tag_id = client.link_tag_to_pet(&pet_id);
    let new_owner = Address::generate(&env);
    client.transfer_pet_ownership(&pet_id, &new_owner, &0);

    assert_eq!(client.get_tag(&tag_id).unwrap().owner, owner);
}

/// Accepting a transfer for a pet without a linked tag must not panic.
#[test]
fn test_transfer_acceptance_without_linked_tag_succeeds() {
    let (env, client, _owner, pet_id) = setup();

    let new_owner = Address::generate(&env);
    client.transfer_pet_ownership(&pet_id, &new_owner, &0);
    client.accept_pet_transfer(&pet_id, &TransferType::Direct, &None);

    assert!(client.get_tag_by_pet(&pet_id).is_none());
}

/// Regression test for Issue #532: cancelling a pending transfer must clean up
/// old transfer state so a subsequent proposal to a different recipient
/// completes cleanly and adds exactly one ownership history entry.
#[test]
fn test_cancel_pet_transfer_cleans_state_for_later_proposal() {
    let (env, client, owner, pet_id) = setup();
    let recipient_1 = Address::generate(&env);
    let recipient_2 = Address::generate(&env);

    // Initial state
    let initial_pet = client.get_pet(&pet_id, &owner).unwrap();
    assert_eq!(initial_pet.owner, owner);
    assert_eq!(initial_pet.new_owner, owner);
    assert_eq!(client.get_custody_chain(&pet_id).len(), 0);
    assert_eq!(client.get_ownership_history(&pet_id, &owner, &0, &10).len(), 1);

    // Phase 1: Propose transfer to recipient_1
    client.transfer_pet_ownership(&pet_id, &recipient_1, &0);
    let after_propose_1 = client.get_pet(&pet_id, &owner).unwrap();
    assert_eq!(after_propose_1.owner, owner);
    assert_eq!(after_propose_1.new_owner, recipient_1);
    assert_eq!(client.get_custody_chain(&pet_id).len(), 0);
    assert_eq!(client.get_ownership_history(&pet_id, &owner, &0, &10).len(), 1);

    // Phase 2: Cancel pending transfer
    client.cancel_pet_transfer(&pet_id);
    let after_cancel = client.get_pet(&pet_id, &owner).unwrap();
    assert_eq!(after_cancel.owner, owner);
    assert_eq!(after_cancel.new_owner, owner);
    assert_eq!(client.get_custody_chain(&pet_id).len(), 0);
    assert_eq!(client.get_ownership_history(&pet_id, &owner, &0, &10).len(), 1);
    assert!(client
        .try_accept_pet_transfer(&pet_id, &TransferType::Direct, &None)
        .is_err());

    // Phase 3: Propose transfer to recipient_2
    client.transfer_pet_ownership(&pet_id, &recipient_2, &1);
    let after_propose_2 = client.get_pet(&pet_id, &owner).unwrap();
    assert_eq!(after_propose_2.owner, owner);
    assert_eq!(after_propose_2.new_owner, recipient_2);
    assert_eq!(client.get_custody_chain(&pet_id).len(), 0);
    assert_eq!(client.get_ownership_history(&pet_id, &owner, &0, &10).len(), 1);

    // Phase 4: Accept transfer as recipient_2
    client.accept_pet_transfer(&pet_id, &TransferType::Direct, &None);
    let after_accept = client.get_pet(&pet_id, &recipient_2).unwrap();
    assert_eq!(after_accept.owner, recipient_2);
    assert_eq!(after_accept.new_owner, recipient_2);

    let custody = client.get_custody_chain(&pet_id);
    assert_eq!(custody.len(), 1);
    let custody_entry = custody.get(0).unwrap();
    assert_eq!(custody_entry.from, owner);
    assert_eq!(custody_entry.to, recipient_2);

    let history = client.get_ownership_history(&pet_id, &recipient_2, &0, &10);
    assert_eq!(history.len(), 2);
}
