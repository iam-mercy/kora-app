# VetRegistryContract API

`VetRegistryContract` manages veterinarian registration and verification status. It stores vet records by wallet address, prevents duplicate license numbers, and lets an admin verify or revoke a vet.

## Purpose

- Register a vet profile against a wallet address.
- Enforce unique vet addresses and unique license numbers.
- Let a designated admin verify or revoke vets.
- Provide read helpers for vet lookup and verification checks.

## Data Types

### `Vet`

```rust
pub struct Vet {
    pub address: Address,
    pub name: String,
    pub license_number: String,
    pub specialization: String,
    pub verified: bool,
}
```

### `VetStatus`

```rust
pub enum VetStatus {
    Registered,
    Verified,
    Revoked,
}
```

`VetStatus` is defined in the contract source but the current public API uses the `Vet.verified` boolean rather than returning this enum.

## Admin Setup

`init(env: Env, admin: Address)` must be called exactly once after deployment.

Recommended setup flow:

1. Deploy the contract.
2. Immediately call `init` with the wallet address that should control vet verification.
3. Use that same admin address for all future `verify_vet` and `revoke_vet_license` calls.

Important implementation detail:

- `init` only checks whether `DataKey::Admin` is already set.
- `init` does not call `require_auth()` on the provided admin address.
- Because of that, initialization should happen immediately after deployment to avoid an unintended party setting the admin first.

## Input Length Limits

The contract enforces these maximum lengths during `register_vet`:

| Field | Max Length |
|---|---|
| `name` | 100 characters |
| `license_number` | 50 characters |
| `specialization` | 100 characters |

Current behavior:

- Inputs longer than these limits fail with `ContractError::InputTooLong`.
- The contract does not currently reject empty strings for these fields; it only enforces the maximum length.

## Public Functions

### `init(env: Env, admin: Address)`

Stores the contract admin address.

- Auth: none
- Can only be called once
- Fails with:
  - `AlreadyInitialized` if the admin was already set

### `register_vet(env: Env, vet_address: Address, name: String, license_number: String, specialization: String)`

Registers a new vet record.

- Auth: `vet_address.require_auth()`
- Validation:
  - `name.len() <= 100`
  - `license_number.len() <= 50`
  - `specialization.len() <= 100`
  - address must not already be registered
  - license number must not already be in use
- Effects:
  - stores the full `Vet` under `VetByAddress`
  - stores the reverse lookup under `VetByLicense`
  - initializes `verified` to `false`
- Emits:
  - `reg_vet`

### `verify_vet(env: Env, vet_address: Address)`

Marks a registered vet as verified.

- Auth: stored admin address via `require_admin`
- Fails with:
  - `Unauthorized` if the admin has not been initialized or the admin auth is missing
  - `VetNotFound` if the target address is not registered
- Emits:
  - `ver_vet`

### `revoke_vet_license(env: Env, vet_address: Address)`

Marks a registered vet as not verified.

- Auth: stored admin address via `require_admin`
- Fails with:
  - `Unauthorized` if the admin has not been initialized or the admin auth is missing
  - `VetNotFound` if the target address is not registered
- Emits:
  - `rev_vet`

### `get_vet(env: Env, vet_address: Address) -> Vet`

Returns the stored vet record for an address.

- Fails with:
  - `VetNotFound` if the address is not registered

### `is_verified_vet(env: Env, vet_address: Address) -> bool`

Returns the current `verified` flag for a registered vet.

- Fails with:
  - `VetNotFound` if the address is not registered

### `get_vet_by_license(env: Env, license_number: String) -> Option<Vet>`

Looks up the vet record currently associated with `license_number` via `DataKey::VetByLicense`.

- **No match**: returns `None` if no active registration holds `license_number`.
- **Before revocation**: returns `Some(Vet)` for the registered vet (whether `verified` is `false` or `true`).
- **After revocation**: `revoke_vet_license` removes `DataKey::VetByLicense`, so `get_vet_by_license` returns `None` and the license number is freed for re-registration. The predecessor's `Vet` record remains stored under `DataKey::VetByAddress` with `verified: false`.
- **After reassignment**: once another address (or the same address) registers with the freed `license_number` via `register_vet`, `get_vet_by_license` returns `Some(Vet)` for the newly registered vet (initialized with `verified: false`).

### `list_vets(env: Env, offset: u64, limit: u32) -> Vec<Vet>`

Returns a paginated slice of registered vets in registration order.

- **Registration-order semantics**: `register_vet` assigns each new registration a 1-based `DataKey::VetIndex` and increments `DataKey::VetCount`. `list_vets` reads indices `offset + 1` through `(offset + clamped_limit).min(VetCount)`.
- **`offset`**: 0-based number of vets to skip.
- **`limit`**: maximum number of vets to return, clamped to `MAX_PAGINATION_LIMIT` (`1000`).
- **Empty results**: returns an empty `Vec<Vet>` when `VetCount == 0`, `limit == 0`, or `offset >= VetCount`.
- **Status in rows**: each `Vet` row exposes its verification state via `verified: bool` (`false` upon registration or after `revoke_vet_license`, and `true` after `verify_vet`). Revoked vets remain in their original registration position with `verified: false`.

