#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, panic_with_error, symbol_short, Address,
    Env, String, Symbol, Vec,
};

/// Expiry policy: a pending transfer that has not been accepted within
/// this many seconds (~7 days at 5-second ledger close time) may be
/// reclaimed by the original owner via [`PetOwnershipContract::reclaim_transfer`].
/// The constant is expressed in ledger timestamp units (seconds since Unix epoch)
/// so it is independent of ledger sequence numbers.
pub const TRANSFER_EXPIRY_SECONDS: u64 = 7 * 24 * 60 * 60; // 604 800 s

/// Default lifetime of a `PendingAdoption` before anyone may cancel it: 30 days.
pub const ADOPTION_EXPIRY_SECONDS: u64 = 30 * 24 * 60 * 60; // 2 592 000 s
/// Maximum number of `CustodyEntry` items retained per pet.
///
/// The custody chain is stored as a single persistent entry, so an unbounded
/// `Vec` would eventually exceed the XDR serialisation limit and make every
/// further transfer panic. Once the cap is reached the oldest entries are
/// dropped so transfers keep working.
pub const MAX_CUSTODY_CHAIN_LENGTH: u32 = 256;

/// Dispute window: after both parties sign, either party has 48 hours to raise
/// a dispute before [`finalize_transfer`] may be called.
pub const DISPUTE_WINDOW_SECONDS: u64 = 48 * 60 * 60; // 172 800 s

pub mod escrow;
#[cfg(test)]
mod test;
mod vet_registry;

/// ======================================================
/// CONTRACT
/// ======================================================

#[contract]
pub struct PetOwnershipContract;

/// ======================================================
/// DATA TYPES
/// ======================================================

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pet {
    pub pet_id: u64,
    pub current_owner: Address,
}

/// A transfer that has been accepted by both parties and is now in the
/// 48-hour dispute window before ownership is finalised.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EscrowedTransfer {
    pub pet_id: u64,
    pub from: Address,
    pub to: Address,
    pub escrowed_at: u64,
    pub disputed: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingTransfer {
    pub pet_id: u64,
    pub from: Address,
    pub to: Address,
    pub initiated_at: u64,
    pub timeout_secs: u64,
}

/// Default per-transfer cancellation timeout when none is specified to
/// `initiate_transfer`: 7 days. Distinct from [`TRANSFER_EXPIRY_SECONDS`],
/// which backs the older owner-only [`PetOwnershipContract::reclaim_transfer`].
pub const DEFAULT_TRANSFER_TIMEOUT_SECONDS: u64 = 7 * 24 * 60 * 60; // 604 800 s
pub const MAX_TRANSFER_TIMEOUT_DAYS: u32 = 90;

/// Maximum adoption waiting period (in days). Prevents unreasonably long
/// adoption waiting periods. (Issue #249)
pub const MAX_ADOPTION_WAITING_PERIOD_DAYS: u32 = 365;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnershipRecord {
    pub owner: Address,
    pub acquired_at: u64,
    pub relinquished_at: Option<u64>,
}

/// Transfer type for chain-of-custody entries.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransferType {
    Direct,
    Adoption,
    Multisig,
}

/// ======================================================
/// ADOPTION WAITING PERIOD (Issue #653)
/// ======================================================

/// Configuration for the adoption waiting period.
///
/// # Waiting-period vs expiry: how the two fields interact (Issue #620)
///
/// An adoption flows through two distinct time windows anchored at `signed_at`
/// (the ledger timestamp when `sign_adoption` was called):
///
/// ```text
/// signed_at
///    │
///    ├──────────────────── waiting_period_days ──────────────────────► earliest completion
///    │                                                                   (complete_adoption)
///    │
///    └──────────────────── expiry_seconds ───────────────────────────► earliest cleanup
///                                                                       (cancel_expired_adoption)
/// ```
///
/// **`waiting_period_days`** – minimum time (in whole days, converted to
/// seconds as `waiting_period_days * 86 400`) the adopter must wait before
/// calling `complete_adoption`. A value of `0` means the adoption can be
/// completed immediately.
///
/// **`expiry_seconds`** – how long a *pending* adoption may remain
/// unfinished before anyone can call `cancel_expired_adoption` to clean it
/// up. A value of `0` means the default [`ADOPTION_EXPIRY_SECONDS`] (30 days)
/// applies. If this field is non-zero it overrides the default.
///
/// **Important interaction:** when `waiting_period_days` is large the two
/// windows may overlap or even swap order. The contract does NOT enforce that
/// `expiry_seconds > waiting_period_days * 86400`; it is the operator's
/// responsibility to configure a sensible pair.
///
/// ## Worked example
///
/// Default config: `waiting_period_days = 7`, `expiry_seconds = 0` (→ 30 days).
/// ```
/// signed_at = 0
///
/// earliest completion : 0 + 7 * 86 400 =   604 800 s  (~7 days)
/// earliest cleanup    : 0 + 2 592 000   = 2 592 000 s  (~30 days)
/// ```
/// Both operations are available within the 30-day window.
///
/// Long waiting-period config: `waiting_period_days = 45`, `expiry_seconds = 0`.
/// ```
/// earliest completion : 0 + 45 * 86 400 = 3 888 000 s  (~45 days)
/// earliest cleanup    : 0 + 2 592 000    = 2 592 000 s  (~30 days)
/// ```
/// Here the cleanup window opens *before* the completion window. An incomplete
/// adoption could be cancelled before the adopter has a chance to finalise it.
/// Operators running long waiting periods should set `expiry_seconds` to a
/// value strictly greater than `waiting_period_days * 86 400`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdoptionConfig {
    pub waiting_period_days: u32,
    /// Seconds after `signed_at` at which a pending adoption may be cancelled
    /// by anyone. `0` means the default [`ADOPTION_EXPIRY_SECONDS`] applies.
    pub expiry_seconds: u64,
}

/// An adoption that has been signed but is still in the waiting period.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingAdoption {
    pub pet_id: u64,
    pub from: Address,
    pub to: Address,
    pub organization: Option<Address>,
    pub signed_at: u64,
    pub owner_approved: bool,
    pub adopter_approved: bool,
    pub organization_approved: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AdoptionState {
    Signed,
    Completed,
    Waived,
    Rejected,
    Expired,
}

/// A record tracking the full lifecycle of an adoption.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdoptionRecord {
    pub pet_id: u64,
    pub from: Address,
    pub to: Address,
    pub organization: Option<Address>,
    pub signed_at: u64,
    pub completed_at: Option<u64>,
    pub state: AdoptionState,
    pub owner_approved: bool,
    pub adopter_approved: bool,
    pub organization_approved: bool,
    pub waiver_reason: Option<String>, // set when waived by admin
    pub waived_by: Option<Address>,
    pub rejected_by: Option<Address>,
    pub rejection_reason: Option<String>,
}

/// A single chain-of-custody entry appended on every ownership change.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustodyEntry {
    pub from: Address,
    pub to: Address,
    pub timestamp: u64,
    pub transfer_type: TransferType,
    /// Physical condition of the animal at the time of transfer (e.g. "healthy",
    /// "injured – treated", "malnourished"). `None` when not recorded.
    pub condition_notes: Option<String>,
}

/// Maximum number of entries retained in ownership history per pet.
/// When the limit is exceeded, the oldest entries are trimmed on save.
pub const MAX_OWNERSHIP_HISTORY_LEN: u32 = 512;

/// Maximum length for a rejection reason string.
pub const MAX_REJECTION_REASON_LEN: u32 = 256;

/// Maximum length for a waiver reason string (Issue #245).
pub const MAX_WAIVER_REASON_LEN: u32 = 256;

/// Maximum limit for list pagination (Issue #242).
pub const MAX_PAGINATION_LIMIT: u32 = 1000;

fn validate_len(env: &Env, s: &String, max: u32) {
    if s.len() > max {
        panic_with_error!(env, ContractError::InputStringTooLong);
    }
}

/// ======================================================
/// STORAGE KEYS
/// ======================================================

/// Key payload for [`DataKey::TrustedUpdateApproval`]. Soroban contract
/// enums do not support named variant fields, so the ordering is fixed by
/// this named struct instead: `proposal` is the proposed new trusted
/// contract address, `approver` is the admin granting approval, and `round`
/// is the generation counter incremented after every successful update (Issue #617).
/// A vote cast in round N can never carry forward into round N+1, which prevents
/// partial approvals from a previous proposal from counting toward a later one.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustedUpdateApprovalKey {
    pub proposal: Address,
    pub approver: Address,
    /// Monotonically increasing generation counter. Starts at 0 and is
    /// incremented on every successful `update_trusted_contract` call so
    /// that approvals are automatically invalidated across rounds.
    pub round: u32,
}

