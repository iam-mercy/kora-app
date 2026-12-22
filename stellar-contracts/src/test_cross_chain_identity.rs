#[cfg(test)]
mod test_cross_chain_identity {
    use crate::*;
    use soroban_sdk::{testutils::Address as _, Address, Env, String};

    fn setup() -> (Env, KoraContractClient<'static>, u64, Address) {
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
            &String::from_str(&env, "Labrador"),
            &String::from_str(&env, "Black"),
            &20u32,
            &None,
            &PrivacyLevel::Public,
        );

        (env, client, pet_id, owner)
    }

    #[test]
    fn test_cross_chain_registration_and_resolution() {
        let (env, client, pet_id, owner) = setup();

        let chain_id = String::from_str(&env, "ethereum");
        let external_id = String::from_str(&env, "0xabc123");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &external_id,
        ));

        let resolved = client
            .resolve_cross_chain(&chain_id, &external_id)
            .expect("cross-chain lookup should resolve");
        assert_eq!(resolved, pet_id);
    }

    #[test]
    fn test_cross_chain_resolution_isolated_between_chain_names() {
        let (env, client, pet_id, owner) = setup();
        let other_owner = Address::generate(&env);
        let other_pet = client.register_pet(
            &other_owner,
            &String::from_str(&env, "Milo"),
            &String::from_str(&env, "2021-02-02"),
            &Gender::Male,
            &Species::Cat,
            &String::from_str(&env, "Tabby"),
            &String::from_str(&env, "Gray"),
            &12u32,
            &None,
            &PrivacyLevel::Public,
        );

        let chain_a = String::from_str(&env, "ethereum");
        let chain_b = String::from_str(&env, "polygon");
        let external_id = String::from_str(&env, "0xabc123");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_a,
            &external_id,
        ));
        assert!(client.register_cross_chain_id(
            &other_pet,
            &other_owner,
            &chain_b,
            &external_id,
        ));

        let resolved_a = client
            .resolve_cross_chain(&chain_a, &external_id)
            .expect("ethereum lookup should resolve");
        assert_eq!(resolved_a, pet_id);

        let resolved_b = client
            .resolve_cross_chain(&chain_b, &external_id)
            .expect("polygon lookup should resolve");
        assert_eq!(resolved_b, other_pet);

        let unknown_chain = String::from_str(&env, "solana");
        assert_eq!(client.resolve_cross_chain(&unknown_chain, &external_id), None);
    }

    #[test]
    #[should_panic]
    fn test_cross_chain_duplicate_registration_rejected() {
        let (env, client, pet_id, owner) = setup();
        let chain_id = String::from_str(&env, "ethereum");
        let external_id = String::from_str(&env, "0xabc123");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &external_id,
        ));
        let _ = client.register_cross_chain_id(&pet_id, &owner, &chain_id, &external_id);
    }

    #[test]
    #[should_panic]
    fn test_cross_chain_non_owner_registration_rejected() {
        let (env, client, pet_id, owner) = setup();
        let attacker = Address::generate(&env);
        let chain_id = String::from_str(&env, "ethereum");
        let external_id = String::from_str(&env, "0xdeadbeef");

        let _ = owner;
        let _ = client.register_cross_chain_id(
            &pet_id,
            &attacker,
            &chain_id,
            &external_id,
        );
    }

    #[test]
    #[should_panic]
    fn test_cross_chain_duplicate_external_id_on_same_chain_rejected() {
        let (env, client, pet_id, owner) = setup();
        let other_owner = Address::generate(&env);
        let other_pet = client.register_pet(
            &other_owner,
            &String::from_str(&env, "Milo"),
            &String::from_str(&env, "2021-02-02"),
            &Gender::Male,
            &Species::Cat,
            &String::from_str(&env, "Tabby"),
            &String::from_str(&env, "Gray"),
            &12u32,
            &None,
            &PrivacyLevel::Public,
        );

        let chain_id = String::from_str(&env, "ethereum");
        let external_id = String::from_str(&env, "0xabc123");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &external_id,
        ));
        let _ = client.register_cross_chain_id(
            &other_pet,
            &other_owner,
            &chain_id,
            &external_id,
        );
    }

    /// Issue #608: registering a new address for the same (pet, chain) pair
    /// replaces the identity — the new address resolves to the pet, the
    /// replaced address is retired and resolves to `None`, and mappings for the
    /// pet's other chains are untouched.
    #[test]
    fn test_replacement_retires_previous_reverse_mapping() {
        let (env, client, pet_id, owner) = setup();

        let chain_id = String::from_str(&env, "ethereum");
        let other_chain = String::from_str(&env, "polygon");
        let old_address = String::from_str(&env, "0xabc123");
        let new_address = String::from_str(&env, "0xdef456");
        let other_chain_address = String::from_str(&env, "0xpoly789");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &old_address,
        ));
        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &other_chain,
            &other_chain_address,
        ));

        // Replace the ethereum identity for the same pet.
        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &new_address,
        ));

        // New address resolves to the pet.
        let resolved_new = client
            .resolve_cross_chain(&chain_id, &new_address)
            .expect("new address should resolve to the pet");
        assert_eq!(resolved_new, pet_id);

        // Replaced address is retired and no longer resolves.
        assert_eq!(client.resolve_cross_chain(&chain_id, &old_address), None);

        // Mapping on another chain is unaffected by the replacement.
        let resolved_other = client
            .resolve_cross_chain(&other_chain, &other_chain_address)
            .expect("other-chain mapping should still resolve");
        assert_eq!(resolved_other, pet_id);
    }

    /// Issue #608: replacement preserves the uniqueness rule for the newly
    /// registered address — a pet cannot replace its identity with an address
    /// that is already registered for another pet on the same chain.
    #[test]
    #[should_panic]
    fn test_replacement_rejects_address_already_in_use() {
        let (env, client, pet_id, owner) = setup();
        let other_owner = Address::generate(&env);
        let other_pet = client.register_pet(
            &other_owner,
            &String::from_str(&env, "Milo"),
            &String::from_str(&env, "2021-02-02"),
            &Gender::Male,
            &Species::Cat,
            &String::from_str(&env, "Tabby"),
            &String::from_str(&env, "Gray"),
            &12u32,
            &None,
            &PrivacyLevel::Public,
        );

        let chain_id = String::from_str(&env, "ethereum");
        let address_a = String::from_str(&env, "0xaaa111");
        let address_b = String::from_str(&env, "0xbbb222");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &address_a,
        ));
        assert!(client.register_cross_chain_id(
            &other_pet,
            &other_owner,
            &chain_id,
            &address_b,
        ));

        // pet tries to replace its identity with the other pet's address.
        let _ = client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &address_b,
        );
    }

    /// Issue #609: the forward mapping is exposed through the read-only
    /// `get_cross_chain_address` getter, and it agrees with the reverse
    /// mapping written by `resolve_cross_chain` for every registered chain.
    #[test]
    fn test_forward_resolution_matches_reverse_for_two_chains() {
        let (env, client, pet_id, owner) = setup();

        let chain_a = String::from_str(&env, "ethereum");
        let chain_b = String::from_str(&env, "polygon");
        let address_a = String::from_str(&env, "0xabc123");
        let address_b = String::from_str(&env, "0xpoly789");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_a,
            &address_a,
        ));
        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_b,
            &address_b,
        ));

        // Forward direction: pet + chain resolves to the registered address.
        let forward_a = client
            .get_cross_chain_address(&pet_id, &chain_a)
            .expect("forward lookup on ethereum should resolve");
        assert_eq!(forward_a, address_a);

        let forward_b = client
            .get_cross_chain_address(&pet_id, &chain_b)
            .expect("forward lookup on polygon should resolve");
        assert_eq!(forward_b, address_b);

        // Reverse direction resolves back to the same pet for both chains.
        let reverse_a = client
            .resolve_cross_chain(&chain_a, &forward_a)
            .expect("reverse lookup on ethereum should resolve");
        assert_eq!(reverse_a, pet_id);
        let reverse_b = client
            .resolve_cross_chain(&chain_b, &forward_b)
            .expect("reverse lookup on polygon should resolve");
        assert_eq!(reverse_b, pet_id);

        // Cross-checking the two chains yields nothing: each chain's mapping
        // is independent.
        assert_eq!(client.get_cross_chain_address(&pet_id, &chain_a), forward_a);
        assert_ne!(client.get_cross_chain_address(&pet_id, &chain_b), forward_a);
    }

    /// Issue #609: an absent forward mapping is reported explicitly as `None`
    /// — for an unknown chain, an unregistered pet, and a chain name whose
    /// casing does not byte-for-byte match the registered name.
    #[test]
    fn test_forward_resolution_absent_for_unknown_chain_and_pet() {
        let (env, client, pet_id, owner) = setup();

        let chain_id = String::from_str(&env, "ethereum");
        let external_id = String::from_str(&env, "0xabc123");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &external_id,
        ));

        // Unknown chain for this pet.
        let unknown_chain = String::from_str(&env, "solana");
        assert_eq!(client.get_cross_chain_address(&pet_id, &unknown_chain), None);

        // Unknown pet: no forward mapping exists at all.
        assert_eq!(client.get_cross_chain_address(&99999u64, &chain_id), None);

        // Case-sensitive matching: a differently-cased chain name does not
        // match the stored key.
        let differently_cased = String::from_str(&env, "Ethereum");
        assert_eq!(client.get_cross_chain_address(&pet_id, &differently_cased), None);
    }

    /// Issue #609 + #608: replacing an identity updates the forward mapping,
    /// so the getter always returns the current external address.
    #[test]
    fn test_forward_resolution_follows_replacement() {
        let (env, client, pet_id, owner) = setup();

        let chain_id = String::from_str(&env, "ethereum");
        let old_address = String::from_str(&env, "0xabc123");
        let new_address = String::from_str(&env, "0xdef456");

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &old_address,
        ));
        assert_eq!(
            client.get_cross_chain_address(&pet_id, &chain_id),
            Some(old_address)
        );

        assert!(client.register_cross_chain_id(
            &pet_id,
            &owner,
            &chain_id,
            &new_address,
        ));
        assert_eq!(
            client.get_cross_chain_address(&pet_id, &chain_id),
            Some(new_address)
        );
    }
}