## Events

### `reg_vet`

- Topic: `(symbol_short!("reg_vet"),)`
- Payload: `vet_address`
- Emitted by: `register_vet`

### `ver_vet`

- Topic: `(symbol_short!("ver_vet"),)`
- Payload: `vet_address`
- Emitted by: `verify_vet`

### `rev_vet`

- Topic: `(symbol_short!("rev_vet"),)`
- Payload: `vet_address`
- Emitted by: `revoke_vet_license`

## Error Codes

| Code | Error | Meaning |
|---|---|---|
| 0 | `AlreadyInitialized` | `init` was called after the admin was already set. |
| 1 | `Unauthorized` | Admin authorization is missing or the registry is not initialized. |
| 2 | `VetAlreadyRegistered` | The vet wallet address is already registered. |
| 3 | `VetNotFound` | No vet exists for the provided address. |
| 4 | `LicenseAlreadyUsed` | Another vet already registered the same license number. |
| 5 | `VetNotVerified` | Defined in the contract, but not currently raised by the public API. |
| 6 | `InputTooLong` | One of the input strings exceeded its configured maximum length. |

## Rust Usage Examples

### Initialize the registry and register a vet

```rust
use soroban_sdk::{testutils::Address as _, Address, Env, String};
use crate::vet_registry::{VetRegistryContract, VetRegistryContractClient};

let env = Env::default();
env.mock_all_auths();

let contract_id = env.register_contract(None, VetRegistryContract);
let client = VetRegistryContractClient::new(&env, &contract_id);

let admin = Address::generate(&env);
let vet = Address::generate(&env);

client.init(&admin);
client.register_vet(
    &vet,
    &String::from_str(&env, "Dr. Ada"),
    &String::from_str(&env, "LIC-2026-001"),
    &String::from_str(&env, "Small Animal Surgery"),
);

assert!(!client.is_verified_vet(&vet));
```

### Verify and revoke a vet

```rust
client.verify_vet(&vet);
assert!(client.is_verified_vet(&vet));

client.revoke_vet_license(&vet);
assert!(!client.is_verified_vet(&vet));
```

### Paginate the veterinarian directory

```rust
let vet_1 = Address::generate(&env);
let vet_2 = Address::generate(&env);
let vet_3 = Address::generate(&env);

client.register_vet(
    &vet_1,
    &String::from_str(&env, "Dr. One"),
    &String::from_str(&env, "LIC-2026-001"),
    &String::from_str(&env, "General"),
);
client.register_vet(
    &vet_2,
    &String::from_str(&env, "Dr. Two"),
    &String::from_str(&env, "LIC-2026-002"),
    &String::from_str(&env, "Surgery"),
);
client.register_vet(
    &vet_3,
    &String::from_str(&env, "Dr. Three"),
    &String::from_str(&env, "LIC-2026-003"),
    &String::from_str(&env, "Dermatology"),
);

client.verify_vet(&vet_2);

// Page 1 (offset 0, limit 2): returns Dr. One (unverified) and Dr. Two (verified)
let page_1 = client.list_vets(&0, &2);
assert_eq!(page_1.len(), 2);
assert_eq!(page_1.get(0).unwrap().address, vet_1);
assert!(!page_1.get(0).unwrap().verified);
assert_eq!(page_1.get(1).unwrap().address, vet_2);
assert!(page_1.get(1).unwrap().verified);

// Page 2 (offset 2, limit 2): returns Dr. Three
let page_2 = client.list_vets(&2, &2);
assert_eq!(page_2.len(), 1);
assert_eq!(page_2.get(0).unwrap().address, vet_3);
assert!(!page_2.get(0).unwrap().verified);

// Final page (offset 3, limit 2): offset >= total count, returns empty
let page_3 = client.list_vets(&3, &2);
assert!(page_3.is_empty());
```

### Look up a license before revocation, after revocation, and after reassignment

```rust
let license = String::from_str(&env, "LIC-REISSUED-001");
let vet_a = Address::generate(&env);
let vet_b = Address::generate(&env);

// No match before any registration
assert!(client.get_vet_by_license(&license).is_none());

// Before revocation: returns the active vet record
client.register_vet(
    &vet_a,
    &String::from_str(&env, "Dr. A"),
    &license,
    &String::from_str(&env, "General"),
);
client.verify_vet(&vet_a);
let active = client.get_vet_by_license(&license).unwrap();
assert_eq!(active.address, vet_a);
assert!(active.verified);

// After revocation: license mapping is cleared
client.revoke_vet_license(&vet_a);
assert!(client.get_vet_by_license(&license).is_none());

// After reassignment: returns the new vet holding the license
client.register_vet(
    &vet_b,
    &String::from_str(&env, "Dr. B"),
    &license,
    &String::from_str(&env, "General"),
);
let reassigned = client.get_vet_by_license(&license).unwrap();
assert_eq!(reassigned.address, vet_b);
assert!(!reassigned.verified);
```