#[contracttype]
enum DataKey {
    Pet(u64),
    PendingTransfer(u64),
    EscrowedTransfer(u64),
    OwnershipCount(u64),
    OwnershipEntry((u64, u64)),
    // Legacy flat vector — kept for reads during migration (Issue #621).
    OwnerPets(Address),
    // Indexed per-owner pet storage (Issue #621): slot index → pet_id.
    // OwnerPetCount holds the next-slot counter (high-water mark, never
    // decremented). OwnerPetIndex maps a (owner, slot) pair to a pet_id;
    // slots whose pet has been removed hold None.
    OwnerPetCount(Address),
    OwnerPetIndex((Address, u64)),
    CustodyChain(u64),
    // Trusted contract / multisig keys
    TrustedContract,
    TrustedAdmins,
    TrustedThreshold,
    // Per-admin approval for updating the trusted contract address.
    TrustedUpdateApproval(TrustedUpdateApprovalKey),
    // Monotonic round counter for trusted-contract update proposals (Issue #617).
    TrustedUpdateRound,
    // Adoption waiting period (Issue #653)
    AdoptionConfig,                     // global -> AdoptionConfig
    PendingAdoption(u64),               // pet_id -> PendingAdoption
    AdoptionRecord(u64),                // pet_id -> AdoptionRecord
    AdoptionWaitingPeriod(u64), // pet_id -> waiting_period_days (per-pet override, optional)
    SpeciesAdoptionConfig(String), // species -> waiting_period_days
    JurisdictionAdoptionConfig(String), // jurisdiction -> AdoptionConfig
    Admin,                      // adoption contract admin set on first set_adoption_config call
    OwnerPetSet((Address, u64)), // (owner, pet_id) -> bool for O(1) membership checks
}

/// ======================================================
/// EVENTS
/// ======================================================

const EVT_TRANSFER_INITIATED: Symbol = symbol_short!("xfer_init");
const EVT_TRANSFER_CANCELLED: Symbol = symbol_short!("xfer_cncl");
const EVT_TRANSFER_ESCROWED: Symbol = symbol_short!("xfer_escr");
const EVT_TRANSFER_FINALIZED: Symbol = symbol_short!("xfer_fin");
const EVT_TRANSFER_DISPUTED: Symbol = symbol_short!("xfer_disp");
const EVT_TRUSTED_UPDATED: Symbol = symbol_short!("trust_upd");
const EVT_TRANSFER_EXPIRED: Symbol = symbol_short!("xfer_exp");
const EVT_ADOPTION_EXPIRED: Symbol = symbol_short!("adopt_exp");

/// ======================================================
/// ERRORS
/// ======================================================

#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ContractError {
    PetNotFound = 1,
    Unauthorized = 2,
    TransferAlreadyPending = 3,
    NoPendingTransfer = 4,
    InvalidRecipient = 5,
    EmptyOwnershipHistory = 6,
    MissingOwnershipRecord = 7,
    TransferNotExpired = 8,
    StaleCancellation = 9,
    EmptyBatch = 10,
    BatchOwnerMismatch = 11,
    NoEscrowedTransfer = 12,
    DisputeWindowNotElapsed = 13,
    TransferAlreadyDisputed = 14,
    AlreadyInitialized = 15,
    InvalidThreshold = 16,
    NotMultisigAdmin = 17,
    ThresholdNotMet = 18,
    UntrustedContract = 19,
    // Adoption waiting period errors (Issue #653)
    NoPendingAdoption = 20,
    WaitingPeriodNotElapsed = 21,
    AdoptionAlreadyCompleted = 22,
    AdoptionNotConfigurable = 23,
    InvalidWaitingPeriod = 24,
    AdoptionConfigNotFound = 25,
    BatchTooLarge = 26,
    InvalidBatch = 27,
    OrganizationApprovalRequired = 28,
    AdoptionRejected = 29,
    InvalidApprover = 30,
    InvalidTimeoutDays = 31,
    AdopterApprovalRequired = 32,
    InputStringTooLong = 33,
    AdoptionNotExpired = 34,
    /// Returned when an attempt is made to expire or reclaim a transfer
    /// that has an active (unresolved) dispute. (Issue #62)
    TransferDisputed = 35,
    /// Returned when a dispute is raised after the dispute window has elapsed.
    DisputeWindowElapsed = 36,
    /// Returned when an action is attempted on an adoption agreement that has
    /// already passed its expiry boundary.
    AdoptionExpired = 37,
}

/// ======================================================
/// INTERNAL HELPERS
/// ======================================================

fn get_pet(env: &Env, pet_id: u64) -> Pet {
    env.storage()
        .persistent()
        .get(&DataKey::Pet(pet_id))
        .unwrap_or_else(|| panic_with_error!(env, ContractError::PetNotFound))
}

fn save_pet(env: &Env, pet: &Pet) {
    env.storage()
        .persistent()
        .set(&DataKey::Pet(pet.pet_id), pet);
}

fn get_history(env: &Env, pet_id: u64) -> Vec<OwnershipRecord> {
    let count: u64 = env
        .storage()
        .persistent()
        .get(&DataKey::OwnershipCount(pet_id))
        .unwrap_or(0);
    let mut history = Vec::new(env);
    for seq in 1..=count {
        if let Some(record) = env
            .storage()
            .persistent()
            .get(&DataKey::OwnershipEntry((pet_id, seq)))
        {
            history.push_back(record);
        }
    }
    history
}

/// Overwrite the last existing [`OwnershipRecord`] entry for `pet_id` without
/// touching any other record. The caller is responsible for passing `seq`,
/// the 1-based sequence number of the entry to update.
fn update_last_ownership_entry(env: &Env, pet_id: u64, seq: u64, record: &OwnershipRecord) {
    env.storage()
        .persistent()
        .set(&DataKey::OwnershipEntry((pet_id, seq)), record);
}

/// Append a single new [`OwnershipRecord`] for `pet_id` and advance the stored
/// count by one. No existing records are read or rewritten.
///
/// When the history has already reached [`MAX_OWNERSHIP_HISTORY_LEN`] the
/// oldest entry is evicted (its storage slot is removed) and the new entry
/// takes the slot at the new high-water count. `OwnershipCount` is not
/// decremented in that case — it always reflects the highest sequence number
/// written, so callers can iterate `1..=count` to read the full sliding window.
fn append_new_ownership_entry(env: &Env, pet_id: u64, record: &OwnershipRecord) {
    let count: u64 = env
        .storage()
        .persistent()
        .get(&DataKey::OwnershipCount(pet_id))
        .unwrap_or(0);
    let new_seq = count + 1;

    // If the window is already full, drop the oldest entry.
    if new_seq > MAX_OWNERSHIP_HISTORY_LEN as u64 {
        let oldest_seq = new_seq - MAX_OWNERSHIP_HISTORY_LEN as u64;
        env.storage()
            .persistent()
            .remove(&DataKey::OwnershipEntry((pet_id, oldest_seq)));
    }

    env.storage()
        .persistent()
        .set(&DataKey::OwnershipEntry((pet_id, new_seq)), record);
    env.storage()
        .persistent()
        .set(&DataKey::OwnershipCount(pet_id), &new_seq);
}

fn append_custody_entry(
    env: &Env,
    pet_id: u64,
    from: Address,
    to: Address,
    transfer_type: TransferType,
    condition_notes: Option<String>,
) {
    let mut chain: Vec<CustodyEntry> = env
        .storage()
        .persistent()
        .get(&DataKey::CustodyChain(pet_id))
        .unwrap_or_else(|| Vec::new(env));
    chain.push_back(CustodyEntry {
        from,
        to,
        timestamp: env.ledger().timestamp(),
        transfer_type,
        condition_notes,
    });
    // Keep only the most recent MAX_CUSTODY_CHAIN_LENGTH entries.
    if chain.len() > MAX_CUSTODY_CHAIN_LENGTH {
        chain = chain.slice(chain.len() - MAX_CUSTODY_CHAIN_LENGTH..);
    }
    env.storage()
        .persistent()
        .set(&DataKey::CustodyChain(pet_id), &chain);
}

fn get_owner_pet_ids(env: &Env, owner: &Address) -> Vec<u64> {
    env.storage()
        .persistent()
        .get(&DataKey::OwnerPets(owner.clone()))
        .unwrap_or_else(|| Vec::new(env))
}

fn save_owner_pet_ids(env: &Env, owner: &Address, pet_ids: &Vec<u64>) {
    env.storage()
        .persistent()
        .set(&DataKey::OwnerPets(owner.clone()), pet_ids);
}

/// Returns the high-water slot count for the indexed owner list (Issue #621).
/// Each `add_pet_to_owner` call appends at `count` and increments; removals
/// write `None` to the slot but do NOT decrement the counter, so the sequence
/// is preserved and gaps are simply skipped by readers.
fn get_owner_pet_index_count(env: &Env, owner: &Address) -> u64 {
    env.storage()
        .persistent()
        .get(&DataKey::OwnerPetCount(owner.clone()))
        .unwrap_or(0u64)
}

fn add_pet_to_owner(env: &Env, owner: &Address, pet_id: u64) {
    let set_key = DataKey::OwnerPetSet((owner.clone(), pet_id));
    if env.storage().persistent().has(&set_key) {
        return;
    }

    env.storage().persistent().set(&set_key, &true);

    // Legacy flat vector — kept in sync for backward compatibility.
    let mut pet_ids = get_owner_pet_ids(env, owner);
    pet_ids.push_back(pet_id);
    save_owner_pet_ids(env, owner, &pet_ids);

    // Indexed storage (Issue #621): append at the next slot.
    let slot = get_owner_pet_index_count(env, owner);
    env.storage().persistent().set(
        &DataKey::OwnerPetIndex((owner.clone(), slot)),
        &pet_id,
    );
    env.storage().persistent().set(
        &DataKey::OwnerPetCount(owner.clone()),
        &(slot + 1),
    );
}

fn remove_pet_from_owner(env: &Env, owner: &Address, pet_id: u64) {
    env.storage()
        .persistent()
        .remove(&DataKey::OwnerPetSet((owner.clone(), pet_id)));

    // Legacy flat vector update.
    let pet_ids = get_owner_pet_ids(env, owner);
    let mut updated_pet_ids = Vec::new(env);

    for existing_pet_id in pet_ids.iter() {
        if existing_pet_id != pet_id {
            updated_pet_ids.push_back(existing_pet_id);
        }
    }

    save_owner_pet_ids(env, owner, &updated_pet_ids);

    // Indexed storage: scan and tombstone the first matching slot (Issue #621).
    // We scan only the existing slots; the count is never decremented so the
    // sequence of live slots remains stable for concurrent page reads.
    let count = get_owner_pet_index_count(env, owner);
    for slot in 0..count {
        let slot_key = DataKey::OwnerPetIndex((owner.clone(), slot));
        if let Some(stored_id) = env
            .storage()
            .persistent()
            .get::<DataKey, u64>(&slot_key)
        {
            if stored_id == pet_id {
                env.storage().persistent().remove(&slot_key);
                break;
            }
        }
    }
}

fn get_trusted_contract(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&DataKey::TrustedContract)
        .unwrap_or_else(|| panic_with_error!(env, ContractError::UntrustedContract))
}

fn require_trusted_contract(env: &Env, callee: &Address) {
    if &get_trusted_contract(env) != callee {
        panic_with_error!(env, ContractError::UntrustedContract);
    }
}

fn require_trusted_multisig_admin(env: &Env, signer: &Address) -> (Vec<Address>, u32) {
    let admins: Vec<Address> = env
        .storage()
        .instance()
        .get(&DataKey::TrustedAdmins)
        .unwrap_or_else(|| panic_with_error!(env, ContractError::NotMultisigAdmin));
    let threshold: u32 = env
        .storage()
        .instance()
        .get(&DataKey::TrustedThreshold)
        .unwrap_or_else(|| panic_with_error!(env, ContractError::InvalidThreshold));

    if !admins.contains(signer) {
        panic_with_error!(env, ContractError::NotMultisigAdmin);
    }

    signer.require_auth();
    (admins, threshold)
}

fn get_trusted_update_round(env: &Env) -> u32 {
    env.storage()
        .instance()
        .get(&DataKey::TrustedUpdateRound)
        .unwrap_or(0u32)
}

fn clear_trusted_update_approvals(env: &Env, admins: &Vec<Address>, new_address: &Address) {
    let round = get_trusted_update_round(env);
    for admin in admins.iter() {
        env.storage()
            .instance()
            .remove(&DataKey::TrustedUpdateApproval(TrustedUpdateApprovalKey {
                proposal: new_address.clone(),
                approver: admin,
                round,
            }));
    }
}

fn get_adoption_admin(env: &Env) -> Address {
    env.storage()
        .persistent()
        .get(&DataKey::Admin)
        .unwrap_or_else(|| panic_with_error!(env, ContractError::AdoptionConfigNotFound))
}

/// Returns the configured expiry window in seconds.
/// Falls back to [`ADOPTION_EXPIRY_SECONDS`] when no config is set or when
/// `config.expiry_seconds` is zero.
fn adoption_expiry_seconds(env: &Env) -> u64 {
    let config: AdoptionConfig = env
        .storage()
        .persistent()
        .get(&DataKey::AdoptionConfig)
        .unwrap_or(AdoptionConfig {
            waiting_period_days: 0,
            expiry_seconds: ADOPTION_EXPIRY_SECONDS,
        });
    if config.expiry_seconds == 0 {
        ADOPTION_EXPIRY_SECONDS
    } else {
        config.expiry_seconds
    }
}

/// ======================================================
/// CONTRACT IMPLEMENTATION
/// ======================================================

#[contractimpl]
impl PetOwnershipContract {
    /// ----------------------------------
    /// INITIALIZE TRUSTED MAIN CONTRACT
    /// ----------------------------------

    pub fn init_trusted_contract(
        env: Env,
        trusted_contract: Address,
        admins: Vec<Address>,
        threshold: u32,
    ) {
        if env.storage().instance().has(&DataKey::TrustedContract) {
            panic_with_error!(&env, ContractError::AlreadyInitialized);
        }

        if threshold == 0 || threshold > admins.len() {
            panic_with_error!(&env, ContractError::InvalidThreshold);
        }

        let first_admin = admins
            .get(0)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::InvalidThreshold));
        first_admin.require_auth();

        env.storage()
            .instance()
            .set(&DataKey::TrustedContract, &trusted_contract);
        env.storage()
            .instance()
            .set(&DataKey::TrustedAdmins, &admins);
        env.storage()
            .instance()
            .set(&DataKey::TrustedThreshold, &threshold);
    }

    /// Approve a trusted main-contract address update. The new address is
    /// stored once configured multisig approvals reach the configured threshold.
    ///
    /// Each call to `update_trusted_contract` is scoped to the current
    /// **round** (Issue #617). A round is a monotonic generation counter stored
    /// in [`DataKey::TrustedUpdateRound`]. After every successful update the
    /// counter advances by one, so approvals recorded in an earlier round are
    /// never counted toward a future proposal — even when the same target
    /// address is proposed again.
    pub fn update_trusted_contract(env: Env, new_address: Address, signer: Address) -> bool {
        let (admins, threshold) = require_trusted_multisig_admin(&env, &signer);
        let round = get_trusted_update_round(&env);
        let approval_key = DataKey::TrustedUpdateApproval(TrustedUpdateApprovalKey {
            proposal: new_address.clone(),
            approver: signer,
            round,
        });

        if !env.storage().instance().has(&approval_key) {
            env.storage().instance().set(&approval_key, &true);
        }

        let mut approvals = 0u32;
        for admin in admins.iter() {
            if env
                .storage()
                .instance()
                .has(&DataKey::TrustedUpdateApproval(TrustedUpdateApprovalKey {
                    proposal: new_address.clone(),
                    approver: admin,
                    round,
                }))
            {
                approvals += 1;
            }
        }

        if approvals < threshold {
            return false;
        }

        let previous = get_trusted_contract(&env);
        env.storage()
            .instance()
            .set(&DataKey::TrustedContract, &new_address);
        clear_trusted_update_approvals(&env, &admins, &new_address);

        // Advance the round so future proposals start from a clean slate (Issue #617).
        env.storage()
            .instance()
            .set(&DataKey::TrustedUpdateRound, &(round + 1));

        env.events()
            .publish((EVT_TRUSTED_UPDATED,), (previous, new_address));
        true
    }

    /// Return the approval count and threshold for the current trusted-contract
    /// update round (Issue #618).
    ///
    /// `proposal` is the address being voted on. The function reports:
    /// - `approvals`: the number of distinct admins who have voted for `proposal`
    ///   in the **current** round.
    /// - `threshold`: the number of approvals required for the update to complete.
    ///
    /// The view is zero-cost to read before any vote is cast, resets to zero
    /// after a successful update (because the round counter advances and all
    /// previous approval keys belong to the old round), and counts each
    /// admin at most once regardless of how many times they call
    /// `update_trusted_contract` with the same proposal.
    pub fn get_trusted_update_status(env: Env, proposal: Address) -> (u32, u32) {
        let admins: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::TrustedAdmins)
            .unwrap_or_else(|| Vec::new(&env));
        let threshold: u32 = env
            .storage()
            .instance()
            .get(&DataKey::TrustedThreshold)
            .unwrap_or(0u32);
        let round = get_trusted_update_round(&env);

        let mut approvals = 0u32;
        for admin in admins.iter() {
            if env
                .storage()
                .instance()
                .has(&DataKey::TrustedUpdateApproval(TrustedUpdateApprovalKey {
                    proposal: proposal.clone(),
                    approver: admin,
                    round,
                }))
            {
                approvals += 1;
            }
        }

        (approvals, threshold)
    }

    pub fn get_trusted_contract_address(env: Env) -> Address {
        get_trusted_contract(&env)
    }

    pub fn validate_trusted_contract(env: Env, callee: Address) -> bool {
        require_trusted_contract(&env, &callee);
        true
    }

    /// ----------------------------------
    /// ADOPTION WAITING PERIOD (Issue #653)
    /// ----------------------------------

    /// Set the global adoption waiting period (in days).
    /// Only configurable if no default config has been set yet.
    /// The caller is stored as the adoption admin for future `update_adoption_config` calls.
    /// Emits an `AdoptionConfigUpdated` event.
    /// Issue #249: validates that waiting_period_days does not exceed MAX_ADOPTION_WAITING_PERIOD_DAYS.
    pub fn set_adoption_config(env: Env, waiting_period_days: u32, admin: Address) {
        if env.storage().persistent().has(&DataKey::AdoptionConfig) {
            panic_with_error!(&env, ContractError::AdoptionNotConfigurable);
        }
        if waiting_period_days > MAX_ADOPTION_WAITING_PERIOD_DAYS {
            panic_with_error!(&env, ContractError::InvalidWaitingPeriod);
        }
        admin.require_auth();
        let config = AdoptionConfig {
            waiting_period_days,
            expiry_seconds: ADOPTION_EXPIRY_SECONDS,
        };
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionConfig, &config);
        env.storage().persistent().set(&DataKey::Admin, &admin);
        env.events().publish(
            (Symbol::new(&env, "cfg_adoption"),),
            (0u32, waiting_period_days),
        );
    }

    /// Update the global adoption waiting period (in days).
    /// Only callable by the admin stored during `set_adoption_config`.
    /// Emits an `AdoptionConfigUpdated` event with old and new values.
    /// Issue #249: validates that waiting_period_days does not exceed MAX_ADOPTION_WAITING_PERIOD_DAYS.
    /// Closes issue #1007.
    pub fn update_adoption_config(env: Env, waiting_period_days: u32) {
        let admin: Address = get_adoption_admin(&env);
        admin.require_auth();

        if waiting_period_days > MAX_ADOPTION_WAITING_PERIOD_DAYS {
            panic_with_error!(&env, ContractError::InvalidWaitingPeriod);
        }

        let old_config: AdoptionConfig = env
            .storage()
            .persistent()
            .get(&DataKey::AdoptionConfig)
            .unwrap_or(AdoptionConfig {
                waiting_period_days: 0,
                expiry_seconds: ADOPTION_EXPIRY_SECONDS,
            });

        let new_config = AdoptionConfig {
            waiting_period_days,
            expiry_seconds: old_config.expiry_seconds,
        };
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionConfig, &new_config);

        env.events().publish(
            (Symbol::new(&env, "cfg_adoption"),),
            (old_config.waiting_period_days, waiting_period_days),
        );
    }

    /// Get the current adoption config.
    pub fn get_adoption_config(env: Env) -> AdoptionConfig {
        env.storage()
            .persistent()
            .get(&DataKey::AdoptionConfig)
            .unwrap_or(AdoptionConfig {
                waiting_period_days: 0,
                expiry_seconds: ADOPTION_EXPIRY_SECONDS,
            })
    }

    /// Set a per-species adoption waiting period override.
    /// Only callable by the admin stored during `set_adoption_config`.
    /// Issue #244: Enforces maximum waiting period to prevent accidental lockout.
    pub fn set_species_adoption_config(env: Env, species: String, waiting_period_days: u32) {
        let admin: Address = get_adoption_admin(&env);
        admin.require_auth();

        if waiting_period_days > MAX_ADOPTION_WAITING_PERIOD_DAYS {
            panic_with_error!(&env, ContractError::InvalidWaitingPeriod);
        }

        env.storage().persistent().set(
            &DataKey::SpeciesAdoptionConfig(species),
            &waiting_period_days,
        );
    }

    /// Clear a per-species adoption waiting period override so it inherits the global config again.
    /// Only callable by the admin stored during `set_adoption_config`.
    pub fn clear_species_adoption_config(env: Env, species: String) {
        let admin: Address = get_adoption_admin(&env);
        admin.require_auth();

        env.storage()
            .persistent()
            .remove(&DataKey::SpeciesAdoptionConfig(species));
    }

    /// Get the explicit per-species adoption waiting period override, if any.
    /// Returns `Some(0)` when explicitly overridden to zero, and `None` when unset or cleared.
    pub fn get_species_adoption_config(env: Env, species: String) -> Option<u32> {
        env.storage()
            .persistent()
            .get(&DataKey::SpeciesAdoptionConfig(species))
    }

    /// Resolve the effective adoption waiting period (in days) for `species`,
    /// falling back to the global `AdoptionConfig.waiting_period_days` when no override is set.
    pub fn get_effective_species_waiting_period(env: Env, species: String) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::SpeciesAdoptionConfig(species))
            .unwrap_or_else(|| Self::get_adoption_config(env).waiting_period_days)
    }

    /// Sign an adoption agreement, entering the waiting period.
    /// Issue #247: Blocks adoption if there's an active (unresolved) custody dispute.
    /// Issue #246: Validates that organization address doesn't match owner or adopter.
    pub fn sign_adoption(env: Env, pet_id: u64, to: Address, organization: Option<Address>) {
        let pet = get_pet(&env, pet_id);
        pet.current_owner.require_auth();

        if pet.current_owner == to {
            panic_with_error!(&env, ContractError::InvalidRecipient);
        }

        if let Some(ref org) = organization {
            if &pet.current_owner == org || &to == org {
                panic_with_error!(&env, ContractError::InvalidRecipient);
            }
        }

        if let Some(escrowed) = env
            .storage()
            .persistent()
            .get::<DataKey, EscrowedTransfer>(&DataKey::EscrowedTransfer(pet_id))
        {
            if escrowed.disputed {
                panic_with_error!(&env, ContractError::TransferDisputed);
            }
        }

        if env
            .storage()
            .persistent()
            .has(&DataKey::PendingAdoption(pet_id))
        {
            panic_with_error!(&env, ContractError::TransferAlreadyPending);
        }
        // Also block if an AdoptionRecord exists in a non-terminal state (Signed),
        // which covers the case where an adoption has been fully approved but not
        // yet finalized — PendingAdoption may have been removed but the in-progress
        // record remains. (Issue #127)
        if let Some(existing_record) = env
            .storage()
            .persistent()
            .get::<DataKey, AdoptionRecord>(&DataKey::AdoptionRecord(pet_id))
        {
            if existing_record.state == AdoptionState::Signed {
                panic_with_error!(&env, ContractError::TransferAlreadyPending);
            }
        }
        if env
            .storage()
            .persistent()
            .has(&DataKey::PendingTransfer(pet_id))
        {
            panic_with_error!(&env, ContractError::TransferAlreadyPending);
        }

        let now = env.ledger().timestamp();
        let pending = PendingAdoption {
            pet_id,
            from: pet.current_owner.clone(),
            to: to.clone(),
            organization: organization.clone(),
            signed_at: now,
            owner_approved: true,
            adopter_approved: false,
            organization_approved: false,
        };
        let record = AdoptionRecord {
            pet_id,
            from: pet.current_owner.clone(),
            to: to.clone(),
            organization: organization.clone(),
            signed_at: now,
            completed_at: None,
            state: AdoptionState::Signed,
            owner_approved: true,
            adopter_approved: false,
            organization_approved: false,
            waiver_reason: None,
            waived_by: None,
            rejected_by: None,
            rejection_reason: None,
        };

        env.storage()
            .persistent()
            .set(&DataKey::PendingAdoption(pet_id), &pending);
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionRecord(pet_id), &record);

        env.events().publish(
            (Symbol::new(&env, "adoption_sign"), pet_id),
            (pet.current_owner, to, organization, now),
        );
    }

    /// Approve an adoption as either the adopter or the rescue organization admin.
    pub fn approve_adoption(env: Env, pet_id: u64, approver: Address) {
        approver.require_auth();

        let pending: PendingAdoption = env
            .storage()
            .persistent()
            .get(&DataKey::PendingAdoption(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));
        let mut record: AdoptionRecord = env
            .storage()
            .persistent()
            .get(&DataKey::AdoptionRecord(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));

        if record.state == AdoptionState::Rejected {
            panic_with_error!(&env, ContractError::AdoptionRejected);
        }
        if record.state == AdoptionState::Completed || record.state == AdoptionState::Waived {
            panic_with_error!(&env, ContractError::AdoptionAlreadyCompleted);
        }

        let now = env.ledger().timestamp();
        let expiry_seconds = adoption_expiry_seconds(&env);
        if now.saturating_sub(pending.signed_at) > expiry_seconds {
            panic_with_error!(&env, ContractError::AdoptionExpired);
        }

        if approver == pending.to {
            record.adopter_approved = true;
        } else if pending.organization.as_ref() == Some(&approver) {
            record.organization_approved = true;
        } else {
            panic_with_error!(&env, ContractError::InvalidApprover);
        }

        let mut pending = pending;
        pending.adopter_approved = record.adopter_approved;
        pending.organization_approved = record.organization_approved;

        env.storage()
            .persistent()
            .set(&DataKey::PendingAdoption(pet_id), &pending);
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionRecord(pet_id), &record);
    }

    pub fn initiate_transfer(env: Env, pet_id: u64, to: Address) {
        Self::initiate_transfer_with_timeout(
            env,
            pet_id,
            to,
            (DEFAULT_TRANSFER_TIMEOUT_SECONDS / 86400) as u32,
        );
    }

    /// Same as [`initiate_transfer`] but allows the caller to specify a
    /// custom cancellation timeout in days. If the transfer is not accepted
    /// within this window, [`cancel_expired_transfer`] becomes callable by
    /// the original owner or any third party.
    ///
    /// # Errors
    /// - [`ContractError::InvalidTimeoutDays`] — `transfer_timeout_days` must be between 1 and
    ///   [`MAX_TRANSFER_TIMEOUT_DAYS`]; a zero value would cause the transfer to expire instantly
    ///   upon creation, and values > 90 could lock the transfer indefinitely.
    pub fn initiate_transfer_with_timeout(
        env: Env,
        pet_id: u64,
        to: Address,
        transfer_timeout_days: u32,
    ) {
        if transfer_timeout_days == 0 || transfer_timeout_days > MAX_TRANSFER_TIMEOUT_DAYS {
            panic_with_error!(env, ContractError::InvalidTimeoutDays);
        }

        let pet = get_pet(&env, pet_id);
        pet.current_owner.require_auth();

        if env
            .storage()
            .persistent()
            .has(&DataKey::PendingTransfer(pet_id))
        {
            panic_with_error!(env, ContractError::TransferAlreadyPending);
        }

        if pet.current_owner == to {
            panic_with_error!(env, ContractError::InvalidRecipient);
        }

        let timeout_secs = (transfer_timeout_days as u64).saturating_mul(86400);

        let transfer = PendingTransfer {
            pet_id,
            from: pet.current_owner.clone(),
            to: to.clone(),
            initiated_at: env.ledger().timestamp(),
            timeout_secs,
        };

        env.storage()
            .persistent()
            .set(&DataKey::PendingTransfer(pet_id), &transfer);

        env.events()
            .publish((EVT_TRANSFER_INITIATED, pet_id), (pet.current_owner, to));
    }

    /// Cancels a pending transfer once its `timeout_secs` window has
    /// elapsed. Unlike [`reclaim_transfer`] (owner-only, fixed
    /// `TRANSFER_EXPIRY_SECONDS`), this is callable by **any address** —
    /// the original owner or a third party — once the per-transfer timeout
    /// configured at `initiate_transfer` time has passed. This lets anyone
    /// clean up stale pending transfers without requiring the original
    /// owner's continued participation.
    ///
    /// # Errors
    /// - [`ContractError::NoPendingTransfer`] — no transfer exists for this pet.
    /// - [`ContractError::TransferNotExpired`] — the timeout window has not elapsed.
    pub fn cancel_expired_transfer(env: Env, pet_id: u64) {
        let transfer: PendingTransfer = env
            .storage()
            .persistent()
            .get(&DataKey::PendingTransfer(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoPendingTransfer));

        // Issue #62: block expiry while an active dispute is in progress.
        if let Some(escrowed) = env
            .storage()
            .persistent()
            .get::<DataKey, EscrowedTransfer>(&DataKey::EscrowedTransfer(pet_id))
        {
            if escrowed.disputed {
                panic_with_error!(env, ContractError::TransferDisputed);
            }
        }

        let now = env.ledger().timestamp();
        if now.saturating_sub(transfer.initiated_at) < transfer.timeout_secs {
            panic_with_error!(env, ContractError::TransferNotExpired);
        }

        env.storage()
            .persistent()
            .remove(&DataKey::PendingTransfer(pet_id));

        env.events()
            .publish((EVT_TRANSFER_EXPIRED, pet_id), (transfer.from, transfer.to));
    }

    /// Reject a pending adoption. Any participant may cancel the adoption.
    pub fn reject_adoption(env: Env, pet_id: u64, rejector: Address, reason: String) {
        rejector.require_auth();
        if reason.len() == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        validate_len(&env, &reason, MAX_REJECTION_REASON_LEN);

        let pending: PendingAdoption = env
            .storage()
            .persistent()
            .get(&DataKey::PendingAdoption(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));
        let mut record: AdoptionRecord = env
            .storage()
            .persistent()
            .get(&DataKey::AdoptionRecord(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));

        if record.state == AdoptionState::Completed || record.state == AdoptionState::Waived {
            panic_with_error!(&env, ContractError::AdoptionAlreadyCompleted);
        }
        if record.state == AdoptionState::Rejected {
            panic_with_error!(&env, ContractError::AdoptionRejected);
        }

        let is_owner = rejector == pending.from;
        let is_adopter = rejector == pending.to;
        let is_org = pending.organization.as_ref() == Some(&rejector);
        if !is_owner && !is_adopter && !is_org {
            panic_with_error!(&env, ContractError::InvalidApprover);
        }

        record.state = AdoptionState::Rejected;
        record.completed_at = None;
        record.rejected_by = Some(rejector.clone());
        record.rejection_reason = Some(reason.clone());

        env.storage()
            .persistent()
            .remove(&DataKey::PendingAdoption(pet_id));
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionRecord(pet_id), &record);

        env.events().publish(
            (Symbol::new(&env, "adoption_rej"), pet_id),
            (rejector, reason),
        );
    }

    /// Complete the adoption after the waiting period has elapsed.
    pub fn complete_adoption(env: Env, pet_id: u64) {
        let pending: PendingAdoption = env
            .storage()
            .persistent()
            .get(&DataKey::PendingAdoption(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));
        pending.to.require_auth();

        let now = env.ledger().timestamp();
        let config: Option<AdoptionConfig> =
            env.storage().persistent().get(&DataKey::AdoptionConfig);
        let wp_seconds = match config {
            Some(c) => (c.waiting_period_days as u64).saturating_mul(86400),
            None => 0,
        };

        if now.saturating_sub(pending.signed_at) < wp_seconds {
            panic_with_error!(&env, ContractError::WaitingPeriodNotElapsed);
        }

        let expiry_seconds = adoption_expiry_seconds(&env);
        if now.saturating_sub(pending.signed_at) > expiry_seconds {
            panic_with_error!(&env, ContractError::AdoptionExpired);
        }

        let mut record: AdoptionRecord = env
            .storage()
            .persistent()
            .get(&DataKey::AdoptionRecord(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));
        if record.state == AdoptionState::Rejected {
            panic_with_error!(&env, ContractError::AdoptionRejected);
        }
        if record.state != AdoptionState::Signed {
            panic_with_error!(&env, ContractError::AdoptionAlreadyCompleted);
        }
        if !record.adopter_approved {
            panic_with_error!(&env, ContractError::AdopterApprovalRequired);
        }
        if pending.organization.is_some() && !record.organization_approved {
            panic_with_error!(&env, ContractError::OrganizationApprovalRequired);
        }

        let mut pet = get_pet(&env, pet_id);
        if pet.current_owner != pending.from {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let count: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::OwnershipCount(pet_id))
            .unwrap_or(0);
        if count == 0 {
            panic_with_error!(&env, ContractError::EmptyOwnershipHistory);
        }
        let last_seq = count;
        let mut prev: OwnershipRecord = env
            .storage()
            .persistent()
            .get(&DataKey::OwnershipEntry((pet_id, last_seq)))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::MissingOwnershipRecord));
        prev.relinquished_at = Some(now);
        update_last_ownership_entry(&env, pet_id, last_seq, &prev);
        append_new_ownership_entry(
            &env,
            pet_id,
            &OwnershipRecord {
                owner: pending.to.clone(),
                acquired_at: now,
                relinquished_at: None,
            },
        );

        remove_pet_from_owner(&env, &pending.from, pet_id);
        add_pet_to_owner(&env, &pending.to, pet_id);
        pet.current_owner = pending.to.clone();
        record.adopter_approved = true;
        record.organization_approved =
            record.organization_approved || pending.organization.is_none();
        record.state = AdoptionState::Completed;
        record.completed_at = Some(now);
        record.owner_approved = true;

        save_pet(&env, &pet);
        env.storage()
            .persistent()
            .remove(&DataKey::PendingAdoption(pet_id));
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionRecord(pet_id), &record);
        append_custody_entry(
            &env,
            pet_id,
            pending.from.clone(),
            pending.to.clone(),
            TransferType::Adoption,
            None,
        );

        env.events().publish(
            (Symbol::new(&env, "adoption_cmpl"), pet_id),
            (pending.from, pending.to, now),
        );
    }

    /// Allow a multisig admin to waive the waiting period for a specific adoption.
    /// Issue #245: Validates reason string length to prevent storage bloat.
    pub fn waive_waiting_period(env: Env, pet_id: u64, admin: Address, reason: String) {
        admin.require_auth();
        validate_len(&env, &reason, MAX_WAIVER_REASON_LEN);
        // Verify the caller is a registered multisig admin. (Issue #128)
        require_trusted_multisig_admin(&env, &admin);
        let pending: PendingAdoption = env
            .storage()
            .persistent()
            .get(&DataKey::PendingAdoption(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));

        let mut record: AdoptionRecord = env
            .storage()
            .persistent()
            .get(&DataKey::AdoptionRecord(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPendingAdoption));
        if record.state == AdoptionState::Rejected {
            panic_with_error!(&env, ContractError::AdoptionRejected);
        }
        if record.state != AdoptionState::Signed {
            panic_with_error!(&env, ContractError::AdoptionAlreadyCompleted);
        }
        if pending.organization.is_some() && !record.organization_approved {
            panic_with_error!(&env, ContractError::OrganizationApprovalRequired);
        }
        if !record.adopter_approved {
            panic_with_error!(&env, ContractError::AdopterApprovalRequired);
        }

        let now = env.ledger().timestamp();
        let mut pet = get_pet(&env, pet_id);
        if pet.current_owner != pending.from {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let count: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::OwnershipCount(pet_id))
            .unwrap_or(0);
        if count == 0 {
            panic_with_error!(&env, ContractError::EmptyOwnershipHistory);
        }
        let last_seq = count;
        let mut prev: OwnershipRecord = env
            .storage()
            .persistent()
            .get(&DataKey::OwnershipEntry((pet_id, last_seq)))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::MissingOwnershipRecord));
        prev.relinquished_at = Some(now);
        update_last_ownership_entry(&env, pet_id, last_seq, &prev);
        append_new_ownership_entry(
            &env,
            pet_id,
            &OwnershipRecord {
                owner: pending.to.clone(),
                acquired_at: now,
                relinquished_at: None,
            },
        );

        remove_pet_from_owner(&env, &pending.from, pet_id);
        add_pet_to_owner(&env, &pending.to, pet_id);
        pet.current_owner = pending.to.clone();

        record.state = AdoptionState::Waived;
        record.completed_at = Some(now);
        record.owner_approved = true;
        record.organization_approved =
            record.organization_approved || pending.organization.is_none();
        record.waiver_reason = Some(reason.clone());
        record.waived_by = Some(admin.clone());

        save_pet(&env, &pet);
        env.storage()
            .persistent()
            .remove(&DataKey::PendingAdoption(pet_id));
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionRecord(pet_id), &record);
        append_custody_entry(
            &env,
            pet_id,
            pending.from.clone(),
            pending.to.clone(),
            TransferType::Adoption,
            None,
        );

        env.events().publish(
            (Symbol::new(&env, "adoption_wavd"), pet_id),
            (admin, pending.from, pending.to, reason, now),
        );
    }

    /// Get the adoption record for a pet.
    pub fn get_adoption_record(env: Env, pet_id: u64) -> Option<AdoptionRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::AdoptionRecord(pet_id))
    }

    /// Get the pending adoption for a pet.
    pub fn get_pending_adoption(env: Env, pet_id: u64) -> Option<PendingAdoption> {
        env.storage()
            .persistent()
            .get(&DataKey::PendingAdoption(pet_id))
    }

    /// ----------------------------------
    /// CREATE PET (bootstrap)
    /// ----------------------------------

    pub fn create_pet(env: Env, pet_id: u64, owner: Address) {
        if pet_id == 0 {
            panic_with_error!(env, ContractError::InvalidInput);
        }

        owner.require_auth();

        let pet = Pet {
            pet_id,
            current_owner: owner.clone(),
        };

        save_pet(&env, &pet);
        append_new_ownership_entry(
            &env,
            pet_id,
            &OwnershipRecord {
                owner: owner.clone(),
                acquired_at: env.ledger().timestamp(),
                relinquished_at: None,
            },
        );
        add_pet_to_owner(&env, &owner, pet_id);
    }

    /// ----------------------------------
    /// ACCEPT TRANSFER → ESCROW
    /// ----------------------------------
    ///
    /// The recipient accepts the transfer. Ownership does **not** change yet;
    /// the transfer enters an [`EscrowedTransfer`] state and a 48-hour dispute
    /// window begins. Call [`finalize_transfer`] after the window to complete
    /// the ownership change, or [`raise_dispute`] to block finalization.
    pub fn accept_transfer(env: Env, pet_id: u64) {
        let transfer: PendingTransfer = env
            .storage()
            .persistent()
            .get(&DataKey::PendingTransfer(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoPendingTransfer));

        transfer.to.require_auth();

        let pet = get_pet(&env, pet_id);
        if pet.current_owner != transfer.from {
            panic_with_error!(env, ContractError::Unauthorized);
        }

        let escrowed = EscrowedTransfer {
            pet_id,
            from: transfer.from.clone(),
            to: transfer.to.clone(),
            escrowed_at: env.ledger().timestamp(),
            disputed: false,
        };

        env.storage()
            .persistent()
            .remove(&DataKey::PendingTransfer(pet_id));
        env.storage()
            .persistent()
            .set(&DataKey::EscrowedTransfer(pet_id), &escrowed);

        env.events().publish(
            (EVT_TRANSFER_ESCROWED, pet_id),
            (transfer.from, transfer.to),
        );
    }

    /// ----------------------------------
    /// FINALIZE TRANSFER
    /// ----------------------------------
    ///
    /// Completes the ownership transfer after the 48-hour dispute window has
    /// elapsed. Either party (`from` or `to`) may call this, and must authenticate.
    /// Panics with [`ContractError::Unauthorized`] if called by a third party.
    /// Panics if the window has not yet elapsed or if the transfer has been disputed.
    pub fn finalize_transfer(env: Env, pet_id: u64, caller: Address) {
        let escrowed: EscrowedTransfer = env
            .storage()
            .persistent()
            .get(&DataKey::EscrowedTransfer(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoEscrowedTransfer));

        caller.require_auth();
        if caller != escrowed.from && caller != escrowed.to {
            panic_with_error!(env, ContractError::Unauthorized);
        }

        if escrowed.disputed {
            panic_with_error!(env, ContractError::TransferAlreadyDisputed);
        }

        let now = env.ledger().timestamp();
        if now.saturating_sub(escrowed.escrowed_at) < DISPUTE_WINDOW_SECONDS {
            panic_with_error!(env, ContractError::DisputeWindowNotElapsed);
        }

        let mut pet = get_pet(&env, pet_id);
        if pet.current_owner != escrowed.from {
            panic_with_error!(env, ContractError::Unauthorized);
        }

        // Update ownership history
        let count: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::OwnershipCount(pet_id))
            .unwrap_or(0);
        if count == 0 {
            panic_with_error!(&env, ContractError::EmptyOwnershipHistory);
        }
        let last_seq = count;
        let mut prev: OwnershipRecord = env
            .storage()
            .persistent()
            .get(&DataKey::OwnershipEntry((pet_id, last_seq)))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::MissingOwnershipRecord));
        prev.relinquished_at = Some(now);
        update_last_ownership_entry(&env, pet_id, last_seq, &prev);
        append_new_ownership_entry(
            &env,
            pet_id,
            &OwnershipRecord {
                owner: escrowed.to.clone(),
                acquired_at: now,
                relinquished_at: None,
            },
        );

        remove_pet_from_owner(&env, &escrowed.from, pet_id);
        add_pet_to_owner(&env, &escrowed.to, pet_id);
        pet.current_owner = escrowed.to.clone();

        save_pet(&env, &pet);
        env.storage()
            .persistent()
            .remove(&DataKey::EscrowedTransfer(pet_id));

        append_custody_entry(
            &env,
            pet_id,
            escrowed.from.clone(),
            escrowed.to.clone(),
            TransferType::Direct,
            None,
        );

        env.events().publish(
            (EVT_TRANSFER_FINALIZED, pet_id),
            (escrowed.from, escrowed.to),
        );
    }

    /// ----------------------------------
    /// RAISE DISPUTE
    /// ----------------------------------
    ///
    /// Either the sender or recipient may raise a dispute during the 48-hour
    /// window. A disputed transfer cannot be finalized; it must be resolved
    /// through the main contract's dispute module.
    ///
    /// `caller` must be either the `from` or `to` address of the escrowed transfer.
    pub fn raise_dispute(env: Env, pet_id: u64, caller: Address) {
        let mut escrowed: EscrowedTransfer = env
            .storage()
            .persistent()
            .get(&DataKey::EscrowedTransfer(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoEscrowedTransfer));

        if escrowed.disputed {
            panic_with_error!(env, ContractError::TransferAlreadyDisputed);
        }

        let now = env.ledger().timestamp();
        if now.saturating_sub(escrowed.escrowed_at) >= DISPUTE_WINDOW_SECONDS {
            panic_with_error!(env, ContractError::DisputeWindowElapsed);
        }

        // Require auth from the caller and verify they are a party to the transfer.
        caller.require_auth();
        if caller != escrowed.from && caller != escrowed.to {
            panic_with_error!(env, ContractError::Unauthorized);
        }

        escrowed.disputed = true;
        env.storage()
            .persistent()
            .set(&DataKey::EscrowedTransfer(pet_id), &escrowed);

        env.events().publish(
            (EVT_TRANSFER_DISPUTED, pet_id),
            (escrowed.from, escrowed.to),
        );
    }

    /// ----------------------------------
    /// CANCEL TRANSFER
    /// ----------------------------------

    pub fn cancel_transfer(env: Env, pet_id: u64) {
        let transfer: PendingTransfer = env
            .storage()
            .persistent()
            .get(&DataKey::PendingTransfer(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoPendingTransfer));

        transfer.from.require_auth();

        let pet = get_pet(&env, pet_id);
        if pet.current_owner != transfer.from {
            panic_with_error!(env, ContractError::StaleCancellation);
        }

        env.storage()
            .persistent()
            .remove(&DataKey::PendingTransfer(pet_id));

        env.events().publish(
            (EVT_TRANSFER_CANCELLED, pet_id),
            (transfer.from, transfer.to),
        );
    }

    /// ----------------------------------
    /// RECLAIM EXPIRED TRANSFER
    /// ----------------------------------

    /// Allows the original owner to cancel a pending transfer that has been
    /// outstanding for longer than [`TRANSFER_EXPIRY_SECONDS`].
    ///
    /// # Expiry policy
    /// A `PendingTransfer` records `initiated_at` (ledger timestamp in seconds).
    /// If `current_timestamp - initiated_at >= TRANSFER_EXPIRY_SECONDS` the
    /// transfer is considered stale and the owner may call this function to
    /// clean it up without requiring the recipient's cooperation.
    ///
    /// # Errors
    /// - [`ContractError::NoPendingTransfer`] – no transfer exists for this pet.
    /// - [`ContractError::Unauthorized`] – caller is not the original sender.
    /// - [`ContractError::TransferNotExpired`] – the expiry window has not elapsed;
    ///   use [`cancel_transfer`] instead if you want to cancel before expiry.
    pub fn reclaim_transfer(env: Env, pet_id: u64) {
        let transfer: PendingTransfer = env
            .storage()
            .persistent()
            .get(&DataKey::PendingTransfer(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoPendingTransfer));

        transfer.from.require_auth();

        // Issue #62: block reclaim while an active dispute is in progress.
        if let Some(escrowed) = env
            .storage()
            .persistent()
            .get::<DataKey, EscrowedTransfer>(&DataKey::EscrowedTransfer(pet_id))
        {
            if escrowed.disputed {
                panic_with_error!(env, ContractError::TransferDisputed);
            }
        }

        let now = env.ledger().timestamp();
        if now.saturating_sub(transfer.initiated_at) < TRANSFER_EXPIRY_SECONDS {
            panic_with_error!(env, ContractError::TransferNotExpired);
        }

        env.storage()
            .persistent()
            .remove(&DataKey::PendingTransfer(pet_id));

        env.events().publish(
            (EVT_TRANSFER_CANCELLED, pet_id),
            (transfer.from, transfer.to),
        );
    }

    /// Cancels a pending adoption whose expiry window has elapsed.
    ///
    /// Callable by anyone once `now > signed_at + expiry_seconds`, so an
    /// abandoned adoption can never block the owner from re-listing the pet.
    /// Mirrors [`Self::reclaim_transfer`] for direct transfers.
    ///
    /// See [`AdoptionConfig`] for a full explanation of how `expiry_seconds`
    /// and `waiting_period_days` interact, including a worked example (Issue #620).
    pub fn cancel_expired_adoption(env: Env, pet_id: u64) {
        let adoption: PendingAdoption = env
            .storage()
            .persistent()
            .get(&DataKey::PendingAdoption(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoPendingAdoption));

        let expiry_seconds = adoption_expiry_seconds(&env);

        let now = env.ledger().timestamp();
        if now.saturating_sub(adoption.signed_at) <= expiry_seconds {
            panic_with_error!(env, ContractError::AdoptionNotExpired);
        }

        env.storage()
            .persistent()
            .remove(&DataKey::PendingAdoption(pet_id));

        // Update the adoption record to reflect expired state
        let mut record: AdoptionRecord = env
            .storage()
            .persistent()
            .get(&DataKey::AdoptionRecord(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::NoPendingAdoption));
        record.state = AdoptionState::Expired;
        env.storage()
            .persistent()
            .set(&DataKey::AdoptionRecord(pet_id), &record);

        env.events().publish(
            (EVT_ADOPTION_EXPIRED, pet_id),
            (adoption.from, adoption.to),
        );
    }

    /// ----------------------------------
    /// BATCH INITIATE TRANSFER
    /// ----------------------------------

    /// Atomically initiates ownership transfers for multiple pets to the same recipient.
    ///
    /// All pets must be owned by a single address. The function validates every pet
    /// before writing anything, so any error rolls back the entire batch cleanly.
    ///
    /// # Errors
    /// - [`ContractError::EmptyBatch`] – `pet_ids` is empty.
    /// - [`ContractError::PetNotFound`] – any pet in the batch does not exist.
    /// - [`ContractError::BatchOwnerMismatch`] – not all pets share the same owner.
    /// - [`ContractError::TransferAlreadyPending`] – any pet already has a pending transfer.
    pub fn batch_initiate_transfer(env: Env, pet_ids: Vec<u64>, to: Address) {
        const MAX_BATCH_SIZE: u32 = 20;

        if pet_ids.is_empty() {
            panic_with_error!(env, ContractError::EmptyBatch);
        }
        if pet_ids.len() > MAX_BATCH_SIZE {
            panic_with_error!(env, ContractError::BatchTooLarge);
        }

        // Phase 1: read-only validation — discover owner, ensure all pets are eligible.
        let mut expected_owner: Option<Address> = None;
        let mut seen_ids = Vec::new(&env);
        for pet_id in pet_ids.iter() {
            if seen_ids.contains(&pet_id) {
                panic_with_error!(env, ContractError::InvalidBatch);
            }
            seen_ids.push_back(pet_id);

            let pet = get_pet(&env, pet_id);

            match expected_owner {
                None => expected_owner = Some(pet.current_owner.clone()),
                Some(ref owner) => {
                    if &pet.current_owner != owner {
                        panic_with_error!(env, ContractError::BatchOwnerMismatch);
                    }
                }
            }

            if env
                .storage()
                .persistent()
                .has(&DataKey::PendingTransfer(pet_id))
            {
                panic_with_error!(env, ContractError::TransferAlreadyPending);
            }
        }

        // Safety: pet_ids is non-empty (guarded above), so expected_owner is always Some.
        let owner =
            expected_owner.unwrap_or_else(|| panic_with_error!(env, ContractError::EmptyBatch));

        // Phase 2: authenticate the single owner once for the entire batch.
        owner.require_auth();

        // Phase 3: write all pending transfers.
        let now = env.ledger().timestamp();
        for pet_id in pet_ids.iter() {
            let transfer = PendingTransfer {
                pet_id,
                from: owner.clone(),
                to: to.clone(),
                initiated_at: now,
                timeout_secs: DEFAULT_TRANSFER_TIMEOUT_SECONDS,
            };

            env.storage()
                .persistent()
                .set(&DataKey::PendingTransfer(pet_id), &transfer);

            env.events().publish(
                (EVT_TRANSFER_INITIATED, pet_id),
                (owner.clone(), to.clone()),
            );
        }
    }

    /// Transfer multiple pets to the same new owner atomically.
    /// All pets must be owned by the same caller and the batch is rejected
    /// if any pet is missing or owned by a different address.
    /// Issue #250: Reject batch if any pet has pending transfer, active dispute, or pending adoption.
    pub fn batch_transfer(env: Env, pet_ids: Vec<u64>, to: Address) {
        const MAX_BATCH_SIZE: u32 = 20;

        if pet_ids.is_empty() {
            panic_with_error!(env, ContractError::EmptyBatch);
        }
        if pet_ids.len() > MAX_BATCH_SIZE {
            panic_with_error!(env, ContractError::BatchTooLarge);
        }

        let mut expected_owner: Option<Address> = None;
        let mut seen_ids = Vec::new(&env);
        let mut pets = Vec::new(&env);
        for pet_id in pet_ids.iter() {
            if seen_ids.contains(&pet_id) {
                panic_with_error!(env, ContractError::InvalidBatch);
            }
            seen_ids.push_back(pet_id);

            let pet = get_pet(&env, pet_id);
            match expected_owner {
                None => expected_owner = Some(pet.current_owner.clone()),
                Some(ref owner) if owner != &pet.current_owner => {
                    panic_with_error!(env, ContractError::BatchOwnerMismatch);
                }
                _ => {}
            }

            // Check for pending transfers (prevents batch_transfer bypass)
            if env.storage().persistent().has(&DataKey::PendingTransfer(pet_id)) {
                panic_with_error!(&env, ContractError::TransferAlreadyPending);
            }

            // Check for active disputes (prevents batch_transfer bypass)
            if let Some(escrowed) = env
                .storage()
                .persistent()
                .get::<DataKey, EscrowedTransfer>(&DataKey::EscrowedTransfer(pet_id))
            {
                if escrowed.disputed {
                    panic_with_error!(&env, ContractError::TransferDisputed);
                }
            }

            // Check for pending adoptions (prevents batch_transfer bypass)
            if env.storage().persistent().has(&DataKey::PendingAdoption(pet_id)) {
                panic_with_error!(&env, ContractError::TransferAlreadyPending);
            }

            pets.push_back(pet);
        }

        let owner =
            expected_owner.unwrap_or_else(|| panic_with_error!(env, ContractError::EmptyBatch));
        owner.require_auth();

        let now = env.ledger().timestamp();
        for pet in pets.iter() {
            let pet_id = pet.pet_id;
            let old_owner = pet.current_owner.clone();
            let count: u64 = env
                .storage()
                .persistent()
                .get(&DataKey::OwnershipCount(pet_id))
                .unwrap_or(0);
            if count == 0 {
                panic_with_error!(&env, ContractError::EmptyOwnershipHistory);
            }
            let last_seq = count;
            let mut prev: OwnershipRecord = env
                .storage()
                .persistent()
                .get(&DataKey::OwnershipEntry((pet_id, last_seq)))
                .unwrap_or_else(
                    || panic_with_error!(&env, ContractError::MissingOwnershipRecord),
                );
            prev.relinquished_at = Some(now);
            update_last_ownership_entry(&env, pet_id, last_seq, &prev);
            append_new_ownership_entry(
                &env,
                pet_id,
                &OwnershipRecord {
                    owner: to.clone(),
                    acquired_at: now,
                    relinquished_at: None,
                },
            );

            remove_pet_from_owner(&env, &old_owner, pet_id);
            add_pet_to_owner(&env, &to, pet_id);
            let mut pet = pet.clone();
            pet.current_owner = to.clone();

            save_pet(&env, &pet);
            append_custody_entry(
                &env,
                pet_id,
                old_owner.clone(),
                to.clone(),
                TransferType::Direct,
                None,
            );

            env.events()
                .publish((EVT_TRANSFER_FINALIZED, pet_id), (old_owner, to.clone()));
        }
    }

    /// ----------------------------------
    /// READ HELPERS
    /// ----------------------------------

    pub fn get_current_owner(env: Env, pet_id: u64) -> Address {
        get_pet(&env, pet_id).current_owner
    }

    pub fn get_ownership_history(env: Env, pet_id: u64) -> Vec<OwnershipRecord> {
        get_history(&env, pet_id)
    }

    /// Return a bounded page of ownership records for `pet_id` in chronological order.
    /// Returns an empty vector when `offset` is at or past the end or `limit == 0`.
    pub fn get_ownership_history_page(
        env: Env,
        pet_id: u64,
        offset: u64,
        limit: u32,
    ) -> Vec<OwnershipRecord> {
        let history = get_history(&env, pet_id);
        let total = history.len() as u64;

        if offset >= total || limit == 0 {
            return Vec::new(&env);
        }

        let clamped_limit = limit.min(crate::MAX_PAGINATION_LIMIT);
        let end = (offset + u64::from(clamped_limit)).min(total) as u32;

        history.slice(offset as u32..end)
    }

    /// Get paginated list of pet IDs owned by an address.
    ///
    /// Issue #252: Pagination to prevent excessive gas consumption for large collections.
    /// Issue #621: Indexed per-owner storage so a page read touches only the
    /// needed slots rather than loading the entire owner vector first.
    ///
    /// **Storage layout (post-migration):** Each `add_pet_to_owner` call writes
    /// the pet ID to `OwnerPetIndex((owner, slot))` where `slot` is a monotonic
    /// counter stored in `OwnerPetCount(owner)`. Removals delete the slot entry
    /// but do NOT decrement the counter, leaving a gap. `get_owner_pets` scans
    /// only the slot window `[offset, offset + clamped_limit)`, skipping gaps,
    /// and returns the found pet IDs in insertion order.
    ///
    /// **Legacy fallback:** Owners whose pets were created before the indexed
    /// layout was introduced have an `OwnerPets` flat vector but no
    /// `OwnerPetCount` entry. The function detects this case (count == 0 but
    /// the flat vector is non-empty) and falls back to slicing that vector,
    /// preserving the existing owner-list sequence.
    pub fn get_owner_pets(env: Env, owner: Address, offset: u64, limit: u32) -> Vec<u64> {
        let count = get_owner_pet_index_count(&env, &owner);

        // Legacy fallback: indexed storage not yet written for this owner.
        if count == 0 {
            let all_pets = get_owner_pet_ids(&env, &owner);
            let total = all_pets.len() as u64;
            if offset >= total || limit == 0 {
                return Vec::new(&env);
            }
            let clamped_limit = limit.min(crate::MAX_PAGINATION_LIMIT);
            let end = (offset + u64::from(clamped_limit)).min(total) as u32;
            return all_pets.slice(offset as u32..end);
        }

        // Indexed path: iterate slots in [offset, min(offset+limit, count))
        // and collect non-tombstoned entries.
        if offset >= count || limit == 0 {
            return Vec::new(&env);
        }
        let clamped_limit = limit.min(crate::MAX_PAGINATION_LIMIT) as u64;
        let end_slot = (offset + clamped_limit).min(count);

        let mut result = Vec::new(&env);
        for slot in offset..end_slot {
            if let Some(pet_id) = env
                .storage()
                .persistent()
                .get::<DataKey, u64>(&DataKey::OwnerPetIndex((owner.clone(), slot)))
            {
                result.push_back(pet_id);
            }
        }
        result
    }

    /// Return paginated chain-of-custody log for `pet_id` in chronological order.
    /// Issue #251: Pagination to prevent memory bloat from frequently-traded pets.
    pub fn get_custody_chain(env: Env, pet_id: u64, offset: u64, limit: u32) -> Vec<CustodyEntry> {
        let full_chain: Vec<CustodyEntry> = env
            .storage()
            .persistent()
            .get(&DataKey::CustodyChain(pet_id))
            .unwrap_or_else(|| Vec::new(&env));

        let total = full_chain.len() as u64;

        if offset >= total || limit == 0 {
            return Vec::new(&env);
        }

        let clamped_limit = limit.min(crate::MAX_PAGINATION_LIMIT);
        let end = (offset + u64::from(clamped_limit)).min(total) as u32;

        full_chain.slice(offset as u32..end)
    }

    pub fn has_pending_transfer(env: Env, pet_id: u64) -> bool {
        env.storage()
            .persistent()
            .has(&DataKey::PendingTransfer(pet_id))
    }

    /// Returns the [`PendingTransfer`] for `pet_id`, or `None` if none exists.
    pub fn get_pending_transfer(env: Env, pet_id: u64) -> Option<PendingTransfer> {
        env.storage()
            .persistent()
            .get(&DataKey::PendingTransfer(pet_id))
    }

    /// Returns the cancellation timeout of the pending transfer for `pet_id`,
    /// or `None` if no transfer is pending.
    pub fn get_transfer_timeout_secs(env: Env, pet_id: u64) -> Option<u64> {
        let transfer: Option<PendingTransfer> = env
            .storage()
            .persistent()
            .get(&DataKey::PendingTransfer(pet_id));
        transfer.map(|t| t.timeout_secs)
    }

    /// Returns the [`EscrowedTransfer`] for `pet_id`, or `None` if none exists.
    pub fn get_escrowed_transfer(env: Env, pet_id: u64) -> Option<EscrowedTransfer> {
        env.storage()
            .persistent()
            .get(&DataKey::EscrowedTransfer(pet_id))
    }
}
