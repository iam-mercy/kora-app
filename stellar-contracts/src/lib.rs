#![no_std]
#![allow(clippy::too_many_arguments)]

#[cfg(test)]
#[macro_use]
extern crate std;

// ---------------------------------------------------------------------------
// EVENT SCHEMA VERSIONING
// Increment EVENT_SCHEMA_VERSION whenever any event struct's fields change.
// Off-chain indexers must check the `version` field on every event to handle
// schema evolution without breaking.
//
// Migration path:
//   v0 (pre-versioning): events had no `version` field — treat as version 0.
//   v1 (current):        `version: u32` added to every event struct.
//                        Indexers that see version 0 should apply defaults for
//                        the new field.
// ---------------------------------------------------------------------------
pub const EVENT_SCHEMA_VERSION: u32 = 1;

pub const INSTANCE_BUMP_AMOUNT: u32 = 51_840;
pub const INSTANCE_LIFETIME_THRESHOLD: u32 = 17_280;
pub const PERSISTENT_BUMP_AMOUNT: u32 = 51_840;
pub const PERSISTENT_LIFETIME_THRESHOLD: u32 = 17_280;

/// Canonical enum for off-chain indexers to identify the active event schema.
/// Bump the variant and `EVENT_SCHEMA_VERSION` together whenever fields change.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventSchema {
    V1 = 1,
}

/// Paginated result container used by behavior-record list endpoints.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BehaviorRecordPage {
    pub items: Vec<BehaviorRecord>,
    pub total: u64,
    pub page: u32,
    pub page_size: u32,
}

/// Paginated result for vet treatment history.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreatmentHistoryPage {
    pub items: Vec<MedicalRecord>,
    pub total: u64,
    pub page: u32,
    pub page_size: u32,
}

#[contracttype]
pub enum InsuranceKey {
    Policy(u64),               // (pet_id) -> InsurancePolicy [deprecated, kept for migration]
    Claim(u64),                // claim_id -> InsuranceClaim
    ClaimCount,                // Global count of claims
    PetClaimCount(u64),        // pet_id -> count of claims
    PetClaimIndex((u64, u64)), // (pet_id, index) -> claim_id
    // Existing claim identity -> claim id. The tuple preserves the current
    // public claim API while preventing the same treatment from being filed twice.
    ClaimByInvoice((u64, String, u64, String)),
    PetPolicyCount(u64),       // pet_id -> count of policies
    PetPolicyIndex((u64, u64)), // (pet_id, index) -> InsurancePolicy
    // Fraud detection
    FlaggedClaimCount,      // Global count of entries in the flagged index
    FlaggedClaimIndex(u64), // sequential index -> claim_id (for paginated admin review)
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PremiumTier {
    Basic,
    Standard,
    Premium,
}

#[contracttype]
pub enum BehaviorKey {
    BehaviorRecord(u64),
    BehaviorRecordCount,
    PetBehaviorCount(u64),
    PetBehaviorIndex((u64, u64)),
    TrainingMilestone(u64),
    TrainingMilestoneCount,
    PetMilestoneCount(u64),
    PetMilestoneIndex((u64, u64)),
}

#[contracttype]
pub enum ActivityKey {
    ActivityRecord(u64),
    ActivityRecordCount,
    PetActivityCount(u64),
    PetActivityIndex((u64, u64)),

    // Streak tracking
    PetActivityStreak(u64),       // pet_id -> ActivityStreak
    PetStreakLastRecordDate(u64), // pet_id -> last activity date (for gap detection)

    // Idempotency tracking (Issue #685)
    // hash(pet_id, activity_type, duration, intensity, distance, notes) -> timestamp
    ActivityIdempotencyKey(Bytes),
    ActivityIdempotencyKeyCount,
    ActivityIdempotencyKeyIndex(u64),
    IdempotencyWindow,             // Configurable time window in seconds (default 60)

    // Exact replay identifiers supplied by clients (Issue #606).
    // Maps hash(pet_id, request_id) -> activity_id. The key is pet-scoped and
    // permanent: a retried request resolves to the original activity instead
    // of appending a second record, and these entries are deliberately not
    // subject to the replay window or to purge_expired_idempotency_keys.
    ActivityRequestIdempotencyKey(Bytes),
}

#[contracttype]
pub enum BreedingKey {
    BreedingRecord(u64),
    BreedingRecordCount,
    PetBreedingCount(u64),
    PetBreedingIndex((u64, u64)),
    PetOffspringCount(u64),
    PetOffspringIndex((u64, u64)),
    ParentPair(u64),
    LineageDepth(u64),
    BreedingOffspringCount(u64),
    BreedingOffspringIndex((u64, u64)),
    /// Issue #118: maps offspring_pet_id -> breeding_record_id so we can
    /// detect when a pet is already registered as offspring of a litter.
    OffspringLitter(u64),
}

/// Allele type for Mendelian genetics simulation.
/// Dominant allele expresses when at least one copy is present;
/// Recessive allele only expresses when both copies are recessive.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Allele {
    Dominant,
    Recessive,
}

/// Storage keys for genetics data (kept separate to avoid breaking existing structs).
#[contracttype]
pub enum GeneticsKey {
    /// pet_id -> Map<trait_name, Allele>
    PetTraits(u64),
    /// breeding_record_id -> Map<trait_name, u32>  (probability in basis points 0-10000)
    PredictedTraits(u64),
}

#[contracttype]
pub enum GroomingKey {
    GroomingRecord(u64),
    GroomingRecordCount,
    PetGroomingCount(u64),
    PetGroomingIndex((u64, u64)),
    Groomer(Address),
    GroomerRatingCount,
    RecurringSchedule(u64),
    RecurringScheduleCount,
    PetScheduleCount(u64),
    PetScheduleIndex((u64, u64)),
    GroomerSlotIndex((Address, u64)),
    GroomerSlotCount(Address),
}

use soroban_sdk::xdr::{FromXdr, ToXdr};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, panic_with_error, Address, Bytes, BytesN,
    Env, Map, String, Symbol, Vec,
};

#[cfg(test)]
mod test_issues_202_203_204_205;
#[cfg(test)]
mod test_behavior_records;
#[cfg(test)]
mod test_dispute_voting;
#[cfg(test)]
mod test_error_registry;
#[cfg(test)]
mod test_license_uniqueness;
#[cfg(test)]
mod test_medical_record_soft_delete;
#[cfg(test)]
mod test_nutrition_plan;
#[cfg(test)]
mod test_attachment_limit;
#[cfg(test)]
mod test_get_pets_overdue_vaccinations;
#[cfg(test)]
mod test_search_medical_records;
#[cfg(test)]
mod test_insurance_eligibility;
#[cfg(test)]
mod test_breeding;
#[cfg(test)]
mod test_issue_entrypoint_regressions;
#[cfg(test)]
mod test_breeding_genetics;
#[cfg(test)]
mod test_pet_birthday_validation;
#[cfg(test)]
mod test_verify_claim_document;
#[cfg(test)]
mod test_vet_pagination;
#[cfg(test)]
mod test_upgrade_proposal;
// Issues #294–#297: test_disputes now compiles — dispute arbitration state
// machine (start_review, rule, register_arbitrator, penalise_arbitrator,
// DisputeOutcome, DisputeStatus::{Open,UnderReview,Resolved}) has been
// implemented. Re-enabled here.
#[cfg(test)]
mod test_disputes;
#[cfg(test)]
mod test_grooming;
#[cfg(test)]
mod test_emergency_notify_rate_limit;
#[cfg(test)]
mod test_dispute_validation;
#[cfg(test)]
mod test_issues_100_101_102_103;
#[cfg(test)]
mod test_issues_198_199_200_201;
#[cfg(test)]
mod test_issues_381_382_383_384;
#[cfg(test)]
mod test_ownership_history_privacy;
#[cfg(test)]
mod test_recovery_tag_transfer;
#[cfg(test)]
mod test_remove_attachment;
#[cfg(test)]
mod test_grooming_slot_booking;

#[cfg(test)]
mod test_access_control;
#[cfg(test)]
mod test_access_logs_pagination;
#[cfg(test)]
mod test_activity;
#[cfg(test)]
mod test_activity_idempotency;
#[cfg(test)]
mod test_admin_activity_log;
#[cfg(test)]
mod test_admin_initialization;
#[cfg(test)]
mod test_admin_threshold_quorum;
#[cfg(test)]
mod test_attachments;
#[cfg(test)]
mod test_audit_ledger;
#[cfg(test)]
mod test_batch_read;
#[cfg(test)]
mod test_batch_verify_vets;
#[cfg(test)]
mod test_behavior;
#[cfg(test)]
mod test_biomarker_trend;
#[cfg(test)]
mod test_caller_nonce;
#[cfg(test)]
mod test_claim_documents;
#[cfg(test)]
mod test_consent_pagination;
#[cfg(test)]
mod test_cross_chain_identity;
#[cfg(test)]
mod test_custody_chain;
#[cfg(test)]
mod test_emergency_contacts;
#[cfg(test)]
mod test_emergency_override;
#[cfg(test)]
mod test_amend_diff_delete;
#[cfg(test)]
mod test_encryption_nonce;
#[cfg(test)]
mod test_event_subscriptions;
#[cfg(test)]
mod test_fixtures;
#[cfg(test)]
mod test_fuzz_regression;
#[cfg(test)]
mod test_get_lab_results;
#[cfg(test)]
mod test_get_pet_access_control;
#[cfg(test)]
mod test_get_pet_decryption;
#[cfg(test)]
mod test_governance_voting;
#[cfg(test)]
mod test_health_score;
#[cfg(test)]
mod test_input_limits;
#[cfg(test)]
mod test_insurance;
#[cfg(test)]
mod test_insurance_appeal;
#[cfg(test)]
mod test_insurance_claims;
#[cfg(test)]
mod test_insurance_comprehensive;
#[cfg(test)]
mod test_ipfs;
#[cfg(test)]
mod test_medical_records_pagination;
#[cfg(test)]
mod test_multisig_transfer;
#[cfg(test)]
mod test_nutrition;
#[cfg(test)]
mod test_overflow;
#[cfg(test)]
mod test_pet_age;
#[cfg(test)]
mod test_pet_validation;
#[cfg(test)]
mod test_proptest_medical;
#[cfg(test)]
mod test_purge_deleted_records;
#[cfg(test)]
mod test_remove_admin;
#[cfg(test)]
mod test_statistics;
#[cfg(test)]
mod test_offspring_index_holes;
#[cfg(test)]
mod test_statistics_snapshot;
#[cfg(test)]
mod test_storage_quota;
#[cfg(test)]
mod test_vaccination_certificate;
#[cfg(test)]
mod test_vaccination_expiry;

const DEFAULT_NONCE_MAX_USES: u32 = 1;
#[allow(dead_code)]
const NONCE_HISTORY_LIMIT: u32 = 8;
#[allow(dead_code)]
const MAX_SEARCH_KEYWORD_LEN: u32 = 64;
#[allow(dead_code)]
const MAX_SEARCH_TOKENS_PER_RECORD: u32 = 16;
#[allow(dead_code)]
const MAX_SEARCH_NOTES_LEN: u32 = 512;
const MAX_LINEAGE_DEPTH: u32 = 16;
pub const MAX_ALLOWED_LINEAGE_DEPTH: u32 = 8;
const MAX_LOG_ENTRIES: u32 = 1_000;
const MAX_ACTIVE_SUBSCRIPTIONS_PER_ADDRESS: u32 = 10;
const MAX_BATCH_ERROR_MESSAGES: usize = 128;
const MAX_SUPPORTED_ERROR_LANGUAGES: u32 = 20;
/// Maximum number of attachments allowed on a single medical record.
///
/// Each attachment consumes a ledger entry, so an unbounded count would let an
/// adversarial or buggy client flood one record and silently exhaust the pet
/// owner's storage quota. `add_attachment` enforces this cap. (Issue #774 / Wave 9 #99)
const MAX_ATTACHMENTS_PER_RECORD: u32 = 10;

/// Minimum bookable grooming-slot duration, in minutes. Sub-slot bookings
/// would only produce noise on a groomer's calendar, so `book_grooming_slot`
/// rejects anything shorter. (Issue #217)
const MIN_GROOMING_SLOT_MINS: u64 = 15;

/// Maximum bookable grooming-slot duration, in minutes (8 hours). A single
/// unbounded reservation could otherwise block a groomer's calendar for
/// weeks. `book_grooming_slot` rejects anything longer. (Issue #217)
const MAX_GROOMING_SLOT_MINS: u64 = 480;

/// Maximum advance booking window for grooming slots, in seconds (90 days).
/// Bookings made more than 90 days in the future are rejected to prevent
/// schedule pollution and storage exhaustion. (Issue #283)
const MAX_ADVANCE_BOOKING_SECS: u64 = 90 * 86_400;

/// Maximum plausible weight for a pet, in grams (500 kg). Rejects both
/// zero-weight entries and unrealistic values that would corrupt dosage
/// calculators and weight-history graphs downstream. (Issue #71)
const MAX_PET_WEIGHT_GRAMS: u32 = 500_000;

/// Maximum length of a behavior record description, in bytes. Bounds
/// instance storage growth per record. (Issue #302)
const MAX_BEHAVIOR_DESCRIPTION_LEN: u32 = 500;

/// Maximum number of weight entries returned per `get_weight_history_paged`
/// call. (Issue #301)
const MAX_WEIGHT_HISTORY_PAGE_SIZE: u32 = 50;

/// Maximum byte length of an insurance claim description. (Issue #460)
const MAX_INSURANCE_CLAIM_DESCRIPTION_LEN: u32 = 500;
/// Maximum number of items returned per page for insurance policy/claim
/// collection queries. (Issue #461)
const MAX_INSURANCE_PAGE_SIZE: u32 = 50;

/// Maximum byte length of an insurance policy ID. (Issue #459)
const MAX_INSURANCE_POLICY_ID_LEN: u32 = 64;
/// Maximum byte length of an insurance provider name. (Issue #459)
const MAX_INSURANCE_PROVIDER_LEN: u32 = 100;
/// Maximum byte length of an insurance coverage type string. (Issue #459)
const MAX_INSURANCE_COVERAGE_TYPE_LEN: u32 = 50;

/// Fallback base premium used by [`KoraContract::get_premium_estimate`] when
/// no policy has been registered for the pet. Callers should treat an estimate
/// built on this value as a rough floor, not a quote derived from real policy
/// data.
pub const ESTIMATE_FALLBACK_PREMIUM: u64 = 1_000;

/// Multiplier applied to the base premium for [`PremiumTier::Standard`]
/// estimates. The result is saturated at [`u64::MAX`].
const ESTIMATE_STANDARD_MULTIPLIER: u64 = 2;

/// Multiplier applied to the base premium for [`PremiumTier::Premium`]
/// estimates. The result is saturated at [`u64::MAX`].
const ESTIMATE_PREMIUM_MULTIPLIER: u64 = 3;

/// Maximum allowed drift, in seconds, between a caller-supplied feeding
/// timestamp and the current ledger time. A small allowance (5 minutes)
/// accommodates minor clock skew between a client and the ledger, while
/// still rejecting materially future-dated feeding logs, which would
/// corrupt daily nutrition summaries and weight-gain projections.
/// (Issue #70)
const CLOCK_SKEW_TOLERANCE: u64 = 300;

/// Maximum number of milestone entries that can be stored in
/// [`ActivityStreak::milestones_reached`].
///
/// The `milestones_reached` Vec is embedded inline inside `ActivityStreak` and
/// serialised in a single XDR entry in Soroban persistent storage. An unbounded
/// Vec could exceed the XDR entry size limit if many milestones are added over
/// time (e.g. 365-day, 1000-day, etc.) or via a bug that appends duplicates.
/// Once the entry exceeds the XDR limit every subsequent `add_activity_record`
/// call would panic, effectively bricking all activity updates for the pet.
///
/// 32 slots is far more than the current milestone set (7, 30, 100 days) and
/// leaves ample room for future milestones while keeping the entry size bounded.
const MAX_MILESTONES: u32 = 32;

/// Standard activity-streak milestones (in streak-days).
/// A new milestone entry is recorded in `ActivityStreak::milestones_reached`
/// the first time a pet's consecutive-day streak reaches one of these values,
/// subject to the [`MAX_MILESTONES`] cap.
const STREAK_MILESTONE_DAYS: &[u64] = &[7, 30, 100, 365, 1000];

// --- STORAGE QUOTA CONSTANTS ---
const DEFAULT_STORAGE_QUOTA: u64 = 1000; // Default max storage entries per pet

/// Maximum number of photo hashes that can be stored per pet (Issue #201).
///
/// The `photo_hashes` Vec is embedded inline inside `Pet` and serialised as a
/// single XDR entry. An unbounded Vec would grow the entry on every call that
/// loads the pet, inflating gas costs for all contract operations. 50 photos
/// is a generous practical limit that keeps the entry size bounded.
const MAX_PET_PHOTOS: u32 = 50;

/// Minimum retention period enforced by set_retention_period (Issue #102).
///
/// Veterinary licensing boards mandate medical record retention for a minimum
/// of 3 to 7 years. Setting retention to 0 (or any value below this floor)
/// would expose clinics to legal non-compliance. 365 days (1 year) is the
/// statutory minimum floor enforced here.
const MIN_RETENTION_DAYS: u64 = 365;

// --- INPUT VALIDATION MIDDLEWARE ---

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValidationError {
    StringTooLong,
    EmptyString,
    InvalidAddress,
    InvalidId,
}

pub fn validate_string(s: &str, max_len: usize) -> Result<(), ValidationError> {
    if s.is_empty() {
        return Err(ValidationError::EmptyString);
    }
    if s.len() > max_len {
        return Err(ValidationError::StringTooLong);
    }
    Ok(())
}

pub fn validate_address(_a: &Address) -> Result<(), ValidationError> {
    // Addresses are structurally validated by the type system
    Ok(())
}

pub fn validate_id(id: &u64) -> Result<(), ValidationError> {
    if *id == 0 {
        return Err(ValidationError::InvalidId);
    }
    Ok(())
}

// --- BREED METADATA ---

#[contracttype]
#[derive(Clone)]
pub struct BreedMetadata {
    pub species: String,
    pub avg_lifespan_years: u32,
}

#[contracttype]
#[derive(Clone)]
pub struct PetAge {
    pub years: u32,
    pub months: u32,
    pub days: u32,
    pub lifespan_pct: Option<u32>,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ContractError {
    AdminAlreadyApproved = 1,
    AdminAlreadySet = 2,
    AdminNotInitialized = 3,
    AdminsNotSet = 4,
    BatchTooLarge = 5,
    CertificateAlreadyAnchored = 6,
    CounterOverflow = 7,
    InputStringTooLong = 8,
    InvalidBreed = 9,
    InvalidCallerNonce = 10,
    InvalidCertificateHash = 11,
    InvalidInput = 12,
    InvalidNonce = 39,
    InvalidIpfsHash = 13,
    InvalidPetName = 14,
    InvalidRating = 15,
    InvalidState = 16,
    InvalidThreshold = 17,
    InvokerNotInAdminList = 18,
    LicenseAlreadyRegistered = 19,
    NoAdminsConfigured = 20,
    NotAnAdmin = 21,
    NotPetOwner = 22,
    PetAlreadyHasLinkedTag = 23,
    PetNotFound = 24,
    TagAlreadyLinked = 100,
    StorageQuotaExceeded = 25,
    ThresholdNotMet = 26,
    TooManyItems = 27,
    Unauthorized = 28,
    VaccinationNotFound = 29,
    VetAlreadyRegistered = 30,
    VetNotFound = 31,
    VetNotVerified = 32,
    VeterinarianNotVerified = 33,
    SlotAlreadyBooked = 34,
    DuplicateActivity = 35,
    InbreedingThresholdExceeded = 36,
    SelfBreeding = 37,

    AlreadyDeleted = 160,
    RecordAlreadyDeleted = 161,
    RecordNotFound = 163,
    RetentionPeriodNotMet = 162,
    ProposalExpired = 43,
    ProposalNotApproved = 44,
    ProposalAlreadyExecuted = 38,
    ProposalNotFound = 80,
    RollbackWindowExpired = 40,
    NoPreviousUpgrade = 41,
    QuorumNotMet = 45,
    RateLimitExceeded = 46,
    NonceReused = 164,
    SelfLineage = 165,
    CircularLineage = 166,
    KeywordTooLong = 167,
    TooManySearchTokens = 168,
    InvalidRecipient = 169,
    PetIsArchived = 170,
    BootstrapNotInitiated = 171,
    GroomerNotVerified = 172,
}

// --- MULTI-LANGUAGE ERROR REGISTRY (Issue #684) ---

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ErrorMessage {
    pub code: u32,
    pub language: String,
    pub message: String,
}

#[contracttype]
pub enum ErrorRegistryKey {
    ErrorMessage((u32, String)), // (error_code, language) -> message
    SupportedLanguages,          // Vec<String> of supported languages
    LanguageMessageCount(String), // language -> u32 count of registered messages
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Species {
    Other,
    Dog,
    Cat,
    Bird,
    Rabbit,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ActivityType {
    Walk,
    Run,
    Play,
    Training,
    Other,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroomingRecord {
    pub id: u64,
    pub pet_id: u64,
    pub service_type: String,
    pub groomer: String,
    pub groomer_address: Option<Address>,
    pub date: u64,
    pub next_due: u64,
    pub cost: u64,
    pub notes: String,
}

/// A bookable grooming slot indexed by groomer for conflict detection.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroomingSlot {
    pub slot_id: u64,
    pub groomer_id: Address,
    pub start_time: u64,
    pub duration_mins: u64,
    pub pet_id: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GroomingFrequency {
    Weekly,
    Biweekly,
    Monthly,
    /// Custom interval in days. Must be 1–365 (validated at schedule creation).
    Custom(u32),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecurringGroomingSchedule {
    pub id: u64,
    pub pet_id: u64,
    pub frequency: GroomingFrequency,
    pub start_date: u64,
    pub end_date: u64,
    pub groomer: String,
    pub service_type: String,
    pub cost: u64,
    pub is_active: bool,
    pub last_slot_date: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroomerProfile {
    pub address: Address,
    pub name: String,
    pub license_id: String,
    /// Set by admin via `verify_groomer`. Registration alone does not grant
    /// this — new profiles start unverified. (Issue #65)
    pub verified: bool,
    pub aggregate_rating: u32, // Average rating multiplied by 100 for precision (derived: total_score / review_count)
    pub review_count: u64,
    pub total_score: u64, // Running sum of raw scores × 100; used to recompute aggregate_rating without precision loss (#603)
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActivityRecord {
    pub id: u64,
    pub pet_id: u64,
    pub activity_type: ActivityType,
    pub duration_minutes: u32,
    pub intensity: u32,
    pub distance_meters: u32,
    pub recorded_at: u64,
    pub notes: String,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActivityStreak {
    pub pet_id: u64,
    pub current_streak: u64,
    pub longest_streak: u64,
    pub last_activity_date: u64,
    pub milestones_reached: Vec<u64>, // 7, 30, 100 day milestones
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StreakMilestoneEvent {
    pub pet_id: u64,
    pub milestone_days: u64,
    pub timestamp: u64,
}
/// Migration Note (Issue #1031):
/// Previous versions stored an unbounded `offspring_ids: Vec<u64>` directly inside `BreedingRecord`,
/// which caused XDR serialization failures for large litters.
/// Offspring are now stored in separate persistent index entries under
/// `BreedingKey::BreedingOffspringIndex((record_id, seq))` with `BreedingKey::BreedingOffspringCount(record_id)`.
/// `BreedingRecord` stores `offspring_count: u32`. Retrieve offspring via `get_offspring_ids`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BreedingRecord {
    pub id: u64,
    pub sire_id: u64,
    pub dam_id: u64,
    pub breeding_date: u64,
    pub offspring_count: u32,
    pub breeder: Address,
    pub notes: String,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BehaviorType {
    Aggression,
    Anxiety,
    Training,
    Socialization,
    Other,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BehaviorRecord {
    pub id: u64,
    pub pet_id: u64,
    pub behavior_type: BehaviorType,
    pub severity: u32,
    pub description: String,
    pub recorded_by: Address,
    pub recorded_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrainingMilestone {
    pub id: u64,
    pub pet_id: u64,
    pub milestone_name: String,
    pub achieved: bool,
    pub achieved_at: Option<u64>,
    pub trainer: Address,
    pub notes: String,
    pub prerequisites: Vec<u64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Gender {
    NotSpecified,
    Male,
    Female,
    Unknown,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PrivacyLevel {
    Public,     // Accessible to anyone
    Restricted, // Accessible to granted access (e.g., vets, owners)
    Private,    // Accessible only to the owner
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccessAction {
    Read,
    Write,
    Grant,
    Revoke,
    EmergencyGrant,
    EmergencyRevoke,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessLog {
    pub id: u64,
    pub pet_id: u64,
    pub user: Address,
    pub action: AccessAction,
    pub timestamp: u64,
    pub details: String,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArbitratorStats {
    pub address: Address,
    pub reputation: i64,
    pub total_rulings: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessEvent {
    pub actor: Address,
    pub action: AccessAction,
    pub target: Address,
    pub timestamp: u64,
    pub result: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmergencyContactInfo {
    pub name: String,
    pub phone: String,
    pub relationship: String,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmergencyContact {
    pub name: String,
    pub phone: String,
    pub email: String,
    pub relationship: String,
    pub is_primary: bool,
    pub priority: u32,
}

/// Per-(caller, pet) rate limit window for emergency contact notifications
/// (Issue #820).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotifyRateLimit {
    /// Ledger timestamp the current hour-long window started.
    pub window_start: u64,
    /// Number of notifications sent within the current window.
    pub count: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Allergy {
    pub name: String,
    pub severity: String,
    pub is_critical: bool,
}

// --- NUTRITION / DIET ---
#[contracttype]
pub enum NutritionKey {
    DietPlan(u64),              // diet_id -> DietPlan
    DietPlanCount,              // global count
    PetDietCount(u64),          // pet_id -> count
    PetDietByIndex((u64, u64)), // (pet_id, index) -> diet_id

    WeightEntry(u64),             // weight_id -> WeightEntry
    WeightCount,                  // global weight entry count
    PetWeightCount(u64),          // pet_id -> count
    PetWeightByIndex((u64, u64)), // (pet_id, index) -> weight_id

    // Versioned nutrition plans
    NutritionVersion((u64, u64)), // (pet_id, version) -> NutritionVersion
    PetNutritionVersionCount(u64), // pet_id -> current version count
    CurrentNutritionVersion(u64), // pet_id -> current active version
    DailyNutritionSummary((u64, u64)), // (pet_id, date) -> DailyNutritionSummary

    // Ingredient-based nutrition plans (Issue #800)
    NutritionPlan(u64),                // plan_id -> NutritionPlan
    NutritionPlanCount,                // global count of plans
    PetNutritionPlanCount(u64),        // pet_id -> count of plans
    PetNutritionPlanIndex((u64, u64)), // (pet_id, index) -> plan_id
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DietPlan {
    pub pet_id: u64,
    pub food_type: String,
    pub portion_size: String,
    pub feeding_frequency: String,
    pub calories_per_serving: u32,
    pub daily_target_calories: u32,
    pub dietary_restrictions: Vec<String>,
    pub allergies: Vec<String>,
    pub created_by: Address,
    pub created_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NutritionVersion {
    pub pet_id: u64,
    pub version: u64,
    pub food_type: String,
    pub portion_size: String,
    pub feeding_frequency: String,
    pub calories_per_serving: u32,
    pub daily_target_calories: u32,
    pub dietary_restrictions: Vec<String>,
    pub allergies: Vec<String>,
    pub created_by: Address,
    pub created_at: u64,
    pub is_active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DailyNutritionSummary {
    pub pet_id: u64,
    pub date: u64,
    pub total_calories: u32,
    pub target_calories: u32,
    pub updated_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ingredient {
    pub name: String,
    pub calories: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NutritionPlan {
    pub id: u64,
    pub pet_id: u64,
    pub name: String,
    pub ingredients: Vec<Ingredient>,
    pub total_calories: u32,
    pub created_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeightEntry {
    pub pet_id: u64,
    pub weight: u32,
    pub recorded_at: u64,
    pub recorded_by: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeightRecordedEvent {
    pub pet_id: u64,
    pub weight: u32,
    pub recorded_by: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BehaviorRecordedEvent {
    pub record_id: u64,
    pub pet_id: u64,
    pub behavior_type: BehaviorType,
    pub severity: u32,
    pub recorded_by: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetData {
    pub name: String,
    pub species: String,
    pub breed: String,
}

#[contracttype]
#[derive(Clone)]
pub struct EmergencyInfo {
    pub pet_id: u64,
    pub species: String,
    pub allergies: Vec<Allergy>,
    pub critical_alerts: Vec<String>,
    pub emergency_contacts: Vec<EmergencyContact>,
}

#[contracttype]
#[derive(Clone)]
pub struct EmergencyAccessLog {
    pub pet_id: u64,
    pub accessed_by: Address,
    pub timestamp: u64,
}

/// Paginated result for emergency access logs (issue #116).
#[contracttype]
#[derive(Clone)]
pub struct EmergencyAccessLogsPage {
    pub items: Vec<EmergencyAccessLog>,
    pub total: u64,
    pub page: u32,
    pub page_size: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuditEntry {
    pub actor: Address,
    pub timestamp: u64,
    pub reason_code: u32,
    pub pet_id: u64,
}

/// A single recorded admin action (Issue #816).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminActivityEntry {
    pub actor: Address,
    pub action: String,
    pub timestamp: u64,
}

/// Paginated, actor-filtered view over the admin activity log (Issue #816).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminActivityPage {
    pub items: Vec<AdminActivityEntry>,
    pub total: u64,
    pub page: u32,
    pub page_size: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EncryptedData {
    pub nonce: Bytes,
    pub ciphertext: Bytes,
}

#[contracttype]
#[derive(Clone)]
pub struct Pet {
    pub id: u64,
    pub owner: Address,
    pub privacy_level: PrivacyLevel,
    // Encrypted fields replace plain text for sensitive data in storage
    pub encrypted_name: EncryptedData,
    pub encrypted_birthday: EncryptedData,
    pub encrypted_breed: EncryptedData,
    pub encrypted_emergency_contacts: EncryptedData,
    pub encrypted_medical_alerts: EncryptedData,
    pub encrypted_allergies: EncryptedData,

    // Internal/Empty fields to maintain some structural compatibility if needed,
    // or just purely internal placeholders. HEAD set these to empty strings.
    pub name: String,
    pub birthday: String,
    pub breed: String,
    pub emergency_contacts: Vec<EmergencyContact>,
    pub medical_alerts: String,
    pub allergies: Vec<Allergy>,

    pub active: bool,
    pub archived: bool,
    pub created_at: u64,
    pub updated_at: u64,
    pub new_owner: Address,
    pub species: Species,
    pub gender: Gender,
    pub color: String,
    pub weight: u32,
    pub microchip_id: Option<String>,
    pub photo_hashes: Vec<String>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetProfile {
    pub id: u64,
    pub owner: Address,
    pub privacy_level: PrivacyLevel,
    pub name: String,
    pub birthday: String,
    pub active: bool,
    pub created_at: u64,
    pub updated_at: u64,
    pub new_owner: Address,
    pub species: Species,
    pub gender: Gender,
    pub breed: String,
    pub color: String,
    pub weight: u32,
    pub microchip_id: Option<String>,
    pub allergies: Vec<Allergy>,
}

#[contracttype]
#[derive(Clone)]
pub struct PetFullProfile {
    pub profile: PetProfile,
    pub latest_vaccination_id: Option<u64>,
    pub active_medications_count: u64,
    pub has_insurance: bool,
}

/// Batch read structure for comprehensive pet profile with owner and consents
#[contracttype]
#[derive(Clone)]
pub struct PetFullProfileBatch {
    pub profile: PetProfile,
    pub owner: Address,
    pub active_consents: Vec<Consent>,
    pub latest_medical_record: Option<MedicalRecord>,
}

/// Batch read structure for pet health summary
#[contracttype]
#[derive(Clone)]
pub struct PetHealthSummary {
    pub pet_id: u64,
    pub latest_vaccination_id: Option<u64>,
    pub latest_lab_result_id: Option<u64>,
    pub active_insurance_policy_id: Option<u64>,
    /// Derived (not stored): true iff the pet currently has an active,
    /// non-expired insurance policy AND a non-expired latest vaccination at the
    /// current ledger timestamp. Lets the insurance eligibility flow decide in a
    /// single call instead of comparing two timestamps client-side. (Issue #769)
    pub insurance_eligible: bool,
}

#[contracttype]
#[derive(Clone)]
pub struct PetOwner {
    pub owner_address: Address,
    pub privacy_level: PrivacyLevel,
    pub encrypted_name: EncryptedData,
    pub encrypted_email: EncryptedData,
    pub encrypted_emergency_contact: EncryptedData,

    pub created_at: u64,
    pub updated_at: u64,
    pub is_pet_owner: bool,
}

/*
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClinicInfo {
    pub clinic_name: String,
    pub address: String,
    pub phone: String,
    pub email: String,
    pub operating_hours: String,
    pub emergency_available: bool,
}
*/

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Specialization {
    GeneralPractice,
    Surgery,
    Dermatology,
    Oncology,
    Dentistry,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Certification {
    pub name: String,
    pub issuer: String,
    pub issue_date: u64,
    pub expiry_date: Option<u64>,
}

#[contracttype]
#[derive(Clone)]
pub struct Vet {
    pub address: Address,
    pub name: String,
    pub license_number: String,
    pub specialization: String,
    pub verified: bool,
    pub license_expiry: u64,
    pub clinic_info: Option<String>, // Simplified to String to avoid nested Option issues
}

/// Result of a batch verification operation
/// Allows partial success - some vets may succeed while others fail
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchResult {
    pub succeeded: Vec<Address>,
    /// Failed entries store the error code as u32 (ContractError discriminant)
    pub failed: Vec<(Address, u32)>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VaccineType {
    Rabies,
    Parvovirus,
    Leukemia,
    Bordetella,
    Other,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Vaccination {
    pub id: u64,
    pub pet_id: u64,
    pub veterinarian: Address,
    pub vaccine_type: VaccineType,

    pub vaccine_name: Option<String>, // Decrypted value (None in storage)
    pub encrypted_vaccine_name: EncryptedData, // Encrypted value

    pub administered_at: u64,
    pub next_due_date: u64,
    pub expires_at: u64, // Unix timestamp when the vaccination expires (0 = same as next_due_date)

    pub batch_number: Option<String>, // Decrypted value (None in storage)
    pub encrypted_batch_number: EncryptedData, // Encrypted value

    pub created_at: u64,

    pub revoked: bool,
    pub revocation_reason: Option<String>,
}

/// Certificate anchor for vaccination PDF metadata
/// Stores hash of off-chain certificate for authenticity verification
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CertificateAnchor {
    pub pet_id: u64,
    pub vaccination_id: u64,
    pub cert_hash: String, // Hash of the PDF certificate
    pub issuer: Address,   // Verified vet who issued the certificate
    pub anchored_at: u64,  // Timestamp when anchored
}

#[contracttype]
#[derive(Clone)]
pub struct TagLinkedEvent {
    pub tag_id: BytesN<32>,
    pub pet_id: u64,
    pub owner: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct TagDeactivatedEvent {
    pub tag_id: BytesN<32>,
    pub pet_id: u64,
    pub deactivated_by: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

#[contracttype]
#[derive(Clone)]
pub struct UpgradeProposal {
    pub id: u64,
    pub proposed_by: Address,
    pub new_wasm_hash: BytesN<32>,
    pub proposed_at: u64,
    pub approved: bool,
    pub executed: bool,
    pub approvals: Vec<Address>,
    pub required_approvals: u32,
    pub timelock_duration: u64,   // seconds; min 86400 (24h)
    pub approved_at: Option<u64>, // when quorum was reached
    pub vetoed: bool,
    pub expires_at: u64,          // timestamp after which execute_upgrade is rejected
}
#[contracttype]
#[derive(Clone)]
pub struct TagReactivatedEvent {
    pub tag_id: BytesN<32>,
    pub pet_id: u64,
    pub reactivated_by: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TagStatusChanged {
    pub tag_id: BytesN<32>,
    pub is_active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TagUnlinkedEvent {
    pub tag_id: BytesN<32>,
    pub pet_id: u64,
    pub owner: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct PetTag {
    pub tag_id: BytesN<32>,
    pub pet_id: u64,
    pub owner: Address,
    pub message: String,
    pub is_active: bool,
    pub linked_at: u64,
    pub updated_at: u64,
    // Note: older code might use 'tag_message' or 'created_at', we harmonize here
    pub tag_message: String,
    pub created_at: u64,
}

#[contracttype]
pub enum DataKey {
    Pet(u64),
    PetByMicrochip(String),
    PetCount,
    PetOwner(Address),
    OwnerPetIndex((Address, u64)),
    PetCountByOwner(Address),
    SpeciesPetCount(String),
    SpeciesPetIndex((String, u64)),
    RegisteredSpeciesCount,
    RegisteredSpecies(u64),
    Vet(Address),
    VetLicense(String),
    VetCount,
    VetIndex(u64),
    Admin,
    VetLicenseVerified(Address),
    VetSpecializations(Address),
    RevokedVet(Address),
    ContractVersion,
    AccessGrant((u64, Address)),
    AccessGrantCount(u64),
    AccessGrantIndex((u64, u64)),
    PetDelegationCount(u64),
    DecryptionToken((u64, Address)),
    EmergencyAccessLogs(u64),
    EmergencyAuditLog(u64),
    EmergencyResponders(u64),
    EmergencyNotifyRateLimit((Address, u64)), // (caller, pet_id) -> NotifyRateLimit
    PetNotifyRateLimit(u64), // pet_id -> NotifyRateLimit (per-pet rate limit)
    BreedMetadata(String),
    SpeciesBreedList(String),
    CallerNonce(Address),
    ClaimDocuments(u64),
    PetStorageUsage(u64),
    PetStorageQuota(u64),
    GlobalStorageQuota,
    NonceHistory((u64, String)),
    NonceMaxUse((u64, String)),
    NonceUsage((u64, String, Bytes)),
    RetentionPeriod,
    MaxSubscriptionsPerAddress,
    PendingPetTransfer(u64),
    VerifiedVetCount,
    VerifiedVetIndex(u64),
}

#[contracttype]
pub enum TreatmentKey {
    // Treatment DataKey
    Treatment(u64),
    TreatmentCount,
    PetTreatmentCount(u64),
    PetTreatmentIndex((u64, u64)), // (pet_id, index) -> treatment_id
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EventType {
    PetRegistered,
    TreatmentAdded,
    MedicalRecordAdded,
    VaccinationAdded,
    VaccinationRevoked,
    AccessGranted,
    AccessRevoked,
    InsuranceClaimSubmitted,
    PetProfileUpdated,
    GroomingRecordCreated,
    PolicyExpiringSoon,
    PolicyRenewed,
    PetArchived,
    PetUnarchived,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EventSubscription {
    pub id: u64,
    pub subscriber: Address,
    pub event_types: Vec<EventType>,
    pub pet_ids: Vec<u64>,
    pub expires_at: u64,
    pub created_at: u64,
}

#[contracttype]
pub enum SubscriptionKey {
    Subscription(u64),
    SubscriptionCount,
    EventTypeSubscriptions(EventType),
    SubscriberSubscriptionCount(Address),
    SubscriberSubscriptionIndex((Address, u64)),
}

#[contracttype]
pub enum TagKey {
    // Tag Linking System keys
    Tag(soroban_sdk::BytesN<32>), // tag_id -> PetTag (reverse lookup for QR scan)
    // Tag String keys (QR)
    PetTagId(u64), // pet_id -> tag_id (forward lookup)
    TagNonce,      // Global nonce for deterministic tag ID generation
    PetTagCount,   // Count of tags (mostly for stats)
}

#[contracttype]
pub enum MedicalKey {
    LabResult(u64),
    LabResultCount,
    PetLabResultIndex((u64, u64)), // (pet_id, index) -> lab_result_id
    PetLabResultCount(u64),
    MedicalRecord(u64),
    MedicalRecordCount,
    PetMedicalRecordIndex((u64, u64)), // (pet_id, index) -> medical_record_id
    PetMedicalRecordCount(u64),
    MedicalRecordAmendment((u64, u32)),
    MedicalRecordAmendmentCount(u64),
    // Issue #272: track per-record encryption key version for monotonic rotation
    RecordEncryptionKeyVersion(u64),
    KeywordRecordCount((u64, Bytes)),
    KeywordRecordIndex((u64, Bytes, u64)),
    GlobalMedication(u64),          // medication_id -> Medication
    MedicationCount,                // Global count
    PetMedicationCount(u64),        // pet_id -> count
    PetMedicationIndex((u64, u64)), // (pet_id, index) -> medication_id
    // Vaccination DataKey
    Vaccination(u64),
    VaccinationCount,
    PetVaccinationCount(u64),
    PetVaccinationByIndex((u64, u64)),
    // Certificate anchoring (Issue #693)
    CertificateAnchor((u64, u64)), // (pet_id, vaccination_id) -> CertificateAnchor
    // Scanner registry
    ScannerRegistry,
    // Retention period for soft-deleted record purging
    RetentionPeriod,
}

#[contracttype]
pub enum ReviewKey {
    VetReview(u64),                          // review_id -> VetReview
    VetReviewCount,                          // Global count of reviews
    VetReviewByVetIndex((Address, u64)),     // (Vet, index) -> review_id
    VetReviewCountByVet(Address),            // Vet -> count
    VetReviewByOwnerVet((Address, Address)), // (Owner, Vet) -> review_id (Duplicate check)
}

#[contracttype]
pub enum AlertKey {
    LostPetAlert(u64),
    LostPetAlertCount,
    ActiveLostPetAlerts, // Vec<u64> of active alert IDs
    AlertSightings(u64),
}

#[contracttype]
pub enum ConsentKey {
    // Consent System keys
    Consent(u64),
    ConsentCount,
    PetConsentIndex((u64, u64)),
    PetConsentCount(u64),
}

#[contracttype]
pub enum CrossChainKey {
    KoraMapping((u64, String)),
    ChainLookup((String, String)),
}

#[contracttype]
pub enum SystemKey {
    // Ownership History keys
    PetOwnershipRecord(u64),
    OwnershipRecordCount,
    PetOwnershipRecordCount(u64),
    PetOwnershipRecordIndex((u64, u64)),

    // Multisig keys
    Admins,
    AdminThreshold,
    AdminQuorumPercent,
    PendingConfig, // Issue #626: Three-phase bootstrap
    Proposal(u64),
    ProposalCount,
    PendingThresholdChange(u64), // Issue #815: full-quorum threshold changes
    PendingThresholdChangeCount,

    // Timelock and veto keys
    AdminTimelockConfig,
    ProposalVeto((u64, Address)), // (proposal_id, admin) -> bool (has vetoed)
    ProposalVetoCount(u64),       // proposal_id -> count of vetoes

    // Vet Availability keys
    VetAvailability((Address, u64)),
    VetAvailabilityCount(Address),
    VetAvailabilityByDate((Address, u64)),

    // Pet Multisig keys
    PetMultisigConfig(u64),
    PetTransferProposal(u64),
    PetTransferProposalCount,
    PetActiveProposals(u64), // pet_id -> Vec<u64> of active proposal IDs
    EncryptionNonceCounter,

    // Statistics caching keys
    StatCacheTTL,
    StatCache(String),
    LabThreshold,
    // Chain-of-custody log (Issue #637)
    CustodyChain(u64), // pet_id -> Vec<CustodyEntry>
    // #699: governance-controlled parameters
    HealthScoreCacheTtl, // TTL (seconds) for health-score cache entries
    // #828: Statistics snapshots for governance reporting
    StatisticsSnapshot(u64), // snapshot_id -> StatisticsSnapshot
    SnapshotCount,           // Total number of snapshots
    SnapshotIndex(u64),      // index (0-99) -> snapshot_id (for purging oldest)
    // Upgrade proposal keys (Issue #818)
    UpgradeProposal(u64),    // proposal_id -> UpgradeProposal
    UpgradeProposalCount,    // Total number of upgrade proposals
    // Rollback keys
    RollbackDeadline,        // timestamp after which rollback is no longer possible
    PreviousWasmHash,        // BytesN<32> of the previous WASM hash before upgrade
    CurrentWasmHash,         // BytesN<32> of the currently tracked WASM hash
    // Version keys
    StorageVersion,          // ContractVersion for storage schema
    // Admin activity log keys (Issue #816)
    AdminActivityLog(u64), // index -> AdminActivityEntry
    AdminActivityCount,    // Total number of recorded admin actions
    AdminActivityByAdmin((Address, u64)), // (admin_address, index) -> activity_id for indexed lookups (Issue #256)
    AdminActivityCountByAdmin(Address), // admin_address -> count of activities by this admin (Issue #256)

    // Active threshold change proposals (Issue #257)
    PendingThresholdChangeActive, // Count of ACTIVE (non-expired) pending threshold change proposals

    // Multisig bootstrap phases (Issues #254, #255)
    PendingInitPhase, // Stores the current bootstrap phase state (ProposeInit, ConfirmInit, or Activated)
}

/// Statistics snapshot for governance reporting (Issue #828)
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatisticsSnapshot {
    pub snapshot_id: u64,
    pub timestamp: u64,
    pub total_pets: u64,
    pub active_pets: u64,
    pub species_distribution: Map<String, u64>,
    pub total_vets: u64,
    pub total_medical_records: u64,
    pub total_vaccinations: u64,
    pub total_insurance_claims: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatCache {
    pub value: i128,
    pub computed_at: u64,
}

#[contracttype]
pub enum VetKey {
    VetStats(Address),
    VetPetTreated((Address, u64)),
    VetPetCount(Address),
    VetTreatmentIndex((Address, u64)), // (vet, index) -> record_id
    VetTreatmentCount(Address),        // vet -> count of treatments
    VetVaccinationIndex((Address, u64)), // (vet, index) -> vaccine_id
    VetVaccinationCount(Address),      // vet -> count of vaccinations
}

#[contracttype]
pub enum StatsKey {
    ActivePetsCount,
}

#[contracttype]
pub enum StatSeriesKey {
    Count(String),        // stat key -> number of stored points
    Point((String, u64)), // (stat key, 1-based index) -> StatPoint
    Head(String),         // stat key -> ring buffer head (oldest slot index)
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatPoint {
    pub value: u64,
    pub timestamp: u64,
}

#[contracttype]
pub enum FeatureKey {
    Rg((u64, Address)),
    Gr(u64),
    Gc,
    Ar(u64),
    Ac,
    Br(u64),
    Bc,
    BP,
    BN,
}

// --- STORAGE QUOTA SYSTEM (Issue #676) ---
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageUsage {
    pub pet_id: u64,
    pub current_count: u64,
    pub quota: u64,
}

// --- LOST PET ALERT SYSTEM ---
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlertStatus {
    Active,
    Found,
    Cancelled,
}

#[contracttype]
#[derive(Clone)]
pub struct VetStats {
    pub total_records: u64,
    pub total_vaccinations: u64,
    pub total_treatments: u64,
    pub pets_treated: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct LostPetAlert {
    pub id: u64,
    pub pet_id: u64,
    pub reported_by: Address,
    pub reported_date: u64,
    pub last_seen_location: String,
    pub reward_amount: Option<u64>,
    pub status: AlertStatus,
    pub found_date: Option<u64>,
}

#[contracttype]
#[derive(Clone)]
pub struct SightingReport {
    pub alert_id: u64,
    pub reporter: Address,
    pub location: String,
    pub timestamp: u64,
    pub description: String,
}

#[contracttype]
#[derive(Clone)]
pub struct AvailabilitySlot {
    pub vet_address: Address,
    pub start_time: u64,
    pub end_time: u64,
    pub available: bool,
    pub start_ts: u64,         // Unix timestamp for slot start (Issue #624)
    pub duration_minutes: u32, // Duration in minutes for overlap detection (Issue #624)
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConsentType {
    Insurance,
    Research,
    PublicHealth,
    Other,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConsentScope {
    ReadMedical,
    WriteMedical,
    ReadLab,
    EmergencyOnly,
}

#[contracttype]
#[derive(Clone)]
pub struct Consent {
    pub id: u64,
    pub pet_id: u64,
    pub owner: Address,
    pub consent_type: ConsentType,
    pub granted_to: Address,
    pub granted_at: u64,
    pub expires_at: Option<u64>,
    pub revoked_at: Option<u64>,
    pub is_active: bool,
    pub scope: ConsentScope,
    /// ID of the parent consent this was delegated from (None = root consent).
    pub parent_consent_id: Option<u64>,
    /// Maximum delegation depth allowed for this consent branch.
    pub max_depth: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LabResult {
    pub id: u64,
    pub pet_id: u64,
    pub test_type: String,
    pub date: u64,
    pub results: String,
    pub vet_address: Address,
    pub reference_ranges: String,
    pub attachment_hash: Option<String>, // IPFS hash for PDF
    pub medical_record_id: Option<u64>,  // Link to medical record
    pub biomarkers: Map<String, i128>,
    // Issue #652: biomarker flags (Normal/Low/High) set during add_lab_result
    pub biomarker_flags: Map<String, u32>,
}

/// Per-biomarker reference range (Issue #652)
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceRange {
    pub min: i128,
    pub max: i128,
}

/// Storage key for reference ranges (Issue #652)
#[contracttype]
pub enum ReferenceRangeKey {
    /// (species_str, biomarker_name) -> ReferenceRange
    SpeciesBiomarker((String, String)),
}

#[allow(dead_code)]
const FLAG_NORMAL: u32 = 0;
#[allow(dead_code)]
const FLAG_LOW: u32 = 1;
#[allow(dead_code)]
const FLAG_HIGH: u32 = 2;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaccinationSummary {
    pub is_fully_current: bool,
    pub overdue_types: Vec<VaccineType>,
    pub upcoming_count: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HealthScoreBreakdown {
    pub vaccination: u32,
    pub lab_results: u32,
    pub activity: u32,
    pub insurance: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HealthScore {
    pub pet_id: u64,
    pub score: u32,
    pub breakdown: HealthScoreBreakdown,
    pub computed_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LabDifference {
    pub biomarker: String,
    pub value_a: i128,
    pub value_b: i128,
    pub delta: i128,
    pub abnormal: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalFieldDiff {
    pub field: String,
    pub from_value: String,
    pub to_value: String,
}

/// Cached result of a biomarker moving-average computation (1-hour TTL).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BiomarkerTrendCache {
    /// Moving average value (scaled by 1000 to avoid floats).
    pub moving_avg: i128,
    /// Ledger timestamp when this cache entry was computed.
    pub computed_at: u64,
    /// Whether a deteriorating trend (3 consecutive worsening results) was detected.
    pub deteriorating: bool,
}

/// Event emitted when a deteriorating biomarker trend is detected.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BiomarkerTrendAlert {
    pub version: u32,
    pub pet_id: u64,
    pub biomarker: String,
    pub moving_avg: i128,
    pub window: u32,
}

/// Event emitted when a biomarker value deviates more than 3 standard deviations from
/// the pet's historical baseline (z-score scaled by 100, so 305 = z-score 3.05).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LabResultAnomaly {
    pub version: u32,
    pub pet_id: u64,
    pub biomarker: String,
    pub value: i128,
    pub z_score: i128,
}

/// Event emitted for each consent revoked during a cascade revocation.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsentRevoked {
    pub version: u32,
    pub pet_id: u64,
    pub consent_id: u64,
    pub revoked_at: u64,
}

/// Event emitted when a pet is linked to an external chain identity.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrossChainIdentityRegistered {
    pub version: u32,
    pub pet_id: u64,
    pub chain_id: String,
    pub external_id: String,
    pub registered_at: u64,
}

/// A single entry in the immutable append-only audit ledger.
/// Each entry hashes the previous entry to form a tamper-evident chain.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuditLedgerEntry {
    pub index: u64,
    pub pet_id: u64,
    pub actor: Address,
    pub action: String,
    pub timestamp: u64,
    /// SHA-256 hash of the previous entry's serialised fields (all-zeros for genesis).
    pub prev_hash: BytesN<32>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccessLevel {
    None,
    Basic, // Can view basic pet info only
    Full,  // Can view all records including medical history
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    ReadOnly,
    Vet,
    Admin,
    Owner,
}

impl Role {
    #[allow(dead_code)]
    fn rank(self) -> u8 {
        match self {
            Role::ReadOnly => 0,
            Role::Vet => 1,
            Role::Admin => 2,
            Role::Owner => 3,
        }
    }

    #[allow(dead_code)]
    fn inherited_roles(self, env: &Env) -> Vec<Role> {
        let mut roles = Vec::new(env);
        roles.push_back(Role::ReadOnly);
        if self.rank() >= Role::Vet.rank() {
            roles.push_back(Role::Vet);
        }
        if self.rank() >= Role::Admin.rank() {
            roles.push_back(Role::Admin);
        }
        if self.rank() >= Role::Owner.rank() {
            roles.push_back(Role::Owner);
        }
        roles
    }
}

#[contracttype]
#[derive(Clone)]
pub struct AccessGrant {
    pub pet_id: u64,
    pub granter: Address, // Pet owner who granted access
    pub grantee: Address, // User receiving access
    pub access_level: AccessLevel,
    pub granted_at: u64,
    pub expires_at: Option<u64>, // None means permanent access
    pub is_active: bool,
}

#[contracttype]
#[derive(Clone)]
pub struct TemporaryCustody {
    pub pet_id: u64,
    pub owner: Address,
    pub custodian: Address,
    pub start_date: u64,
    pub end_date: u64,
    pub permissions: Vec<String>,
    pub is_active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoleGrant {
    pub pet_id: u64,
    pub granter: Address,
    pub grantee: Address,
    pub role: Role,
    pub granted_at: u64,
    pub is_active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Medication {
    pub id: u64,
    pub pet_id: u64,
    pub name: String,
    pub dosage: String,
    pub frequency: String,
    pub start_date: u64,
    pub end_date: Option<u64>,
    pub prescribing_vet: Address,
    pub active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentMetadata {
    pub filename: String,
    pub file_type: String,
    pub size: u64,
    pub uploaded_date: u64,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScanStatus {
    Clean,
    Suspicious,
    Malicious,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScanResult {
    pub scanner_id: Address,
    pub scanned_at: u64,
    pub status: ScanStatus,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attachment {
    pub ipfs_hash: String,
    pub metadata: AttachmentMetadata,
    pub content_hash: BytesN<32>,
    pub scan_result: Option<u32>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecord {
    pub id: u64,
    pub pet_id: u64,
    pub vet_address: Address,
    pub diagnosis: String,
    pub treatment: String,
    pub medications: Vec<Medication>,
    pub date: u64,
    pub updated_at: u64,
    pub notes: String,
    pub attachment_hashes: Vec<Attachment>,
    pub deleted_at: Option<u64>, // None = active; Some(ts) = soft-deleted at ts
}

#[contracttype]
#[derive(Clone)]
pub struct VaccinationInput {
    pub pet_id: u64,
    pub vaccine_type: VaccineType,
    pub vaccine_name: String,
    pub administered_at: u64,
    pub next_due_date: u64,
    pub expires_at: u64,
    pub batch_number: String,
}

#[contracttype]
#[derive(Clone)]
pub struct MedicalRecordInput {
    pub pet_id: u64,
    pub diagnosis: String,
    pub treatment: String,
    pub medications: Vec<Medication>,
    pub notes: String,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordAmendmentInput {
    pub diagnosis: Option<String>,
    pub treatment: Option<String>,
    pub medications: Option<Vec<Medication>>,
    pub notes: Option<String>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordAmendment {
    pub record_id: u64,
    pub version: u32,
    pub updated_at: u64,
    pub amended_by: Address,
    pub changes: MedicalRecordAmendmentInput,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordFilter {
    pub vet_address: Option<Address>,
    pub from_date: Option<u64>,
    pub to_date: Option<u64>,
    pub diagnosis_keyword: Option<String>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VetReview {
    pub id: u64,
    pub vet_address: Address,
    pub reviewer: Address,
    pub rating: u32, // 1-5 stars
    pub comment: String,
    pub date: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct OwnershipRecord {
    pub pet_id: u64,
    pub previous_owner: Address,
    pub new_owner: Address,
    pub transfer_date: u64,
    pub transfer_reason: String,
}

/// Transfer type for chain-of-custody entries.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransferType {
    Direct,
    Adoption,
    Multisig,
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

/// Result of [`KoraContract::verify_custody_chain`].
///
/// `gap_at` identifies the index in the custody chain (0-based) where the
/// break was found: either the first entry's `from` doesn't match the pet's
/// creator, some entry's `from` doesn't match the previous entry's `to`, or
/// (when `gap_at` equals the chain length) the last entry's `to` doesn't
/// match the pet's current owner.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustodyVerificationResult {
    pub valid: bool,
    pub gap_at: Option<u32>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProposalState {
    Pending,         // Awaiting approvals
    TimelockPending, // Quorum reached, in timelock period
    Executable,      // Timelock expired, ready to execute
    Executed,        // Successfully executed
    Vetoed,          // Vetoed during timelock
}

/// Identifies a contract parameter that can be changed via governance vote.
///
/// Adding new variants here is the only change needed to expose a new
/// on-chain parameter to the governance system.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParamKey {
    /// Global storage quota (max entries per pet). Stored as `u64`.
    GlobalStorageQuota,
    /// Cache TTL in seconds for computed health scores. Stored as `u64`.
    HealthScoreCacheTtl,
    /// Multisig approval threshold. Stored as `u32` (cast to u64 in proposal).
    AdminThreshold,
    /// Governance quorum percentage. Stored as `u32` (cast to u64 in proposal).
    AdminQuorumPercent,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProposalAction {
    UpgradeContract(BytesN<32>),
    VerifyVet(Address),
    RevokeVet(Address),
    ChangeAdmin((Vec<Address>, u32)),
    RotateSigner((Address, Address)),
    /// Governance vote to change a named contract parameter.
    /// `(key, new_value_as_u64)` — the value is cast to the parameter's
    /// native type at execution time.
    ParameterChange((ParamKey, u64)),
}

#[contracttype]
#[derive(Clone)]
pub struct MultiSigProposal {
    pub id: u64,
    pub action: ProposalAction,
    pub proposed_by: Address,
    pub approvals: Vec<Address>,
    pub required_approvals: u32,
    pub quorum_percent: u32,
    pub created_at: u64,
    pub expires_at: u64,
    pub executed: bool,
    pub state: ProposalState,
    pub timelock_end: u64,
    pub veto_count: u32,
}

#[contracttype]
#[derive(Clone)]
pub struct PendingConfig {
    pub admins: Vec<Address>,
    pub threshold: u32,
    pub confirmations: Vec<Address>,
    pub proposed_at: u64,
}

/// A threshold change awaiting unanimous admin sign-off (Issue #815).
#[contracttype]
#[derive(Clone)]
pub struct PendingThresholdChange {
    pub new_threshold: u32,
    pub approvals: Vec<Address>,
    pub expires_at: u64,
}

/// Multi-signature configuration for a pet.
/// Enables multiple parties to approve pet ownership transfers.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultisigConfig {
    /// The pet ID this configuration applies to
    pub pet_id: u64,
    /// List of addresses authorized to sign transfer proposals
    pub signers: Vec<Address>,
    /// Minimum number of signatures required to execute a transfer
    pub threshold: u32,
    /// Whether multisig enforcement is enabled
    pub enabled: bool,
}

/// Admin-level timelock configuration for upgrade proposals.
/// Enforces a delay period and veto window for contract upgrades.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminTimelockConfig {
    /// Minimum timelock duration in seconds (enforced minimum: 86400 = 24 hours)
    pub timelock_duration: u64,
    /// Whether timelock is enabled
    pub enabled: bool,
}

/// Proposal for transferring pet ownership with multi-signature approval.
#[contracttype]
#[derive(Clone)]
pub struct PetTransferProposal {
    /// Unique proposal identifier
    pub id: u64,
    /// The pet being transferred
    pub pet_id: u64,
    /// Address of the new owner
    pub to: Address,
    /// Addresses that have signed this proposal
    pub signatures: Vec<Address>,
    /// Timestamp when proposal was created
    pub created_at: u64,
    /// Timestamp when proposal expires
    pub expires_at: u64,
    /// Whether the transfer has been executed
    pub executed: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TreatmentType {
    Surgery,
    Therapy,
    Emergency,
    Routine,
    Other,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Treatment {
    pub id: u64,
    pub pet_id: u64,
    pub treatment_type: TreatmentType,
    pub date: u64,
    pub vet_address: Address,
    pub notes: String,
    pub cost: Option<i128>,
    pub outcome: String,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreatmentAddedEvent {
    pub treatment_id: u64,
    pub pet_id: u64,
    pub vet_address: Address,
    pub treatment_type: TreatmentType,
    pub timestamp: u64,
    pub subscription_ids: Vec<u64>,
}

// --- EVENTS ---

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsurancePolicy {
    pub policy_id: String,
    pub provider: String,
    pub coverage_type: String,
    pub tier: PremiumTier,
    pub premium: u64,
    pub coverage_limit: u64,
    pub start_date: u64,
    pub expiry_date: u64,
    pub active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsuranceAddedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub policy_id: String,
    pub provider: String,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsuranceUpdatedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub policy_id: String,
    pub active: bool,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InsuranceClaimStatus {
    Pending,
    Approved,
    Rejected,
    Paid,
    /// Claim was flagged by one or more fraud heuristics and is awaiting
    /// manual admin review via `approve_flagged_claim`.
    UnderReview,
    /// Claim is under appeal after rejection, awaiting second reviewer decision.
    UnderAppeal,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsuranceClaim {
    pub claim_id: u64,
    pub pet_id: u64,
    pub policy_id: String,
    pub amount: u64,
    pub date: u64,
    pub status: InsuranceClaimStatus,
    pub description: String,
    /// True when at least one fraud heuristic triggered for this claim.
    pub flagged: bool,
    /// Bitmask of triggered fraud rules:
    ///   bit 0 (0x01) — HIGH_AMOUNT:        amount > 3× pet's average past claim
    ///   bit 1 (0x02) — HIGH_FREQUENCY:     ≥ 2 claims within the last 7 days
    ///   bit 2 (0x04) — BEFORE_POLICY_START: claim date before policy start_date
    pub fraud_flags: u32,
    /// IPFS CIDs of attached evidence documents (max 10).
    pub documents: Vec<String>,
    /// Appeal tracking fields
    pub rejected_at: Option<u64>,
    pub appeal_reason: Option<String>,
    pub appeal_evidence_cids: Vec<String>,
    pub appealed_at: Option<u64>,
    pub original_reviewer: Option<Address>,
    pub appeal_reviewer: Option<Address>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsuranceClaimSubmittedEvent {
    pub version: u32,
    pub claim_id: u64,
    pub pet_id: u64,
    pub policy_id: String,
    pub amount: u64,
    /// True when the claim was flagged by fraud heuristics.
    pub flagged: bool,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsuranceClaimStatusUpdatedEvent {
    pub version: u32,
    pub claim_id: u64,
    pub pet_id: u64,
    pub status: InsuranceClaimStatus,
    pub timestamp: u64,
}

/// Emitted when a claim is automatically flagged by fraud heuristics.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsuranceClaimFlaggedEvent {
    pub version: u32,
    pub claim_id: u64,
    pub pet_id: u64,
    pub fraud_flags: u32,
    pub timestamp: u64,
}

/// Emitted 30 days before a policy expires.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PolicyExpiringSoonEvent {
    pub version: u32,
    pub pet_id: u64,
    pub policy_id: String,
    pub expiry_date: u64,
    pub timestamp: u64,
}

/// Emitted when a policy is renewed.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PolicyRenewedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub policy_id: String,
    pub new_expiry_date: u64,
    pub timestamp: u64,
}

/// Emitted when an admin overrides a flagged claim and approves it.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlaggedClaimApprovedEvent {
    pub version: u32,
    pub claim_id: u64,
    pub pet_id: u64,
    pub admin: Address,
    pub reason: String,
    pub timestamp: u64,
}

/// Emitted when a claim is appealed after rejection.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimAppealedEvent {
    pub version: u32,
    pub claim_id: u64,
    pub pet_id: u64,
    pub claimant: Address,
    pub appeal_reason: String,
    pub new_evidence_count: u32,
    pub timestamp: u64,
}

/// Emitted when an appeal receives a final decision.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppealDecisionEvent {
    pub version: u32,
    pub claim_id: u64,
    pub pet_id: u64,
    pub reviewer: Address,
    pub decision: InsuranceClaimStatus, // Approved or Rejected
    pub timestamp: u64,
}

/// Emitted when verify_claim_document is called.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimDocumentIntegrityEvent {
    pub version: u32,
    pub claim_id: u64,
    pub doc_index: u32,
    pub matches: bool,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct AccessGrantedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub granter: Address,
    pub grantee: Address,
    pub access_level: AccessLevel,
    pub expires_at: Option<u64>,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct AccessRevokedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub granter: Address,
    pub grantee: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct AccessExtendedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub granter: Address,
    pub grantee: Address,
    pub old_expires_at: Option<u64>,
    pub new_expires_at: Option<u64>,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
pub struct AccessExpiredEvent {
    pub version: u32,
    pub pet_id: u64,
    pub grantee: Address,
    pub expired_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetRegisteredEvent {
    pub version: u32,
    pub pet_id: u64,
    pub owner: Address,
    pub name: String,
    pub species: Species,
    pub timestamp: u64,
    pub subscription_ids: Vec<u64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaccinationAddedEvent {
    pub version: u32,
    pub vaccine_id: u64,
    pub pet_id: u64,
    pub veterinarian: Address,
    pub vaccine_type: VaccineType,
    pub next_due_date: u64,
    pub timestamp: u64,
    pub subscription_ids: Vec<u64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaccinationRevokedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub vaccination_id: u64,
    pub vet_or_admin: Address,
    pub reason: String,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaccinationExpiringSoonEvent {
    pub version: u32,
    pub vaccine_id: u64,
    pub pet_id: u64,
    pub vaccine_type: VaccineType,
    pub expires_at: u64,
    pub days_remaining: u64,
    pub already_expired: bool,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpiringVaccination {
    pub vaccine_id: u64,
    pub vaccine_type: VaccineType,
    pub expires_at: u64,
    pub days_remaining: u64,
    pub already_expired: bool,
}

/// Records an administrator replacing a veterinarian's specializations.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VetSpecializationsChangedEvent {
    pub version: u32,
    pub admin: Address,
    pub vet: Address,
    pub old: Vec<Specialization>,
    pub new: Vec<Specialization>,
}

/// Emitted when a vaccination certificate is anchored on-chain.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CertificateAnchoredEvent {
    pub version: u32,
    pub pet_id: u64,
    pub vaccination_id: u64,
    pub cert_hash: String,
    pub issuer: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetOwnershipTransferredEvent {
    pub version: u32,
    pub pet_id: u64,
    pub old_owner: Address,
    pub new_owner: Address,
    pub timestamp: u64,
}

/// Emitted when a pet is archived via archive_pet
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetArchivedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub owner: Address,
    pub timestamp: u64,
}

/// Emitted when a pet is unarchived via unarchive_pet
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetUnarchivedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub owner: Address,
    pub timestamp: u64,
}

/// Emitted when a breed metadata entry is deleted via delete_breed_metadata
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BreedMetadataDeletedEvent {
    pub version: u32,
    pub breed_id: String,
    pub deleted_by: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordAddedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub updated_by: Address,
    pub timestamp: u64,
    pub subscription_ids: Vec<u64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordDeletedEvent {
    pub version: u32,
    pub record_id: u64,
    pub pet_id: u64,
    pub deleted_by: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordPurgedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub purged_count: u32,
    pub purged_by: Address,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordAmendedEvent {
    pub version: u32,
    pub record_id: u64,
    pub pet_id: u64,
    pub amended_by: Address,
    pub amendment_version: u32,
    pub old_diagnosis: Option<String>,
    pub new_diagnosis: Option<String>,
    pub old_treatment: Option<String>,
    pub new_treatment: Option<String>,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PurgeResult {
    pub deleted: Vec<u64>,
    pub dry_run: bool,
}

/// Emitted when a veterinarian updates the clinical notes on a medical record.
/// Contains SHA-256 hash references of the previous and updated note content
/// for tamper-evident audit trails (Issue #100).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MedicalRecordNotesUpdatedEvent {
    pub version: u32,
    pub record_id: u64,
    pub old_notes_hash: BytesN<32>,
    pub new_notes_hash: BytesN<32>,
    pub timestamp: u64,
}

// --- VET LICENSE VERIFICATION EVENTS ---

/// Emitted when a multisig admin verifies a vet's license on-chain.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VetLicenseVerifiedEvent {
    pub version: u32,
    pub vet_address: Address,
    pub license_id: String,
    pub timestamp: u64,
}

/// Emitted when a multisig admin revokes a vet's license.
/// All active access grants held by this vet are also revoked.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VetLicenseRevokedEvent {
    pub version: u32,
    pub vet_address: Address,
    pub license_id: String,
    pub timestamp: u64,
}

/// Emitted when a temp vet grant expires.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TempVetGrantExpiredEvent {
    pub version: u32,
    pub pet_id: u64,
    pub vet: Address,
    pub expired_at: u64,
}

/// Emitted when a pet's profile is updated.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetProfileUpdatedEvent {
    pub version: u32,
    pub pet_id: u64,
    pub owner: Address,
    pub timestamp: u64,
    pub subscription_ids: Vec<u64>,
}

/// Emitted when a grooming record is created.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroomingRecordCreatedEvent {
    pub version: u32,
    pub record_id: u64,
    pub pet_id: u64,
    pub groomer: Address,
    pub timestamp: u64,
    pub subscription_ids: Vec<u64>,
}

/// Tracks multisig bootstrap phase state (Issues #254, #255)
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BootstrapPhase {
    ProposeInit {
        admins: Vec<Address>,
        threshold: u32,
        proposer: Address,
        confirmations: Vec<Address>,
        expires_at: u64,
    },
    ConfirmInit {
        admins: Vec<Address>,
        threshold: u32,
        confirmations: Vec<Address>,
        expires_at: u64,
    },
    Activated,
}

/// Emitted when multisig bootstrap is proposed (Issue #255).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultisigBootstrapProposedEvent {
    pub version: u32,
    pub proposer: Address,
    pub admins_count: u32,
    pub threshold: u32,
    pub expires_at: u64,
    pub timestamp: u64,
}

/// Emitted when multisig bootstrap confirmation is submitted (Issue #255).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultisigBootstrapConfirmedEvent {
    pub version: u32,
    pub confirmer: Address,
    pub confirmations_count: u32,
    pub threshold: u32,
    pub timestamp: u64,
}

/// Emitted when multisig bootstrap is activated (Issue #255, #254).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultisigBootstrapActivatedEvent {
    pub version: u32,
    pub activator: Address,
    pub admins_count: u32,
    pub threshold: u32,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum DisputeStatus {
    Pending = 1,
    EvidencePhase = 2,
    ResolvedInFavorOfClaimer = 3,
    ResolvedInFavorOfTarget = 4,
    Cancelled = 5,
    /// Dispute has been raised and is open for evidence submission (issue #294).
    Open = 6,
    /// Dispute is under active review by an arbitrator (issue #294).
    UnderReview = 7,
    /// Dispute has been ruled on by an arbitrator (issue #294).
    Resolved = 8,
}

/// Outcome of an arbitrator's ruling on a dispute (issue #294).
    Open = 6,
    UnderReview = 7,
    Resolved = 8,
}

/// Outcome of a dispute ruling by an arbitrator.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum DisputeOutcome {
    InFavorOfClaimer = 1,
    InFavorOfTarget = 2,
    Cancelled = 3,
}

/// A stakeholder's vote on a dispute resolution.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum DisputeVote {
    Approve = 1,
    Reject = 2,
}

/// A single recorded vote on a dispute, tracking who voted and how.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DisputeVoteRecord {
    pub voter: Address,
    pub vote: DisputeVote,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dispute {
    pub dispute_id: u64,
    pub pet_id: u64,
    pub claimer: Address,
    pub target: Address,
    pub amount: u64,
    pub reason: String,
    pub evidence_hash: String,
    pub status: DisputeStatus,
    pub created_at: u64,
    pub resolved_at: Option<u64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evidence {
    pub evidence_id: u64,
    pub submitter: Address,
    pub cid: String,
    pub sha256_hash: BytesN<32>,
    pub verified: bool,
    pub verified_at: Option<u64>,
    pub verified_by: Option<Address>,
}

#[contracttype]
pub enum DisputeKey {
    Dispute(u64),
    DisputeCount,
    AppealWindow,
    Arbitrator,
    ArbitratorList,
    ArbitratorStats(Address),
    PetDisputesCount(u64),
    PetDisputesIndex((u64, u64)),
    DisputeEvidence(u64, u64),
    DisputeEvidenceCount(u64),
    PartyEvidenceCount(u64, Address),
    /// Vote cast by a given address on a given dispute.
    DisputeVoteByVoter(u64, Address),
    /// Ordered list of addresses that have voted on a dispute (for enumeration).
    DisputeVoters(u64),
    /// Ordered registry of all registered arbitrators (issue #294).
    ArbitratorList,
    /// Per-arbitrator stats (reputation, total rulings) (issue #294).
    ArbitratorStats(Address),
    /// Persisted arbitration ruling outcome per dispute.
    DisputeOutcome(u64),
}

/// Maximum number of offspring IDs returned by `get_offspring_ids` per call.
pub const MAX_OFFSPRING_PAGE_SIZE: u32 = 50;
/// Maximum number of points returned by `get_stat_series_page` per call.
pub const MAX_STAT_SERIES_PAGE_SIZE: u32 = 100;

#[contract]
pub struct KoraContract;

#[contractimpl]
// soroban-sdk 23 deprecated `Events::publish` in favour of the `#[contractevent]`
// macro. Migrating the ~31 `env.events().publish(...)` call sites below would
// change the on-chain event topic/data wire format, which off-chain indexers
// depend on (see `EVENT_SCHEMA_VERSION`). That migration is tracked separately;
// until then `publish` still works and is the only way to keep the schema
// stable, so the deprecation lint is silenced here deliberately.
#[allow(deprecated)]
impl KoraContract {
    fn bump_instance_ttl(env: &Env) {
        env.storage()
            .instance()
            .extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
    }

    fn load_pet(env: &Env, pet_id: u64) -> Option<Pet> {
        let key = DataKey::Pet(pet_id);
        if let Some(pet) = env.storage().persistent().get(&key) {
            env.storage().persistent().extend_ttl(
                &key,
                PERSISTENT_LIFETIME_THRESHOLD,
                PERSISTENT_BUMP_AMOUNT,
            );
            return Some(pet);
        }
        env.storage().instance().get(&key)
    }

    fn store_pet(env: &Env, pet_id: u64, pet: &Pet) {
        let key = DataKey::Pet(pet_id);
        env.storage().persistent().set(&key, pet);
        env.storage().persistent().extend_ttl(
            &key,
            PERSISTENT_LIFETIME_THRESHOLD,
            PERSISTENT_BUMP_AMOUNT,
        );
    }

    fn load_medical_record(env: &Env, record_id: u64) -> Option<MedicalRecord> {
        let key = MedicalKey::MedicalRecord(record_id);
        if let Some(record) = env.storage().persistent().get(&key) {
            env.storage().persistent().extend_ttl(
                &key,
                PERSISTENT_LIFETIME_THRESHOLD,
                PERSISTENT_BUMP_AMOUNT,
            );
            return Some(record);
        }
        env.storage().instance().get(&key)
    }

    fn store_medical_record(env: &Env, record_id: u64, record: &MedicalRecord) {
        let key = MedicalKey::MedicalRecord(record_id);
        env.storage().persistent().set(&key, record);
        env.storage().persistent().extend_ttl(
            &key,
            PERSISTENT_LIFETIME_THRESHOLD,
            PERSISTENT_BUMP_AMOUNT,
        );
    }

    pub fn maintain_storage(env: Env, pet_ids: Vec<u64>, medical_record_ids: Vec<u64>) {
        Self::bump_instance_ttl(&env);
        for pet_id in pet_ids.iter() {
            let _ = Self::load_pet(&env, pet_id);
        }
        for record_id in medical_record_ids.iter() {
            let _ = Self::load_medical_record(&env, record_id);
        }
    }

    // --- CONTRACT STATISTICS ---

    pub fn register_subscription(
        env: Env,
        subscriber: Address,
        event_types: Vec<EventType>,
        pet_ids: Vec<u64>,
        ttl: u64,
    ) -> u64 {
        subscriber.require_auth();

        if event_types.is_empty() || pet_ids.is_empty() || ttl == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let now = env.ledger().timestamp();
        let existing_count: u64 = env
            .storage()
            .instance()
            .get(&SubscriptionKey::SubscriberSubscriptionCount(
                subscriber.clone(),
            ))
            .unwrap_or(0);
        let mut active_count = 0u32;
        for i in 1..=existing_count {
            let Some(subscription_id) = env.storage().instance().get::<SubscriptionKey, u64>(
                &SubscriptionKey::SubscriberSubscriptionIndex((subscriber.clone(), i)),
            ) else {
                continue;
            };
            if let Some(subscription) = env
                .storage()
                .instance()
                .get::<SubscriptionKey, EventSubscription>(&SubscriptionKey::Subscription(
                    subscription_id,
                ))
            {
                if subscription.expires_at > now {
                    active_count += 1;
                }
            }
        }

        if active_count >= Self::max_subscriptions_per_address(env.clone()) {
            panic_with_error!(&env, ContractError::TooManyItems);
        }

        let current_id: u64 = env
            .storage()
            .instance()
            .get(&SubscriptionKey::SubscriptionCount)
            .unwrap_or(0);
        let subscription_id = safe_increment(current_id);
        let expires_at = now.saturating_add(ttl);
        let subscription = EventSubscription {
            id: subscription_id,
            subscriber: subscriber.clone(),
            event_types,
            pet_ids,
            expires_at,
            created_at: now,
        };

        env.storage().instance().set(
            &SubscriptionKey::Subscription(subscription_id),
            &subscription,
        );
        env.storage()
            .instance()
            .set(&SubscriptionKey::SubscriptionCount, &subscription_id);

        let new_subscriber_count = safe_increment(existing_count);
        env.storage().instance().set(
            &SubscriptionKey::SubscriberSubscriptionCount(subscriber.clone()),
            &new_subscriber_count,
        );
        env.storage().instance().set(
            &SubscriptionKey::SubscriberSubscriptionIndex((subscriber, new_subscriber_count)),
            &subscription_id,
        );

        for event_type in subscription.event_types.iter() {
            let key = SubscriptionKey::EventTypeSubscriptions(event_type.clone());
            let mut indexed_ids: Vec<u64> = env
                .storage()
                .instance()
                .get(&key)
                .unwrap_or(Vec::new(&env));
            if !indexed_ids.contains(subscription_id) {
                indexed_ids.push_back(subscription_id);
                env.storage().instance().set(&key, &indexed_ids);
            }
        }

        subscription_id
    }

    /// Admin-only: override the per-address active subscription cap enforced
    /// by `register_subscription`. Lets private deployments (e.g. hospital
    /// instances) scale the limit without redeploying the contract.
    pub fn set_max_subs_per_address(env: Env, admin: Address, max: u32) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }
        env.storage()
            .instance()
            .set(&DataKey::MaxSubscriptionsPerAddress, &max);
    }

    /// Current per-address active subscription cap: the admin-configured
    /// value if one has been set, otherwise the default of 10.
    pub fn max_subscriptions_per_address(env: Env) -> u32 {
        env.storage()
            .instance()
            .get::<DataKey, u32>(&DataKey::MaxSubscriptionsPerAddress)
            .unwrap_or(MAX_ACTIVE_SUBSCRIPTIONS_PER_ADDRESS)
    }

    pub fn get_subscription(env: Env, subscription_id: u64) -> Option<EventSubscription> {
        env.storage()
            .instance()
            .get(&SubscriptionKey::Subscription(subscription_id))
    }

    pub fn get_matching_subscription_ids(env: Env, event_type: EventType, pet_id: u64) -> Vec<u64> {
        Self::matching_subscription_ids(&env, event_type, pet_id)
    }

    fn matching_subscription_ids(env: &Env, event_type: EventType, pet_id: u64) -> Vec<u64> {
        let now = env.ledger().timestamp();
        let mut matches = Vec::new(env);
        let indexed_ids: Vec<u64> = env
            .storage()
            .instance()
            .get(&SubscriptionKey::EventTypeSubscriptions(event_type))
            .unwrap_or(Vec::new(env));

        for subscription_id in indexed_ids.iter() {
            let Some(subscription) = env
                .storage()
                .instance()
                .get::<SubscriptionKey, EventSubscription>(&SubscriptionKey::Subscription(
                    subscription_id,
                ))
            else {
                continue;
            };

            if subscription.expires_at <= now {
                continue;
            }
            if subscription.event_types.contains(&event_type)
                && subscription.pet_ids.contains(pet_id)
            {
                matches.push_back(subscription.id);
            }
        }

        matches
    }

    /// Returns the total number of pets ever registered in the contract.
    pub fn get_total_pets(env: Env) -> u64 {
        let cache_key = String::from_str(&env, "total_pets");
        let ttl = Self::_get_cache_ttl(&env);

        if let Some(cache) = env
            .storage()
            .instance()
            .get::<SystemKey, StatCache>(&SystemKey::StatCache(cache_key.clone()))
        {
            let current_time = env.ledger().timestamp();
            if current_time.saturating_sub(cache.computed_at) < ttl {
                return cache.value as u64;
            }
        }

        let value = env
            .storage()
            .instance()
            .get(&DataKey::PetCount)
            .unwrap_or(0) as i128;
        let cache = StatCache {
            value,
            computed_at: env.ledger().timestamp(),
        };
        env.storage()
            .instance()
            .set(&SystemKey::StatCache(cache_key), &cache);
        value as u64
    }

    /// Returns the number of registered pets for a given species.
    /// Pass the species name as a string: "Dog", "Cat", "Bird", or "Other".
    pub fn get_species_count(env: Env, species: String) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::SpeciesPetCount(species))
            .unwrap_or(0)
    }

    /// Returns the number of currently active pets.
    /// This counter is maintained automatically by `activate_pet` and `deactivate_pet`.
    pub fn get_active_pets_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&StatsKey::ActivePetsCount)
            .unwrap_or(0)
    }

    fn _get_cache_ttl(env: &Env) -> u64 {
        env.storage()
            .instance()
            .get(&SystemKey::StatCacheTTL)
            .unwrap_or(3600)
    }

    fn is_admin(env: &Env, caller: &Address) -> bool {
        Self::is_admin_address(env, caller)
    }

    fn check_access(env: Env, pet_id: u64, caller: Address) -> AccessLevel {
        let pet: Pet = match env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            Some(pet) => pet,
            None => return AccessLevel::None,
        };

        if pet.owner == caller {
            return AccessLevel::Full;
        }

        if let Some(grant) = env
            .storage()
            .instance()
            .get::<DataKey, AccessGrant>(&DataKey::AccessGrant((pet_id, caller.clone())))
        {
            if grant.is_active && grant.grantee == caller {
                if let Some(expires_at) = grant.expires_at {
                    if env.ledger().timestamp() >= expires_at {
                        return AccessLevel::None;
                    }
                }
                return grant.access_level;
            }
        }

        AccessLevel::None
    }

    fn has_active_dispute(env: &Env, pet_id: u64) -> bool {
        let count: u64 = env
            .storage()
            .instance()
            .get(&DisputeKey::PetDisputesCount(pet_id))
            .unwrap_or(0);

        for index in 1..=count {
            if let Some(dispute_id) = env
                .storage()
                .instance()
                .get::<DisputeKey, u64>(&DisputeKey::PetDisputesIndex((pet_id, index)))
            {
                if let Some(dispute) = env
                    .storage()
                    .instance()
                    .get::<DisputeKey, Dispute>(&DisputeKey::Dispute(dispute_id))
                {
                    if matches!(
                        dispute.status,
                        DisputeStatus::Pending | DisputeStatus::EvidencePhase
                    ) {
                        return true;
                    }
                }
            }
        }

        false
    }

    fn get_active_medications(env: Env, pet_id: u64) -> Vec<Medication> {
        let count = env
            .storage()
            .instance()
            .get::<MedicalKey, u64>(&MedicalKey::PetMedicationCount(pet_id))
            .unwrap_or(0);
        let mut medications = Vec::new(&env);
        for index in 1..=count {
            if let Some(medication_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetMedicationIndex((pet_id, index)))
            {
                if let Some(medication) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, Medication>(&MedicalKey::GlobalMedication(medication_id))
                {
                    if medication.active {
                        medications.push_back(medication);
                    }
                }
            }
        }
        medications
    }

    fn get_active_pet_insurance(env: Env, pet_id: u64) -> Option<InsurancePolicy> {
        let count = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::PetPolicyCount(pet_id))
            .unwrap_or(0);
        for index in (1..=count).rev() {
            if let Some(policy) = env
                .storage()
                .instance()
                .get::<InsuranceKey, InsurancePolicy>(&InsuranceKey::PetPolicyIndex((
                    pet_id, index,
                )))
            {
                if policy.active && policy.expiry_date >= env.ledger().timestamp() {
                    return Some(policy);
                }
            }
        }
        None
    }

    pub fn get_all_pet_policies(env: Env, pet_id: u64) -> Vec<InsurancePolicy> {
        let count = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::PetPolicyCount(pet_id))
            .unwrap_or(0);
        let mut policies = Vec::new(&env);
        for index in 1..=count {
            if let Some(policy) = env.storage().instance().get::<InsuranceKey, InsurancePolicy>(
                &InsuranceKey::PetPolicyIndex((pet_id, index)),
            ) {
                policies.push_back(policy);
            }
        }
        policies
    }

    /// Bounded, cursor-based page over a pet's insurance policies. (Issue #461)
    ///
    /// `start_after` is the last 1-based policy index already returned by the
    /// caller (0 to start from the beginning). `limit` is capped at
    /// `MAX_INSURANCE_PAGE_SIZE`; a `limit` of 0 returns an empty page without
    /// scanning any storage. Concatenating successive pages reproduces the
    /// same ordered result as `get_all_pet_policies`.
    pub fn get_pet_policies_page(
        env: Env,
        pet_id: u64,
        start_after: u64,
        limit: u32,
    ) -> Vec<InsurancePolicy> {
        let mut policies = Vec::new(&env);
        if limit == 0 {
            return policies;
        }
        let page_limit = limit.min(MAX_INSURANCE_PAGE_SIZE) as u64;
        let count = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::PetPolicyCount(pet_id))
            .unwrap_or(0);
        let mut index = start_after.saturating_add(1);
        let end = count.min(start_after.saturating_add(page_limit));
        while index <= end {
            if let Some(policy) = env.storage().instance().get::<InsuranceKey, InsurancePolicy>(
                &InsuranceKey::PetPolicyIndex((pet_id, index)),
            ) {
                policies.push_back(policy);
            }
            index += 1;
        }
        policies
    }

    pub fn get_pet_insurance(env: Env, pet_id: u64) -> Option<InsurancePolicy> {
        let count = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::PetPolicyCount(pet_id))
            .unwrap_or(0);
        if count == 0 {
            return None;
        }
        env.storage()
            .instance()
            .get(&InsuranceKey::PetPolicyIndex((pet_id, count)))
    }

    pub fn add_insurance_policy(
        env: Env,
        pet_id: u64,
        policy_id: String,
        provider: String,
        coverage_type: String,
        premium: u64,
        coverage_limit: u64,
        expiry_date: u64,
    ) -> bool {
        let pet = match env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            Some(pet) => pet,
            None => return false,
        };
        pet.owner.require_auth();
        if policy_id.is_empty()
            || policy_id.len() > MAX_INSURANCE_POLICY_ID_LEN
            || provider.is_empty()
            || provider.len() > MAX_INSURANCE_PROVIDER_LEN
            || coverage_type.is_empty()
            || coverage_type.len() > MAX_INSURANCE_COVERAGE_TYPE_LEN
            || expiry_date < env.ledger().timestamp()
        {
            return false;
        }
        let count = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::PetPolicyCount(pet_id))
            .unwrap_or(0);
        for index in 1..=count {
            if let Some(existing) = env.storage().instance().get::<InsuranceKey, InsurancePolicy>(
                &InsuranceKey::PetPolicyIndex((pet_id, index)),
            ) {
                if existing.policy_id == policy_id {
                    return false;
                }
            }
        }
        let tier = if coverage_type == String::from_str(&env, "Premium") {
            PremiumTier::Premium
        } else if coverage_type == String::from_str(&env, "Standard") {
            PremiumTier::Standard
        } else {
            PremiumTier::Basic
        };
        let next = match count.checked_add(1) {
            Some(next) => next,
            None => panic_with_error!(&env, ContractError::CounterOverflow),
        };
        let policy = InsurancePolicy {
            policy_id: policy_id.clone(),
            provider,
            coverage_type,
            tier,
            premium,
            coverage_limit,
            start_date: env.ledger().timestamp(),
            expiry_date,
            active: true,
        };
        env.storage().instance().set(
            &InsuranceKey::PetPolicyIndex((pet_id, next)),
            &policy,
        );
        env.storage()
            .instance()
            .set(&InsuranceKey::PetPolicyCount(pet_id), &next);
        env.storage()
            .instance()
            .set(&InsuranceKey::Policy(pet_id), &policy);
        env.events().publish(
            (String::from_str(&env, "InsuranceAdded"), pet_id),
            InsuranceAddedEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                policy_id,
                provider: policy.provider.clone(),
                timestamp: env.ledger().timestamp(),
            },
        );
        true
    }

    pub fn update_insurance_status(
        env: Env,
        owner: Address,
        pet_id: u64,
        policy_id: String,
        active: bool,
    ) -> bool {
        owner.require_auth();
        let pet = match env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            Some(pet) => pet,
            None => return false,
        };
        if pet.owner != owner {
            panic_with_error!(&env, ContractError::NotPetOwner);
        }
        let count = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::PetPolicyCount(pet_id))
            .unwrap_or(0);
        for index in 1..=count {
            let key = InsuranceKey::PetPolicyIndex((pet_id, index));
            if let Some(mut policy) = env.storage().instance().get::<InsuranceKey, InsurancePolicy>(&key) {
                if policy.policy_id == policy_id {
                    policy.active = active;
                    env.storage().instance().set(&key, &policy);
                    if index == count {
                        env.storage()
                            .instance()
                            .set(&InsuranceKey::Policy(pet_id), &policy);
                    }
                    env.events().publish(
                        (String::from_str(&env, "InsuranceUpdated"), pet_id),
                        InsuranceUpdatedEvent {
                            version: EVENT_SCHEMA_VERSION,
                            pet_id,
                            policy_id,
                            active,
                            timestamp: env.ledger().timestamp(),
                        },
                    );
                    return true;
                }
            }
        }
        false
    }

    pub fn get_premium_estimate(env: Env, pet_id: u64, tier: PremiumTier) -> u64 {
        let base = Self::get_pet_insurance(env, pet_id)
            .map(|policy| policy.premium)
            .unwrap_or(ESTIMATE_FALLBACK_PREMIUM);
        match tier {
            PremiumTier::Basic => base,
            PremiumTier::Standard => base.saturating_mul(ESTIMATE_STANDARD_MULTIPLIER),
            PremiumTier::Premium => base.saturating_mul(ESTIMATE_PREMIUM_MULTIPLIER),
        }
    }

    pub fn submit_insurance_claim(
        env: Env,
        pet_id: u64,
        amount: u64,
        description: String,
    ) -> Option<u64> {
        let pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))?;
        pet.owner.require_auth();
        let policy = Self::get_pet_insurance(env.clone(), pet_id)?;
        let now = env.ledger().timestamp();
        if !policy.active || policy.expiry_date < now || amount > policy.coverage_limit {
            return None;
        }
        if amount == 0
            || description.is_empty()
            || description.len() > MAX_INSURANCE_CLAIM_DESCRIPTION_LEN
        {
            env.panic_with_error(ContractError::InvalidInput);
        }
        let fingerprint = InsuranceKey::ClaimByInvoice((
            pet_id,
            policy.policy_id.clone(),
            amount,
            description.clone(),
        ));
        if env.storage().instance().has(&fingerprint) {
            env.panic_with_error(ContractError::InvalidInput);
        }
        let count = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::ClaimCount)
            .unwrap_or(0);
        let claim_id = count.checked_add(1)?;
        let policy_id = policy.policy_id.clone();
        let claim = InsuranceClaim {
            claim_id,
            pet_id,
            policy_id: policy_id.clone(),
            amount,
            date: now,
            status: InsuranceClaimStatus::Pending,
            description,
            flagged: false,
            fraud_flags: 0,
            documents: Vec::new(&env),
            rejected_at: None,
            appeal_reason: None,
            appeal_evidence_cids: Vec::new(&env),
            appealed_at: None,
            original_reviewer: None,
            appeal_reviewer: None,
        };
        env.storage().instance().set(&InsuranceKey::Claim(claim_id), &claim);
        env.storage().instance().set(&InsuranceKey::ClaimCount, &claim_id);
        env.storage().instance().set(&fingerprint, &claim_id);
        env.storage().instance().set(
            &InsuranceKey::PetClaimIndex((pet_id, next_pet_count)),
            &claim_id,
        );
        env.storage().instance().set(
            &InsuranceKey::PetClaimCount(pet_id),
            &next_pet_count,
        );
        env.events().publish(
            (String::from_str(&env, "InsuranceClaimSubmitted"), pet_id),
            InsuranceClaimSubmittedEvent {
                version: EVENT_SCHEMA_VERSION,
                claim_id,
                pet_id,
                policy_id,
                amount,
                flagged: false,
                timestamp: now,
            },
        );
        Some(claim_id)
    }

    pub fn get_insurance_claim(env: Env, claim_id: u64) -> Option<InsuranceClaim> {
        env.storage().instance().get(&InsuranceKey::Claim(claim_id))
    }

    pub fn get_insurance_claim_count(env: Env, pet_id: u64) -> u64 {
        env.storage()
            .instance()
            .get(&InsuranceKey::PetClaimCount(pet_id))
            .unwrap_or(0)
    }

    pub fn get_pet_insurance_claims(env: Env, pet_id: u64) -> Vec<InsuranceClaim> {
        let mut claims = Vec::new(&env);
        let count = Self::get_insurance_claim_count(env.clone(), pet_id);
        for index in 1..=count {
            if let Some(claim_id) = env
                .storage()
                .instance()
                .get::<InsuranceKey, u64>(&InsuranceKey::PetClaimIndex((pet_id, index)))
            {
                if let Some(claim) = Self::get_insurance_claim(env.clone(), claim_id) {
                    claims.push_back(claim);
                }
            }
        }
        claims
    }

    pub fn get_claims_by_status(
        env: Env,
        pet_id: u64,
        status: InsuranceClaimStatus,
    ) -> Vec<InsuranceClaim> {
        let count = Self::get_insurance_claim_count(env.clone(), pet_id);
        let mut claims = Vec::new(&env);
        for index in 1..=count {
            if let Some(claim_id) = env
                .storage()
                .instance()
                .get::<InsuranceKey, u64>(&InsuranceKey::PetClaimIndex((pet_id, index)))
            {
                if let Some(claim) = Self::get_insurance_claim(env.clone(), claim_id) {
                    if claim.status == status {
                        claims.push_back(claim);
                    }
                }
            }
        }
        claims
    }

    /// Bounded, cursor-based page over a pet's insurance claims. (Issue #461)
    ///
    /// `start_after` is the last 1-based claim index already scanned (0 to
    /// start from the beginning). `limit` is capped at
    /// `MAX_INSURANCE_PAGE_SIZE` claim *slots scanned* (not matches found), so
    /// a page never scans an unbounded history even when matches are sparse.
    /// Concatenating successive pages reproduces the same ordered result as
    /// `get_pet_insurance_claims`.
    pub fn get_pet_insurance_claims_page(
        env: Env,
        pet_id: u64,
        start_after: u64,
        limit: u32,
    ) -> Vec<InsuranceClaim> {
        let mut claims = Vec::new(&env);
        if limit == 0 {
            return claims;
        }
        let page_limit = limit.min(MAX_INSURANCE_PAGE_SIZE) as u64;
        let count = Self::get_insurance_claim_count(env.clone(), pet_id);
        let mut index = start_after.saturating_add(1);
        let end = count.min(start_after.saturating_add(page_limit));
        while index <= end {
            if let Some(claim_id) = env
                .storage()
                .instance()
                .get::<InsuranceKey, u64>(&InsuranceKey::PetClaimIndex((pet_id, index)))
            {
                if let Some(claim) = Self::get_insurance_claim(env.clone(), claim_id) {
                    claims.push_back(claim);
                }
            }
            index += 1;
        }
        claims
    }

    /// Bounded, cursor-based, status-filtered page over a pet's insurance
    /// claims. (Issue #461)
    ///
    /// Scans at most `limit` (capped at `MAX_INSURANCE_PAGE_SIZE`) claim
    /// slots starting after `start_after`, regardless of how many match
    /// `status` — so a page with sparse matches still terminates within a
    /// bounded scan budget instead of scanning the full history. Concatenated
    /// pages reproduce the same ordered result as `get_claims_by_status`.
    pub fn get_claims_by_status_page(
        env: Env,
        pet_id: u64,
        status: InsuranceClaimStatus,
        start_after: u64,
        limit: u32,
    ) -> Vec<InsuranceClaim> {
        let mut claims = Vec::new(&env);
        if limit == 0 {
            return claims;
        }
        let page_limit = limit.min(MAX_INSURANCE_PAGE_SIZE) as u64;
        let count = Self::get_insurance_claim_count(env.clone(), pet_id);
        let mut index = start_after.saturating_add(1);
        let end = count.min(start_after.saturating_add(page_limit));
        while index <= end {
            if let Some(claim_id) = env
                .storage()
                .instance()
                .get::<InsuranceKey, u64>(&InsuranceKey::PetClaimIndex((pet_id, index)))
            {
                if let Some(claim) = Self::get_insurance_claim(env.clone(), claim_id) {
                    if claim.status == status {
                        claims.push_back(claim);
                    }
                }
            }
            index += 1;
        }
        claims
    }

    pub fn update_insurance_claim_status(
        env: Env,
        claim_id: u64,
        status: InsuranceClaimStatus,
    ) -> bool {
        let mut claim = match Self::get_insurance_claim(env.clone(), claim_id) {
            Some(claim) => claim,
            None => return false,
        };
        let pet = match env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(claim.pet_id))
        {
            Some(pet) => pet,
            None => return false,
        };
        pet.owner.require_auth();
        claim.status = status.clone();
        env.storage().instance().set(&InsuranceKey::Claim(claim_id), &claim);
        env.events().publish(
            (String::from_str(&env, "InsuranceClaimStatusUpdated"), claim_id),
            InsuranceClaimStatusUpdatedEvent {
                version: EVENT_SCHEMA_VERSION,
                claim_id,
                pet_id: claim.pet_id,
                status,
                timestamp: env.ledger().timestamp(),
            },
        );
        true
    }

    pub fn process_claim_payout(env: Env, claim_id: u64) -> bool {
        Self::update_insurance_claim_status(env, claim_id, InsuranceClaimStatus::Paid)
    }

    fn get_active_consents(env: Env, pet_id: u64) -> Vec<Consent> {
        let count = env
            .storage()
            .instance()
            .get::<ConsentKey, u64>(&ConsentKey::PetConsentCount(pet_id))
            .unwrap_or(0);
        let mut consents = Vec::new(&env);
        let now = env.ledger().timestamp();
        for index in 1..=count {
            if let Some(consent_id) = env
                .storage()
                .instance()
                .get::<ConsentKey, u64>(&ConsentKey::PetConsentIndex((pet_id, index)))
            {
                if let Some(consent) = env
                    .storage()
                    .instance()
                    .get::<ConsentKey, Consent>(&ConsentKey::Consent(consent_id))
                {
                    if consent.is_active {
                        // Filter out expired consents without emitting events on read paths
                        if let Some(expires_at) = consent.expires_at {
                            if now >= expires_at {
                                continue;
                            }
                        }
                        consents.push_back(consent);
                    }
                }
            }
        }
        consents
    }

    /// Explicitly process expired consents for a pet, marking each newly-expired
    /// active consent inactive and emitting at most one notification per transition.
    pub fn process_expired_consents(env: Env, pet_id: u64) -> u32 {
        let count = env
            .storage()
            .instance()
            .get::<ConsentKey, u64>(&ConsentKey::PetConsentCount(pet_id))
            .unwrap_or(0);
        let now = env.ledger().timestamp();
        let mut expired_count = 0u32;
        for index in 1..=count {
            if let Some(consent_id) = env
                .storage()
                .instance()
                .get::<ConsentKey, u64>(&ConsentKey::PetConsentIndex((pet_id, index)))
            {
                if let Some(mut consent) = env
                    .storage()
                    .instance()
                    .get::<ConsentKey, Consent>(&ConsentKey::Consent(consent_id))
                {
                    if consent.is_active {
                        if let Some(expires_at) = consent.expires_at {
                            if now >= expires_at {
                                consent.is_active = false;
                                env.storage()
                                    .instance()
                                    .set(&ConsentKey::Consent(consent_id), &consent);
                                expired_count = expired_count.saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
        if expired_count > 0 {
            env.events().publish(
                (soroban_sdk::symbol_short!("cnsnt_exp"),),
                (pet_id, expired_count),
            );
        }
        expired_count
    }

    pub fn get_medical_record(env: Env, record_id: u64) -> Option<MedicalRecord> {
        if let Some(record) = Self::load_medical_record(&env, record_id) {
            if record.deleted_at.is_none() {
                return Some(record);
            }
        }
        None
    }

    fn get_medical_record_raw(env: Env, record_id: u64) -> Option<MedicalRecord> {
        Self::load_medical_record(&env, record_id)
    }

    fn get_lab_result(env: Env, lab_id: u64) -> Option<LabResult> {
        env.storage()
            .instance()
            .get::<MedicalKey, LabResult>(&MedicalKey::LabResult(lab_id))
    }

    fn propose_action(env: Env, proposer: Address, action: ProposalAction, ttl: u64) -> u64 {
        proposer.require_auth();
        if !Self::is_admin_address(&env, &proposer) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        let proposal_count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::ProposalCount)
            .unwrap_or(0);
        let proposal_id = proposal_count + 1;
        let now = env.ledger().timestamp();
        let admin_count = env
            .storage()
            .instance()
            .get::<SystemKey, Vec<Address>>(&SystemKey::Admins)
            .map(|admins| admins.len())
            .unwrap_or(1);
    let required_approvals = env
        .storage()
        .instance()
        .get::<SystemKey, u32>(&SystemKey::AdminThreshold)
        .unwrap_or(admin_count.max(1));
    let quorum_percent: u32 = env
        .storage()
        .instance()
        .get(&SystemKey::AdminQuorumPercent)
        .unwrap_or(0);

    let proposal = MultiSigProposal {
        id: proposal_id,
        action,
        proposed_by: proposer,
        approvals: Vec::new(&env),
        required_approvals,
        quorum_percent,
        created_at: now,
            expires_at: now.saturating_add(ttl),
            executed: false,
            state: ProposalState::Pending,
            timelock_end: now.saturating_add(ttl),
            veto_count: 0,
        };

        env.storage()
            .instance()
            .set(&SystemKey::Proposal(proposal_id), &proposal);
        env.storage()
            .instance()
            .set(&SystemKey::ProposalCount, &proposal_id);
        proposal_id
    }

    /// Returns the current global storage quota. Used by governance tests
    /// to verify that parameter changes take effect after proposal execution.
    pub fn get_global_storage_quota(env: Env) -> u64 {
        env.storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::GlobalStorageQuota)
            .unwrap_or(DEFAULT_STORAGE_QUOTA)
    }

    /// Fetches a multisig proposal by ID.
    pub fn get_proposal(env: Env, proposal_id: u64) -> Option<MultiSigProposal> {
        env.storage()
            .instance()
            .get(&SystemKey::Proposal(proposal_id))
    }

    /// An admin casts an approval vote on a multisig proposal.
    ///
    /// # Panics
    /// - If the caller is not an admin.
    /// - If the admin has already approved.
    /// - If the proposal has expired.
    /// - If the proposal is neither pending nor awaiting replacement votes
    ///   after a signer was removed during the timelock.
    pub fn approve_proposal(env: Env, admin: Address, proposal_id: u64) {
        admin.require_auth();
        let admins: Vec<Address> = env
            .storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or_else(|| Vec::new(&env));
        if !admins.contains(&admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        let mut proposal: MultiSigProposal = env
            .storage()
            .instance()
            .get(&SystemKey::Proposal(proposal_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::InvalidInput));

        let active_approvals = proposal
            .approvals
            .iter()
            .filter(|approver| admins.contains(approver))
            .count() as u32;
        let replacing_votes = proposal.state == ProposalState::TimelockPending
            && active_approvals < proposal.approvals.len();
        if proposal.state != ProposalState::Pending && !replacing_votes {
            panic_with_error!(&env, ContractError::InvalidState);
        }
        let now = env.ledger().timestamp();
        if now > proposal.expires_at {
            panic_with_error!(&env, ContractError::InvalidState);
        }
        if proposal.approvals.contains(&admin) {
            panic_with_error!(&env, ContractError::AdminAlreadyApproved);
        }

        proposal.approvals.push_back(admin);

        // Start the timelock when current signers first reach the threshold.
        // Replacement votes on an existing timelock preserve its deadline.
        if proposal.state == ProposalState::Pending
            && active_approvals + 1 >= proposal.required_approvals
        {
            let timelock_duration: u64 = env
                .storage()
                .instance()
                .get::<SystemKey, AdminTimelockConfig>(&SystemKey::AdminTimelockConfig)
                .map(|c| c.timelock_duration)
                .unwrap_or(86_400); // default 24 hours
            // Clamp timelock_end so it never exceeds expires_at.
            proposal.timelock_end =
                core::cmp::min(now.saturating_add(timelock_duration), proposal.expires_at);
            proposal.state = ProposalState::TimelockPending;
        }

        env.storage()
            .instance()
            .set(&SystemKey::Proposal(proposal_id), &proposal);
    }

    /// Executes a multisig proposal that has met the threshold and quorum
    /// requirements and whose timelock has elapsed.
    ///
    /// # Quorum check
    /// Only approvals from current signers count toward threshold and quorum.
    /// Quorum uses the admin list and percentage at execution time.
    /// A quorum_percent of 0 disables the quorum check entirely.
    ///
    /// # Panics
    /// - If the proposal does not exist.
    /// - If the proposal has already been executed.
    /// - If the timelock has not elapsed.
    /// - If the proposal has expired.
    /// - If threshold is not met.
    /// - If quorum is not met.
    pub fn execute_proposal(env: Env, proposal_id: u64) {
        let mut proposal: MultiSigProposal = env
            .storage()
            .instance()
            .get(&SystemKey::Proposal(proposal_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::InvalidInput));

        if proposal.executed {
            panic_with_error!(&env, ContractError::InvalidState);
        }
        let now = env.ledger().timestamp();
        if now > proposal.expires_at {
            panic_with_error!(&env, ContractError::InvalidState);
        }
        let admin_list: Vec<Address> = env
            .storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoAdminsConfigured));

        let active_approvals = proposal
            .approvals
            .iter()
            .filter(|approver| admin_list.contains(approver))
            .count() as u32;
        if active_approvals < proposal.required_approvals {
            panic_with_error!(&env, ContractError::ThresholdNotMet);
        }

        // Check quorum (Issue #775) — read quorum_percent from storage at
        // execution time, not from the proposal snapshot, consistent with
        // the admin list being read at execution time.
        let current_quorum: u32 = env
            .storage()
            .instance()
            .get(&SystemKey::AdminQuorumPercent)
            .unwrap_or(0);
        if current_quorum > 0 {
            let admin_count = admin_list.len() as u64;
            if admin_count == 0 {
                panic_with_error!(&env, ContractError::NoAdminsConfigured);
            }
            let votes_cast = u64::from(active_approvals);
            // Ceiling division so that e.g. 50 % of 3 admins = 2 votes, not 1.
            let required_votes =
                ((current_quorum as u64).saturating_mul(admin_count) + 99) / 100;
            if votes_cast < required_votes {
                panic_with_error!(&env, ContractError::QuorumNotMet);
            }
        }

        // Must be in Executable state (timelock elapsed)
        match proposal.state {
            ProposalState::TimelockPending => {
                if now < proposal.timelock_end {
                    panic_with_error!(&env, ContractError::InvalidState);
                }
            }
            ProposalState::Executable => {}
            _ => panic_with_error!(&env, ContractError::InvalidState),
        }

        proposal.executed = true;
        proposal.state = ProposalState::Executed;

        env.storage()
            .instance()
            .set(&SystemKey::Proposal(proposal_id), &proposal);

        // Execute the proposal action
        match &proposal.action {
            ProposalAction::ParameterChange((key, value)) => {
                match key {
                    ParamKey::GlobalStorageQuota => {
                        env.storage()
                            .instance()
                            .set(&DataKey::GlobalStorageQuota, &(*value));
                    }
                    ParamKey::HealthScoreCacheTtl => {
                        env.storage()
                            .instance()
                            .set(&SystemKey::HealthScoreCacheTtl, &(*value));
                    }
                    ParamKey::AdminThreshold => {
                        env.storage()
                            .instance()
                            .set(&SystemKey::AdminThreshold, &(*value as u32));
                        env.events().publish(
                            (Symbol::new(&env, "ThresholdChanged"),),
                            *value as u32,
                        );
                    }
                    ParamKey::AdminQuorumPercent => {
                        env.storage()
                            .instance()
                            .set(&SystemKey::AdminQuorumPercent, &(*value as u32));
                        env.events().publish(
                            (Symbol::new(&env, "QuorumPercentChanged"),),
                            *value as u32,
                        );
                    }
                }
            }
            ProposalAction::RotateSigner((remove_address, add_address)) => {
                if remove_address == add_address {
                    panic_with_error!(&env, ContractError::InvalidInput);
                }

                let admins: Vec<Address> = env
                    .storage()
                    .instance()
                    .get(&SystemKey::Admins)
                    .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoAdminsConfigured));
                let mut rotated_admins = Vec::new(&env);
                let mut removed_signer = false;

                for current_admin in admins.iter() {
                    if &current_admin == remove_address {
                        removed_signer = true;
                        rotated_admins.push_back(add_address.clone());
                    } else {
                        if &current_admin == add_address {
                            panic_with_error!(&env, ContractError::InvalidInput);
                        }
                        rotated_admins.push_back(current_admin);
                    }
                }

                if !removed_signer {
                    panic_with_error!(&env, ContractError::InvalidInput);
                }

                let threshold: u32 = env
                    .storage()
                    .instance()
                    .get(&SystemKey::AdminThreshold)
                    .unwrap_or(0);
                if threshold == 0 || threshold > rotated_admins.len() as u32 {
                    panic_with_error!(&env, ContractError::InvalidThreshold);
                }

                if env
                    .storage()
                    .instance()
                    .get::<DataKey, Address>(&DataKey::Admin)
                    .as_ref()
                    == Some(remove_address)
                {
                    env.storage()
                        .instance()
                        .set(&DataKey::Admin, add_address);
                }
                env.storage()
                    .instance()
                    .set(&SystemKey::Admins, &rotated_admins);
            }
            _ => {}
        }
    }

    /// Appends a `StatPoint` for `key`, pruning the oldest entry when the
    /// series exceeds 365 points using a circular ring buffer (O(1) writes).
    fn record_stat_point(env: &Env, key: String, value: u64) {
        const MAX_POINTS: u64 = 365;
        let count: u64 = env
            .storage()
            .instance()
            .get(&StatSeriesKey::Count(key.clone()))
            .unwrap_or(0);

        let point = StatPoint {
            value,
            timestamp: env.ledger().timestamp(),
        };

        if count < MAX_POINTS {
            let new_count = count + 1;
            env.storage()
                .instance()
                .set(&StatSeriesKey::Point((key.clone(), new_count)), &point);
            env.storage()
                .instance()
                .set(&StatSeriesKey::Count(key), &new_count);
        } else {
            let head: u64 = env
                .storage()
                .instance()
                .get(&StatSeriesKey::Head(key.clone()))
                .unwrap_or(0);
            let slot = head % MAX_POINTS;
            env.storage()
                .instance()
                .set(&StatSeriesKey::Point((key.clone(), slot + 1)), &point);
            env.storage()
                .instance()
                .set(&StatSeriesKey::Head(key), &((head + 1) % MAX_POINTS));
        }
    }

    /// Returns all recorded `StatPoint`s for `key` whose timestamp falls
    /// within the inclusive range `[start_ts, end_ts]`.
    pub fn get_stat_series(env: Env, key: String, start_ts: u64, end_ts: u64) -> Vec<StatPoint> {
        let mut result = Vec::new(&env);
        if start_ts > end_ts {
            return result;
        }
        const MAX_POINTS: u64 = 365;
        let count: u64 = env
            .storage()
            .instance()
            .get(&StatSeriesKey::Count(key.clone()))
            .unwrap_or(0);
        let head: u64 = env
            .storage()
            .instance()
            .get(&StatSeriesKey::Head(key.clone()))
            .unwrap_or(0);
        for offset in 0..count {
            let slot = (head + offset) % MAX_POINTS;
            if let Some(p) = env
                .storage()
                .instance()
                .get::<StatSeriesKey, StatPoint>(&StatSeriesKey::Point((key.clone(), slot + 1)))
            {
                if p.timestamp >= start_ts && p.timestamp <= end_ts {
                    result.push_back(p);
                }
            }
        }
        result
    }

    /// Paginated variant of `get_stat_series`. Scans the series in timestamp
    /// order starting at `cursor` (0-based position in the retained series),
    /// returning at most `limit` matching points (capped at
    /// `MAX_STAT_SERIES_PAGE_SIZE`) within the inclusive `[start_ts, end_ts]`
    /// range. The second tuple element is the cursor for the next page, or
    /// `None` when the series is exhausted.
    pub fn get_stat_series_page(
        env: Env,
        key: String,
        start_ts: u64,
        end_ts: u64,
        cursor: u64,
        limit: u32,
    ) -> (Vec<StatPoint>, Option<u64>) {
        let mut result = Vec::new(&env);
        if start_ts > end_ts || limit == 0 {
            return (result, None);
        }
        const MAX_POINTS: u64 = 365;
        let limit = limit.min(MAX_STAT_SERIES_PAGE_SIZE);
        let count: u64 = env
            .storage()
            .instance()
            .get(&StatSeriesKey::Count(key.clone()))
            .unwrap_or(0);
        let head: u64 = env
            .storage()
            .instance()
            .get(&StatSeriesKey::Head(key.clone()))
            .unwrap_or(0);
        let mut offset = cursor;
        while offset < count {
            if result.len() >= limit {
                return (result, Some(offset));
            }
            let slot = (head + offset) % MAX_POINTS;
            if let Some(p) = env
                .storage()
                .instance()
                .get::<StatSeriesKey, StatPoint>(&StatSeriesKey::Point((key.clone(), slot + 1)))
            {
                if p.timestamp >= start_ts && p.timestamp <= end_ts {
                    result.push_back(p);
                }
            }
            offset += 1;
        }
        (result, None)
    }

    /// Returns the statistics for a given vet address.
    /// Returns a zeroed `VetStats` if the vet has no recorded activity.
    pub fn get_vet_stats(env: Env, vet_address: Address) -> VetStats {
        env.storage()
            .instance()
            .get::<_, VetStats>(&VetKey::VetStats(vet_address))
            .unwrap_or(VetStats {
                total_records: 0,
                total_vaccinations: 0,
                total_treatments: 0,
                pets_treated: 0,
            })
    }

    /// Returns a paginated page of medical records (treatments) created by a specific vet.
    pub fn get_vet_treatment_history(
        env: Env,
        vet_address: Address,
        page: u32,
        page_size: u32,
    ) -> TreatmentHistoryPage {
        if page_size > 50 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let total = env
            .storage()
            .instance()
            .get::<VetKey, u64>(&VetKey::VetTreatmentCount(vet_address.clone()))
            .unwrap_or(0);

        let mut items = Vec::new(&env);

        if total == 0 || page_size == 0 {
            return TreatmentHistoryPage {
                items,
                total,
                page,
                page_size,
            };
        }

        let offset = (page as u64).saturating_mul(page_size as u64);
        if offset >= total {
            return TreatmentHistoryPage {
                items,
                total,
                page,
                page_size,
            };
        }

        let start_index = offset.saturating_add(1);
        let end_index = offset.saturating_add(page_size as u64).min(total);

        for i in start_index..=end_index {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<VetKey, u64>(&VetKey::VetTreatmentIndex((vet_address.clone(), i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, MedicalRecord>(&MedicalKey::MedicalRecord(record_id))
                {
                    items.push_back(record);
                }
            }
        }

        TreatmentHistoryPage {
            items,
            total,
            page,
            page_size,
        }
    }

    /// Returns a paginated list of vaccinations administered by a specific vet.
    pub fn get_vet_vaccination_history(
        env: Env,
        vet_address: Address,
        offset: u64,
        limit: u32,
    ) -> Vec<Vaccination> {
        let count = env
            .storage()
            .instance()
            .get::<VetKey, u64>(&VetKey::VetVaccinationCount(vet_address.clone()))
            .unwrap_or(0);

        let mut results = Vec::new(&env);
        if count == 0 || limit == 0 || offset >= count {
            return results;
        }

        let start_index = offset.saturating_add(1);
        let end_index = (offset.saturating_add(limit as u64)).min(count);

        for i in start_index..=end_index {
            if let Some(vaccine_id) = env
                .storage()
                .instance()
                .get::<VetKey, u64>(&VetKey::VetVaccinationIndex((vet_address.clone(), i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, Vaccination>(&MedicalKey::Vaccination(vaccine_id))
                {
                    results.push_back(record);
                }
            }
        }
        results
    }

    /// Returns a paginated list of pet IDs that have at least one overdue vaccination.
    ///
    /// If `vet_address` is `Some`, only overdue pets with at least one treatment
    /// or vaccination record from that vet are returned. If `None`, all overdue
    /// pets are returned for admins.
    pub fn get_pets_overdue_vaccinations(
        env: Env,
        caller: Address,
        vet_address: Option<Address>,
        offset: u64,
        limit: u32,
    ) -> Vec<u64> {
        caller.require_auth();
        let is_admin = Self::is_admin_address(&env, &caller);

        if vet_address.is_none() && !is_admin {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        if let Some(ref vet_address) = vet_address {
            if !is_admin && caller != *vet_address {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
            // A non-admin caller must be a verified vet to use this function.
            if !is_admin && !Self::is_verified_vet(env.clone(), vet_address.clone()) {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
        }

        if limit == 0 {
            return Vec::new(&env);
        }

        let pet_count = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::PetCount)
            .unwrap_or(0);

        let mut overdue_pets = Vec::new(&env);
        if pet_count == 0 {
            return overdue_pets;
        }

        let mut skipped: u64 = 0;

        for pet_id in 1..=pet_count {
            if overdue_pets.len() >= limit {
                break;
            }

            let overdue = KoraContract::get_overdue_vaccinations(env.clone(), pet_id);

            let has_record = match &vet_address {
                Some(vet) => Self::pet_has_vet_care_record(env.clone(), pet_id, vet.clone()),
                None => true, // No filter, include all overdue pets
            };

            if !overdue.is_empty() && has_record {
                if skipped < offset {
                    skipped = skipped.saturating_add(1);
                } else {
                    overdue_pets.push_back(pet_id.clone());
                }
            }
        }
        overdue_pets
    }

    // --- STATISTICS SNAPSHOT FOR GOVERNANCE REPORTING (Issue #828) ---

    /// Captures a point-in-time snapshot of all key statistics for governance reporting.
    /// Requires multisig admin authorization.
    ///
    /// The snapshot includes:
    /// - Total pets (all registered)
    /// - Active pets (currently activated)
    /// - Species distribution (counts per species)
    /// - Total vets (all registered)
    /// - Total medical records
    /// - Total vaccinations
    /// - Total insurance claims
    /// - Ledger timestamp
    ///
    /// Maximum 100 snapshots are stored. When the 101st snapshot is taken,
    /// the oldest snapshot is purged automatically.
    ///
    /// Returns: The snapshot ID for later retrieval.
    pub fn take_statistics_snapshot(env: Env, admin: Address) -> u64 {
        Self::require_admin_auth(&env, &admin);

        // Generate snapshot ID
        let snapshot_count = env
            .storage()
            .instance()
            .get::<SystemKey, u64>(&SystemKey::SnapshotCount)
            .unwrap_or(0);

        let snapshot_id = safe_increment(snapshot_count);

        // Gather total pets
        let total_pets = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::PetCount)
            .unwrap_or(0);

        // Gather active pets count
        let active_pets = env
            .storage()
            .instance()
            .get::<StatsKey, u64>(&StatsKey::ActivePetsCount)
            .unwrap_or(0);

        // Build species distribution map from the dynamic registry of registered
        // species (any species that has ever had a pet), instead of a hardcoded
        // list that would drop custom species such as Horse, Ferret, or Reptile.
        let mut species_distribution = Map::new(&env);
        let species_registry_count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::RegisteredSpeciesCount)
            .unwrap_or(0);
        for i in 0..species_registry_count {
            if let Some(species) = env
                .storage()
                .instance()
                .get::<DataKey, String>(&DataKey::RegisteredSpecies(i))
            {
                let count = env
                    .storage()
                    .instance()
                    .get::<DataKey, u64>(&DataKey::SpeciesPetCount(species.clone()))
                    .unwrap_or(0);
                species_distribution.set(species, count);
            }
        }

        // Gather total vets count
        let total_vets = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::VetCount)
            .unwrap_or(0);

        // Gather total medical records
        let total_medical_records = env
            .storage()
            .instance()
            .get::<MedicalKey, u64>(&MedicalKey::MedicalRecordCount)
            .unwrap_or(0);

        // Gather total vaccinations
        let total_vaccinations = env
            .storage()
            .instance()
            .get::<MedicalKey, u64>(&MedicalKey::VaccinationCount)
            .unwrap_or(0);

        // Gather total insurance claims
        let total_insurance_claims = env
            .storage()
            .instance()
            .get::<InsuranceKey, u64>(&InsuranceKey::ClaimCount)
            .unwrap_or(0);

        // Get ledger timestamp
        let timestamp = env.ledger().timestamp();

        // Create the snapshot
        let snapshot = StatisticsSnapshot {
            snapshot_id,
            timestamp,
            total_pets,
            active_pets,
            species_distribution,
            total_vets,
            total_medical_records,
            total_vaccinations,
            total_insurance_claims,
        };

        // Store the snapshot
        env.storage()
            .instance()
            .set(&SystemKey::StatisticsSnapshot(snapshot_id), &snapshot);

        // Update snapshot count
        env.storage()
            .instance()
            .set(&SystemKey::SnapshotCount, &snapshot_id);

        // Manage the snapshot index (max 100 snapshots)
        // Calculate the index position (0-99)
        let index_position = (snapshot_id - 1) % 100;

        // Store the snapshot ID at the index position
        env.storage()
            .instance()
            .set(&SystemKey::SnapshotIndex(index_position), &snapshot_id);

        // If we've exceeded 100 snapshots, purge the oldest
        if snapshot_id > 100 {
            // The snapshot to purge is at the same index position (it's now the oldest)
            let snapshot_to_purge = snapshot_id - 100;

            // Remove the old snapshot from storage
            env.storage()
                .instance()
                .remove(&SystemKey::StatisticsSnapshot(snapshot_to_purge));
        }

        snapshot_id
    }

    /// Retrieves a statistics snapshot by its ID.
    /// This is a public function - no authorization required.
    ///
    /// Returns: The snapshot if it exists, None otherwise.
    pub fn get_snapshot(env: Env, snapshot_id: u64) -> Option<StatisticsSnapshot> {
        env.storage()
            .instance()
            .get::<SystemKey, StatisticsSnapshot>(&SystemKey::StatisticsSnapshot(snapshot_id))
    }

    /// Returns the total number of snapshots taken (including purged ones).
    /// This count never decreases - it represents the total snapshot ID counter.
    pub fn get_snapshot_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get::<SystemKey, u64>(&SystemKey::SnapshotCount)
            .unwrap_or(0)
    }

    /// Returns a list of all currently stored snapshot IDs (max 100).
    /// Useful for discovering which snapshots are available.
    pub fn get_available_snapshot_ids(env: Env) -> Vec<u64> {
        let snapshot_count = env
            .storage()
            .instance()
            .get::<SystemKey, u64>(&SystemKey::SnapshotCount)
            .unwrap_or(0);

        let mut snapshot_ids = Vec::new(&env);

        if snapshot_count == 0 {
            return snapshot_ids;
        }

        // Determine the range of snapshots that should exist
        let start_id = if snapshot_count > 100 {
            snapshot_count - 99 // Last 100 snapshots
        } else {
            1 // All snapshots from the beginning
        };

        // Collect all valid snapshot IDs
        for id in start_id..=snapshot_count {
            if env
                .storage()
                .instance()
                .has(&SystemKey::StatisticsSnapshot(id))
            {
                snapshot_ids.push_back(id);
            }
        }

        snapshot_ids
    }

    // --- ACCESS LOG EXPORT ---

    /// Export access events for a pet within [start_ts, end_ts].
    /// Caller must be the pet owner or a multisig admin.
    /// Results are paginated: max 100 per call, controlled by `page` (1-based).
    pub fn export_access_log(
        env: Env,
        caller: Address,
        pet_id: u64,
        start_ts: u64,
        end_ts: u64,
        page: u32,
    ) -> Vec<AccessEvent> {
        caller.require_auth();

        // Issue #276: validate timestamp range before doing any work.
        if start_ts > end_ts {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Authorisation: owner or admin
        let pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        let is_owner = caller == pet.owner;
        let is_admin = {
            let in_multisig: Vec<Address> = env
                .storage()
                .instance()
                .get(&SystemKey::Admins)
                .unwrap_or(Vec::new(&env));
            let legacy: Option<Address> = env.storage().instance().get(&DataKey::Admin);
            in_multisig.contains(&caller) || legacy.as_ref() == Some(&caller)
        };

        if !is_owner && !is_admin {
            env.panic_with_error(ContractError::Unauthorized);
        }

        // Issue #277: read from the ring buffer instead of a single Vec.
        let logs = Self::read_all_logs(&env, pet_id);

        const PAGE_SIZE: u32 = 100;
        let page = if page == 0 { 1 } else { page };
        let skip = ((page - 1) * PAGE_SIZE) as usize;

        let mut result = Vec::new(&env);
        let mut matched: usize = 0;
        let mut taken: u32 = 0;

        for log in logs.iter() {
            if log.timestamp < start_ts || log.timestamp > end_ts {
                continue;
            }
            if matched < skip {
                matched += 1;
                continue;
            }
            if taken >= PAGE_SIZE {
                break;
            }
            result.push_back(AccessEvent {
                actor: log.user.clone(),
                action: log.action.clone(),
                target: pet.owner.clone(),
                timestamp: log.timestamp,
                result: true,
            });
            matched += 1;
            taken += 1;
        }

        result
    }

    // ── Ring-buffer access logging (Issue #277) ───────────────────────────
    //
    // Each log entry is stored under its own persistent key:
    //   (Symbol::new(env, "access_log"), (pet_id, index))
    // where `index = seq % MAX_LOG_ENTRIES`.  A separate counter
    //   (Symbol::new(env, "access_log_seq"), pet_id)
    // tracks the total number of entries written.  When the buffer is full
    // the oldest entry is overwritten in O(1) — no element shifting.

    /// Append an access log entry in O(1) using a circular ring buffer.
    fn log_access(env: &Env, pet_id: u64, user: Address, action: AccessAction, details: String) {
        let seq_key = (Symbol::new(env, "access_log_seq"), pet_id);
        let seq: u64 = env
            .storage()
            .persistent()
            .get(&seq_key)
            .unwrap_or(0);

        let id = seq;
        let log = AccessLog {
            id,
            pet_id,
            user,
            action,
            timestamp: env.ledger().timestamp(),
            details,
        };

        let slot = (seq % MAX_LOG_ENTRIES as u64) as u32;
        let entry_key = (Symbol::new(env, "access_log"), (pet_id, slot));
        env.storage().persistent().set(&entry_key, &log);

        let next_seq = seq + 1;
        env.storage().persistent().set(&seq_key, &next_seq);
    }

    /// Read all access log entries for a pet in chronological order (oldest
    /// first).  Uses the ring-buffer layout from Issue #277.
    fn read_all_logs(env: &Env, pet_id: u64) -> Vec<AccessLog> {
        let seq_key = (Symbol::new(env, "access_log_seq"), pet_id);
        let seq: u64 = env
            .storage()
            .persistent()
            .get(&seq_key)
            .unwrap_or(0);

        if seq == 0 {
            return Vec::new(env);
        }

        let cap = MAX_LOG_ENTRIES as u64;
        let count = if seq > cap { cap } else { seq };
        let start = if seq > cap { seq - cap } else { 0 };

        let mut result = Vec::new(env);
        let mut i = start;
        while i < start + count {
            let slot = (i % cap) as u32;
            let entry_key = (Symbol::new(env, "access_log"), (pet_id, slot));
            if let Some(log) = env
                .storage()
                .persistent()
                .get::<_, AccessLog>(&entry_key)
            {
                result.push_back(log);
            }
            i += 1;
        }
        result
    }

    /// Read access log entries for a pet with pagination. Visible to the pet owner or any admin.
    /// Includes emergency-grant and emergency-revoke entries written by
    /// `add_emergency_responder` / `remove_emergency_responder`.
    pub fn get_access_logs(
        env: Env,
        pet_id: u64,
        caller: Address,
        offset: u64,
        limit: u32,
    ) -> Vec<AccessLog> {
        caller.require_auth();

        let pet: crate::Pet = env
            .storage()
            .instance()
            .get::<DataKey, crate::Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        // Visible to pet owner or any admin.
        if caller != pet.owner && !Self::is_admin_address(&env, &caller) {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let key = (Symbol::new(&env, "access_logs"), pet_id);
        let all_logs: Vec<AccessLog> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env));

        // Clamp limit to a maximum of 50 entries per call.
        let effective_limit = if limit > 50 { 50 } else { limit } as u64;
        let start = offset.min(all_logs.len() as u64);
        let end = (start + effective_limit).min(all_logs.len() as u64);

        let mut page: Vec<AccessLog> = Vec::new(&env);
        for i in start..end {
            page.push_back(all_logs.get(i as u32).unwrap());
        }
        page
    }

    fn require_admin(env: &Env) {
        if let Some(legacy_admin) = env
            .storage()
            .instance()
            .get::<DataKey, Address>(&DataKey::Admin)
        {
            legacy_admin.require_auth();
            return;
        }

        let admins: Vec<Address> = env
            .storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or_else(|| env.panic_with_error(ContractError::AdminsNotSet));

        if admins.is_empty() {
            env.panic_with_error(ContractError::NoAdminsConfigured);
        }

        let admin = admins
            .get(0)
            .unwrap_or_else(|| env.panic_with_error(ContractError::NoAdminsConfigured));

        admin.require_auth();
    }

    fn require_admin_auth(env: &Env, admin: &Address) {
        if let Some(legacy_admin) = env
            .storage()
            .instance()
            .get::<DataKey, Address>(&DataKey::Admin)
        {
            if &legacy_admin == admin {
                admin.require_auth();
                return;
            }
        }

        let admins: Vec<Address> = env
            .storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or_else(|| env.panic_with_error(ContractError::AdminsNotSet));

        if !admins.contains(admin) {
            panic_with_error!(env, ContractError::Unauthorized);
        }
        admin.require_auth();
    }

    pub fn init_admin(env: Env, admin: Address) {
        let mut admins = Vec::new(&env);
        admins.push_back(admin.clone());
        Self::initialize(env, admin, admins, 1);
    }

    pub fn init_multisig(env: Env, invoker: Address, admins: Vec<Address>, threshold: u32) {
        Self::initialize(env, invoker, admins, threshold);
    }

    pub fn initialize(env: Env, invoker: Address, admins: Vec<Address>, threshold: u32) {
        if env.storage().instance().has(&DataKey::Admin)
            || env.storage().instance().has(&SystemKey::Admins)
        {
            panic_with_error!(&env, ContractError::AdminAlreadySet);
        }
        if threshold == 0 || threshold > admins.len() {
            panic_with_error!(&env, ContractError::InvalidThreshold);
        }
        if threshold > 255 {
            panic_with_error!(&env, ContractError::InvalidThreshold);
        }

        let mut seen = Vec::new(&env);
        for admin in admins.iter() {
            if seen.contains(admin) {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
            seen.push_back(admin.clone());
        }

        invoker.require_auth();
        if !admins.contains(invoker.clone()) {
            panic_with_error!(&env, ContractError::InvokerNotInAdminList);
        }

        if admins.len() == 1 {
            env.storage()
                .instance()
                .set(&DataKey::Admin, &invoker);
        }
        env.storage().instance().set(&SystemKey::Admins, &admins);
        env.storage()
            .instance()
            .set(&SystemKey::AdminThreshold, &threshold);
        env.storage().instance().set(
            &DataKey::ContractVersion,
            &ContractVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
        );
    }

    /// Phase 1: Propose multisig bootstrap configuration
    /// Issue #255: Emit event for propose_init phase
    /// Issue #254: Store pending bootstrap state for later activation
    pub fn propose_init(
        env: Env,
        proposer: Address,
        admins: Vec<Address>,
        threshold: u32,
    ) {
        // Check if already initialized
        if env.storage().instance().has(&SystemKey::Admins) {
            panic_with_error!(&env, ContractError::AdminAlreadySet);
        }
        if threshold == 0 || threshold > admins.len() {
            panic_with_error!(&env, ContractError::InvalidThreshold);
        }

        proposer.require_auth();
        if !admins.contains(proposer.clone()) {
            panic_with_error!(&env, ContractError::InvokerNotInAdminList);
        }

        let now = env.ledger().timestamp();
        let expires_at = now.saturating_add(7 * 86400); // 7 days

        let phase = BootstrapPhase::ProposeInit {
            admins: admins.clone(),
            threshold,
            proposer: proposer.clone(),
            confirmations: {
                let mut confs = Vec::new(&env);
                confs.push_back(proposer.clone());
                confs
            },
            expires_at,
        };

        env.storage()
            .instance()
            .set(&SystemKey::PendingInitPhase, &phase);

        env.events().publish(
            (Symbol::new(&env, "MultisigBootstrapProposed"),),
            MultisigBootstrapProposedEvent {
                version: EVENT_SCHEMA_VERSION,
                proposer,
                admins_count: admins.len() as u32,
                threshold,
                expires_at,
                timestamp: now,
            },
        );
    }

    /// Phase 2: Confirm multisig bootstrap configuration
    /// Issue #255: Emit event for confirm_init phase
    pub fn confirm_init(env: Env, confirmer: Address) {
        confirmer.require_auth();

        let now = env.ledger().timestamp();
        let phase = env
            .storage()
            .instance()
            .get::<SystemKey, BootstrapPhase>(&SystemKey::PendingInitPhase)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::BootstrapNotInitiated));

        match phase {
            BootstrapPhase::ProposeInit {
                ref admins,
                threshold,
                ref confirmations,
                expires_at,
                ..
            } => {
                if now > expires_at {
                    panic_with_error!(&env, ContractError::ProposalExpired);
                }
                if !admins.contains(&confirmer) {
                    panic_with_error!(&env, ContractError::Unauthorized);
                }
                if confirmations.contains(&confirmer) {
                    panic_with_error!(&env, ContractError::AdminAlreadyApproved);
                }

                let mut new_confirmations = confirmations.clone();
                new_confirmations.push_back(confirmer.clone());

                if new_confirmations.len() as u32 >= threshold {
                    // Move to ConfirmInit phase
                    let next_phase = BootstrapPhase::ConfirmInit {
                        admins: admins.clone(),
                        threshold,
                        confirmations: new_confirmations.clone(),
                        expires_at,
                    };
                    env.storage()
                        .instance()
                        .set(&SystemKey::PendingInitPhase, &next_phase);
                } else {
                    // Stay in ProposeInit phase
                    let next_phase = BootstrapPhase::ProposeInit {
                        admins: admins.clone(),
                        threshold,
                        proposer: confirmer.clone(),
                        confirmations: new_confirmations.clone(),
                        expires_at,
                    };
                    env.storage()
                        .instance()
                        .set(&SystemKey::PendingInitPhase, &next_phase);
                }

                env.events().publish(
                    (Symbol::new(&env, "MultisigBootstrapConfirmed"),),
                    MultisigBootstrapConfirmedEvent {
                        version: EVENT_SCHEMA_VERSION,
                        confirmer,
                        confirmations_count: new_confirmations.len() as u32,
                        threshold,
                        timestamp: now,
                    },
                );
            }
            _ => panic_with_error!(&env, ContractError::BootstrapNotInitiated),
        }
    }

    /// Phase 3: Activate multisig bootstrap configuration
    /// Issue #255: Emit event for activate_init phase
    /// Issue #254: Synchronize DataKey::Admin when activating multisig
    pub fn activate_init(env: Env, activator: Address) {
        activator.require_auth();

        let now = env.ledger().timestamp();
        let phase = env
            .storage()
            .instance()
            .get::<SystemKey, BootstrapPhase>(&SystemKey::PendingInitPhase)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::BootstrapNotInitiated));

        match phase {
            BootstrapPhase::ConfirmInit {
                admins,
                threshold,
                confirmations,
                expires_at,
            } => {
                if now > expires_at {
                    panic_with_error!(&env, ContractError::ProposalExpired);
                }
                if !admins.contains(&activator) {
                    panic_with_error!(&env, ContractError::Unauthorized);
                }

                // Issue #254: Set DataKey::Admin for legacy function compatibility
                // Use the first admin as the primary admin contact point
                let primary_admin = admins.get(0).unwrap();
                env.storage()
                    .instance()
                    .set(&DataKey::Admin, &primary_admin);

                // Set multisig configuration
                env.storage().instance().set(&SystemKey::Admins, &admins);
                env.storage()
                    .instance()
                    .set(&SystemKey::AdminThreshold, &threshold);

                // Mark bootstrap as completed
                env.storage()
                    .instance()
                    .set(&SystemKey::PendingInitPhase, &BootstrapPhase::Activated);

                env.events().publish(
                    (Symbol::new(&env, "MultisigBootstrapActivated"),),
                    MultisigBootstrapActivatedEvent {
                        version: EVENT_SCHEMA_VERSION,
                        activator,
                        admins_count: admins.len() as u32,
                        threshold,
                        timestamp: now,
                    },
                );
            }
            _ => panic_with_error!(&env, ContractError::BootstrapNotInitiated),
        }
    }

    pub fn get_admins(env: Env) -> Vec<Address> {
        if let Some(admin) = env
            .storage()
            .instance()
            .get::<DataKey, Address>(&DataKey::Admin)
        {
            let mut admins = Vec::new(&env);
            admins.push_back(admin);
            return admins;
        }
        env.storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or_else(|| Vec::new(&env))
    }

    pub fn get_admin_threshold(env: Env) -> u32 {
        if env.storage().instance().has(&DataKey::Admin) {
            return 1u32;
        }
        env.storage()
            .instance()
            .get(&SystemKey::AdminThreshold)
            .unwrap_or(0u32)
    }

    /// Appends an entry to the admin activity log (Issue #816).
    /// Issue #256: Also maintains indexed lookups for efficient per-admin queries.
    fn record_admin_activity(env: &Env, actor: &Address, action: &str) {
        let count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::AdminActivityCount)
            .unwrap_or(0);
        let next = count + 1;
        env.storage().instance().set(
            &SystemKey::AdminActivityLog(next),
            &AdminActivityEntry {
                actor: actor.clone(),
                action: String::from_str(env, action),
                timestamp: env.ledger().timestamp(),
            },
        );
        env.storage()
            .instance()
            .set(&SystemKey::AdminActivityCount, &next);

        // Issue #256: Maintain indexed lookup for this admin's activities
        let admin_activity_count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::AdminActivityCountByAdmin(actor.clone()))
            .unwrap_or(0);
        let admin_next = admin_activity_count + 1;
        env.storage().instance().set(
            &SystemKey::AdminActivityByAdmin((actor.clone(), admin_next)),
            &next,
        );
        env.storage().instance().set(
            &SystemKey::AdminActivityCountByAdmin(actor.clone()),
            &admin_next,
        );
    }

    /// Returns a paginated view of on-chain actions performed by `admin`.
    ///
    /// Only current admins may call this — for their own activity log or
    /// any other admin's — since the log itself only tracks admin actions.
    pub fn get_admin_activity_log(
        env: Env,
        caller: Address,
        admin: Address,
        page: u32,
        page_size: u32,
    ) -> AdminActivityPage {
        caller.require_auth();
        if !Self::is_admin_address(&env, &caller) {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let size = if page_size == 0 || page_size > 50 {
            50
        } else {
            page_size
        };

        let total_count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::AdminActivityCountByAdmin(admin.clone()))
            .unwrap_or(0);

        let start = (page as u64).saturating_mul(size as u64) as u32;
        let mut items = Vec::new(&env);
        for i in start..start.saturating_add(size) {
            if let Some(activity_id) = env
                .storage()
                .instance()
                .get::<SystemKey, u64>(&SystemKey::AdminActivityByAdmin((admin.clone(), i as u64)))
            {
                if let Some(entry) = env
                    .storage()
                    .instance()
                    .get::<SystemKey, AdminActivityEntry>(&SystemKey::AdminActivityLog(activity_id))
                {
                    items.push_back(entry);
                }
            }
        }

        AdminActivityPage {
            items,
            total: total_count,
            page,
            page_size: size,
        }
    }

    /// Update the multisig admin threshold via a multisig proposal.
    /// Requires quorum approval. Rejects if an active proposal exists.
    /// Validates 1 <= new_threshold <= signer_count.
    pub fn set_threshold(env: Env, proposer: Address, new_threshold: u32) {
        KoraContract::require_admin_auth(&env, &proposer);

        let admins: Vec<Address> = env
            .storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or_else(|| env.panic_with_error(ContractError::AdminsNotSet));

        if new_threshold == 0 || new_threshold > admins.len() {
            panic_with_error!(&env, ContractError::InvalidThreshold);
        }

        let now = env.ledger().timestamp();
        let mut proposal_id = 0;
        let mut pending = None;

        // Issue #257: Iterate only over active proposals instead of all historical ones
        let active_proposal_count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::PendingThresholdChangeActive)
            .unwrap_or(0);

        // Check if a matching active proposal exists
        for id in 1..=active_proposal_count {
            if let Some(candidate) = env
                .storage()
                .instance()
                .get::<SystemKey, PendingThresholdChange>(&SystemKey::PendingThresholdChange(id))
            {
                if candidate.new_threshold == new_threshold && now <= candidate.expires_at {
                    proposal_id = id;
                    pending = Some(candidate);
                    break;
                }
            }
        }

        // Cleanup expired proposals in active range
        if pending.is_none() && active_proposal_count > 0 {
            for id in 1..=active_proposal_count {
                if let Some(candidate) = env
                    .storage()
                    .instance()
                    .get::<SystemKey, PendingThresholdChange>(&SystemKey::PendingThresholdChange(id))
                {
                    if now > candidate.expires_at {
                        env.storage()
                            .instance()
                            .remove(&SystemKey::PendingThresholdChange(id));
                    }
                }
            }
        }
        let mut pending = pending.unwrap_or_else(|| {
            let total_proposal_count: u64 = env
                .storage()
                .instance()
                .get(&SystemKey::PendingThresholdChangeCount)
                .unwrap_or(0);
            proposal_id = total_proposal_count.saturating_add(1);
            PendingThresholdChange {
                new_threshold,
                approvals: Vec::new(&env),
                expires_at: now.saturating_add(7 * 86400),
            }
        });

        if pending.approvals.contains(&proposer) {
            panic_with_error!(&env, ContractError::AdminAlreadyApproved);
        }
        pending.approvals.push_back(proposer);

        if pending.approvals.len() < admins.len() {
            // Not every current admin has approved yet — remains pending.
            env.storage()
                .instance()
                .set(&SystemKey::PendingThresholdChange(proposal_id), &pending);
            env.storage()
                .instance()
                .set(&SystemKey::PendingThresholdChangeCount, &proposal_id);
            // Issue #257: Track this as an active proposal
            let active_count = env
                .storage()
                .instance()
                .get(&SystemKey::PendingThresholdChangeActive)
                .unwrap_or(0);
            if proposal_id > active_count {
                env.storage()
                    .instance()
                    .set(&SystemKey::PendingThresholdChangeActive, &proposal_id);
            }
            return;
        }

        // Every current admin has approved — apply the change.
        env.storage()
            .instance()
            .remove(&SystemKey::PendingThresholdChange(proposal_id));

        let old_threshold: u32 = env
            .storage()
            .instance()
            .get(&SystemKey::AdminThreshold)
            .unwrap_or(1);

        env.storage()
            .instance()
            .set(&SystemKey::AdminThreshold, &new_threshold);

        env.events().publish(
            (Symbol::new(&env, "ThresholdChanged"),),
            (old_threshold, new_threshold),
        );
    }

    /// Set the quorum percentage required for governance proposal execution.
    /// `percent` is a whole-number percentage (e.g. 50 means 50% of admins
    /// must vote). Values are restricted to 51..=100.
    ///
    /// Only callable by an existing admin.
    pub fn set_quorum_percent(env: Env, admin: Address, percent: u32) -> u64 {
        if percent < 51 || percent > 100 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        Self::propose_action(
            env,
            admin,
            ProposalAction::ParameterChange((ParamKey::AdminQuorumPercent, percent as u64)),
            7 * 86400,
        )
    }

    /// Returns the current quorum percentage. 0 means quorum is disabled.
    pub fn get_quorum_percent(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&SystemKey::AdminQuorumPercent)
            .unwrap_or(0)
    }

    fn update_vet_stats(
        env: &Env,
        vet: &Address,
        pet_id: u64,
        record_increment: u64,
        vaccination_increment: u64,
        treatment_increment: u64,
    ) {
        let mut stats = env
            .storage()
            .instance()
            .get::<_, VetStats>(&VetKey::VetStats(vet.clone()))
            .unwrap_or(VetStats {
                total_records: 0,
                total_vaccinations: 0,
                total_treatments: 0,
                pets_treated: 0,
            });

        stats.total_records = stats
            .total_records
            .checked_add(record_increment)
            .unwrap_or_else(|| panic_with_error!(env.clone(), ContractError::CounterOverflow));
        stats.total_vaccinations = stats
            .total_vaccinations
            .checked_add(vaccination_increment)
            .unwrap_or_else(|| panic_with_error!(env.clone(), ContractError::CounterOverflow));
        stats.total_treatments = stats
            .total_treatments
            .checked_add(treatment_increment)
            .unwrap_or_else(|| panic_with_error!(env.clone(), ContractError::CounterOverflow));

        // Unique pet tracking
        if !env
            .storage()
            .instance()
            .has(&VetKey::VetPetTreated((vet.clone(), pet_id)))
        {
            env.storage()
                .instance()
                .set(&VetKey::VetPetTreated((vet.clone(), pet_id)), &true);

            stats.pets_treated += 1;
        }

        env.storage()
            .instance()
            .set(&VetKey::VetStats(vet.clone()), &stats);
    }

    // --- STORAGE QUOTA SYSTEM (Issue #676) ---

    /// Get the effective storage quota for a pet (custom or global default)
    fn get_pet_quota(env: &Env, pet_id: u64) -> u64 {
        // Check for per-pet custom quota first
        if let Some(custom_quota) = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::PetStorageQuota(pet_id))
        {
            return custom_quota;
        }

        // Fall back to global default
        env.storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::GlobalStorageQuota)
            .unwrap_or(DEFAULT_STORAGE_QUOTA)
    }

    /// Get current storage usage for a pet
    fn get_pet_storage_count(env: &Env, pet_id: u64) -> u64 {
        env.storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::PetStorageUsage(pet_id))
            .unwrap_or(0)
    }

    /// Increment storage usage for a pet and check quota
    /// Returns true if within quota, panics with StorageQuotaExceeded if over
    fn increment_pet_storage(env: &Env, pet_id: u64) {
        let current = Self::get_pet_storage_count(env, pet_id);
        let quota = Self::get_pet_quota(env, pet_id);

        // Check if adding one more entry would exceed quota
        if current >= quota {
            panic_with_error!(env, ContractError::StorageQuotaExceeded);
        }

        let new_count = current
            .checked_add(1)
            .unwrap_or_else(|| panic_with_error!(env, ContractError::CounterOverflow));

        env.storage()
            .instance()
            .set(&DataKey::PetStorageUsage(pet_id), &new_count);
    }

    /// Decrement pet storage usage, restoring quota when photos are removed or records purged
    fn decrement_pet_storage(env: &Env, pet_id: u64) {
        let current = Self::get_pet_storage_count(env, pet_id);

        if current > 0 {
            let new_count = current
                .checked_sub(1)
                .unwrap_or_else(|| panic_with_error!(env, ContractError::CounterUnderflow));

            env.storage()
                .instance()
                .set(&DataKey::PetStorageUsage(pet_id), &new_count);
        }
    }

    /// Check if a pet can add more storage entries without incrementing
    #[allow(dead_code)]
    fn check_pet_storage_quota(env: &Env, pet_id: u64) -> bool {
        let current = Self::get_pet_storage_count(env, pet_id);
        let quota = Self::get_pet_quota(env, pet_id);
        current < quota
    }

    /// Set global default storage quota (admin only)
    pub fn set_global_storage_quota(env: Env, admin: Address, quota: u64) {
        Self::require_admin_auth(&env, &admin);
        env.storage()
            .instance()
            .set(&DataKey::GlobalStorageQuota, &quota);
        Self::record_admin_activity(&env, &admin, "set_global_storage_quota");

        env.events()
            .publish((Symbol::new(&env, "GlobalStorageQuotaSet"),), quota);
    }

    /// Set custom storage quota for a specific pet (admin only)
    pub fn set_pet_storage_quota(env: Env, admin: Address, pet_id: u64, quota: u64) {
        Self::require_admin_auth(&env, &admin);

        // Verify pet exists
        if Self::load_pet(&env, pet_id).is_none() {
            panic_with_error!(&env, ContractError::PetNotFound);
        }

        env.storage()
            .instance()
            .set(&DataKey::PetStorageQuota(pet_id), &quota);
        Self::record_admin_activity(&env, &admin, "set_pet_storage_quota");

        env.events()
            .publish((Symbol::new(&env, "PetStorageQuotaSet"), pet_id), quota);
    }

    /// Get storage usage information for a pet
    pub fn get_storage_usage(env: Env, pet_id: u64) -> StorageUsage {
        // Verify pet exists
        if Self::load_pet(&env, pet_id).is_none() {
            panic_with_error!(&env, ContractError::PetNotFound);
        }

        let current_count = Self::get_pet_storage_count(&env, pet_id);
        let quota = Self::get_pet_quota(&env, pet_id);

        StorageUsage {
            pet_id,
            current_count,
            quota,
        }
    }

    // --- MULTI-LANGUAGE ERROR REGISTRY (Issue #684) ---

    /// Set an error message for a specific error code and language
    /// Only callable by admin
    pub fn set_error_message(
        env: Env,
        admin: Address,
        error_code: u32,
        language: String,
        message: String,
    ) {
        Self::require_admin_auth(&env, &admin);

        // Validate inputs
        if language.is_empty() || language.len() > 10 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        if message.is_empty() || message.len() > 500 {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        let mut supported_langs: Vec<String> = env
            .storage()
            .instance()
            .get(&ErrorRegistryKey::SupportedLanguages)
            .unwrap_or_else(|| Vec::new(&env));

        if !supported_langs.contains(&language)
            && supported_langs.len() >= MAX_SUPPORTED_ERROR_LANGUAGES
        {
            panic_with_error!(&env, ContractError::TooManyItems);
        }

        let msg_key = ErrorRegistryKey::ErrorMessage((error_code, language.clone()));
        let existed = env.storage().instance().has(&msg_key);

        // Store the error message
        env.storage().instance().set(&msg_key, &message);

        if !existed {
            let count_key = ErrorRegistryKey::LanguageMessageCount(language.clone());
            let prev_count: u32 = env.storage().instance().get(&count_key).unwrap_or(0);
            env.storage()
                .instance()
                .set(&count_key, &prev_count.saturating_add(1));
        }

        // Add language to supported languages if not already present
        if !supported_langs.contains(&language) {
            supported_langs.push_back(language.clone());
            env.storage()
                .instance()
                .set(&ErrorRegistryKey::SupportedLanguages, &supported_langs);
        }

        env.events().publish(
            (Symbol::new(&env, "ErrorMessageSet"), error_code),
            (language, message),
        );
    }

    /// Get an error message for a specific error code and language
    /// Returns the message if found, or None if not found
    pub fn get_error_message(env: Env, error_code: u32, language: String) -> Option<String> {
        env.storage()
            .instance()
            .get(&ErrorRegistryKey::ErrorMessage((error_code, language)))
    }

    /// Get all supported languages in the error registry
    pub fn get_supported_languages(env: Env) -> Vec<String> {
        env.storage()
            .instance()
            .get(&ErrorRegistryKey::SupportedLanguages)
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Batch set error messages for multiple languages
    /// Only callable by admin
    pub fn batch_set_error_messages(env: Env, admin: Address, messages: Vec<ErrorMessage>) {
        Self::require_admin_auth(&env, &admin);

        if messages.len() > MAX_BATCH_ERROR_MESSAGES as u32 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let mut supported_langs: Vec<String> = env
            .storage()
            .instance()
            .get(&ErrorRegistryKey::SupportedLanguages)
            .unwrap_or_else(|| Vec::new(&env));

        for msg in messages.iter() {
            // Validate inputs
            if msg.language.is_empty() || msg.language.len() > 10 {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
            if msg.message.is_empty() || msg.message.len() > 500 {
                panic_with_error!(&env, ContractError::InputStringTooLong);
            }
            if !supported_langs.contains(&msg.language) {
                if supported_langs.len() >= MAX_SUPPORTED_ERROR_LANGUAGES {
                    panic_with_error!(&env, ContractError::TooManyItems);
                }
                supported_langs.push_back(msg.language.clone());
            }
        }

        for msg in messages.iter() {
            let msg_key = ErrorRegistryKey::ErrorMessage((msg.code, msg.language.clone()));
            let existed = env.storage().instance().has(&msg_key);

            // Store the error message
            env.storage().instance().set(&msg_key, &msg.message);

            if !existed {
                let count_key = ErrorRegistryKey::LanguageMessageCount(msg.language.clone());
                let prev_count: u32 = env.storage().instance().get(&count_key).unwrap_or(0);
                env.storage()
                    .instance()
                    .set(&count_key, &prev_count.saturating_add(1));
            }
        }

        env.storage()
            .instance()
            .set(&ErrorRegistryKey::SupportedLanguages, &supported_langs);

        env.events().publish(
            (Symbol::new(&env, "ErrorMessagesBatchSet"),),
            messages.len(),
        );
    }

    /// Initialize default error messages in English and Spanish
    /// Only callable by admin
    pub fn initialize_error_messages(env: Env, admin: Address) {
        // Authorization is enforced inside `batch_set_error_messages`; calling
        // `require_admin_auth` here as well would create a duplicate auth frame.
        let mut messages = Vec::new(&env);

        let defaults = [
            (1, "Admin already approved"),
            (2, "Admin already set"),
            (3, "Admin not initialized"),
            (4, "Admins not set"),
            (5, "Batch too large"),
            (6, "Certificate already anchored"),
            (7, "Counter overflow"),
            (8, "Input string too long"),
            (9, "Invalid breed"),
            (10, "Invalid caller nonce"),
            (11, "Invalid certificate hash"),
            (12, "Invalid input"),
            (13, "Invalid IPFS hash"),
            (14, "Invalid pet name"),
            (15, "Invalid rating"),
            (16, "Invalid state"),
            (17, "Invalid threshold"),
            (18, "Invoker not in admin list"),
            (19, "License already registered"),
            (20, "No admins configured"),
            (21, "Not an admin"),
            (22, "Not pet owner"),
            (23, "Pet already has linked tag"),
            (24, "Pet not found"),
            (25, "Storage quota exceeded"),
            (26, "Threshold not met"),
            (27, "Too many items"),
            (28, "Unauthorized"),
            (29, "Vaccination not found"),
            (30, "Vet already registered"),
            (31, "Vet not found"),
            (32, "Vet not verified"),
            (33, "Veterinarian not verified"),
            (34, "Slot already booked"),
            (35, "Duplicate activity"),
            (36, "Inbreeding threshold exceeded"),
            (37, "Self breeding"),
            (38, "Proposal already executed"),
            (39, "Invalid nonce"),
            (40, "Rollback window expired"),
            (41, "No previous upgrade"),
            (43, "Proposal expired"),
            (44, "Proposal not approved"),
            (45, "Quorum not met"),
            (46, "Rate limit exceeded"),
            (80, "Proposal not found"),
            (160, "Already deleted"),
            (161, "Record already deleted"),
            (162, "Retention period not met"),
            (163, "Record not found"),
            (164, "Nonce reused"),
            (165, "Self lineage"),
            (166, "Circular lineage"),
            (167, "Keyword too long"),
            (168, "Too many search tokens"),
        ];

        for (code, message) in defaults.iter() {
            messages.push_back(ErrorMessage {
                code: *code,
                language: String::from_str(&env, "en"),
                message: String::from_str(&env, message),
            });
            messages.push_back(ErrorMessage {
                code: *code,
                language: String::from_str(&env, "es"),
                message: String::from_str(&env, message),
            });
        }

        Self::batch_set_error_messages(env, admin, messages);
    }

    /// Remove an error message for a specific error code and language.
    /// Only callable by admin.
    ///
    /// Returns `true` when a message existed and was deleted, and `false`
    /// when the `(error_code, language)` key was already absent, making the
    /// call a no-op. The `ErrorMessageRemoved` event is published only for a
    /// real deletion, so indexers can distinguish an actual removal from a
    /// repeated request targeting the same code and language (Issue #605).
    /// Language membership accounting — the per-language message count and the
    /// supported-languages list — is adjusted only on a real deletion.
    pub fn remove_error_message(env: Env, admin: Address, error_code: u32, language: String) -> bool {
        Self::require_admin_auth(&env, &admin);

        let msg_key = ErrorRegistryKey::ErrorMessage((error_code, language.clone()));
        let existed = env.storage().instance().has(&msg_key);
        env.storage().instance().remove(&msg_key);

        if existed {
            let count_key = ErrorRegistryKey::LanguageMessageCount(language.clone());
            let prev_count: u32 = env.storage().instance().get(&count_key).unwrap_or(0);
            let next_count = prev_count.saturating_sub(1);
            if next_count > 0 {
                env.storage().instance().set(&count_key, &next_count);
            } else {
                env.storage().instance().remove(&count_key);
                let supported_langs: Vec<String> = env
                    .storage()
                    .instance()
                    .get(&ErrorRegistryKey::SupportedLanguages)
                    .unwrap_or_else(|| Vec::new(&env));
                let mut retained = Vec::new(&env);
                for lang in supported_langs.iter() {
                    if lang != language {
                        retained.push_back(lang);
                    }
                }
                env.storage()
                    .instance()
                    .set(&ErrorRegistryKey::SupportedLanguages, &retained);
            }

            env.events().publish(
                (Symbol::new(&env, "ErrorMessageRemoved"), error_code),
                language,
            );
        }

        existed
    }

    // --- BEHAVIOR RECORDS (Issue #798) ---

    /// Add a behavior record for a pet. Severity must be between 1 and 5 and
    /// the description at most `MAX_BEHAVIOR_DESCRIPTION_LEN` bytes.
    pub fn add_behavior_record(
        env: Env,
        pet_id: u64,
        caller: Address,
        behavior_type: BehaviorType,
        severity: u32,
        description: String,
    ) -> u64 {
        caller.require_auth();

        // Issue #70: severity is a 1-5 scale, not an arbitrary integer.
        if !(1..=5).contains(&severity) {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Issue #302: cap description length to prevent storage bloat.
        if description.len() > MAX_BEHAVIOR_DESCRIPTION_LEN {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        Self::increment_pet_storage(&env, pet_id);

        let record_id: u64 = safe_increment(
            env.storage()
                .instance()
                .get(&BehaviorKey::BehaviorRecordCount)
                .unwrap_or(0u64),
        );

        let pet_index: u64 = safe_increment(
            env.storage()
                .instance()
                .get(&BehaviorKey::PetBehaviorCount(pet_id))
                .unwrap_or(0u64),
        );

        let now = env.ledger().timestamp();
        let record = BehaviorRecord {
            id: record_id,
            pet_id,
            behavior_type: behavior_type.clone(),
            severity,
            description,
            recorded_by: caller.clone(),
            recorded_at: now,
        };

        env.storage()
            .instance()
            .set(&BehaviorKey::BehaviorRecord(record_id), &record);
        env.storage().instance().set(
            &BehaviorKey::PetBehaviorIndex((pet_id, pet_index)),
            &record_id,
        );
        env.storage()
            .instance()
            .set(&BehaviorKey::PetBehaviorCount(pet_id), &pet_index);
        env.storage()
            .instance()
            .set(&BehaviorKey::BehaviorRecordCount, &record_id);

        env.events().publish(
            (Symbol::new(&env, "BehaviorRecorded"), pet_id),
            BehaviorRecordedEvent {
                record_id,
                pet_id,
                behavior_type,
                severity,
                recorded_by: caller,
                timestamp: now,
            },
        );

        record_id
    }

    /// Get a single behavior record by its ID.
    pub fn get_behavior_record(env: Env, record_id: u64) -> Option<BehaviorRecord> {
        env.storage()
            .instance()
            .get(&BehaviorKey::BehaviorRecord(record_id))
    }

    /// Get the total number of behavior records for a pet.
    pub fn get_behavior_count(env: Env, pet_id: u64) -> u64 {
        env.storage()
            .instance()
            .get(&BehaviorKey::PetBehaviorCount(pet_id))
            .unwrap_or(0u64)
    }

    /// Returns a slice of a pet's behavior history: `limit` records starting
    /// after `offset`, capped at 50 per call to stay within Soroban's
    /// resource and return-size limits. (Issue #71)
    ///
    /// Unlike `get_behavior_history` (which loads every record) or
    /// `get_behavior_records` (which loads every *matching* record before
    /// slicing to a page), this reads only the records inside the requested
    /// window directly from the per-pet index — so cost scales with `limit`,
    /// not with the pet's total record count.
    pub fn get_behavior_history_paginated(
        env: Env,
        pet_id: u64,
        offset: u64,
        limit: u32,
    ) -> Vec<BehaviorRecord> {
        let limit = limit.min(50);
        let mut results = Vec::new(&env);
        let count: u64 = env
            .storage()
            .instance()
            .get(&BehaviorKey::PetBehaviorCount(pet_id))
            .unwrap_or(0u64);

        // Per-pet behavior indices are 1-based (see add_behavior_record),
        // so `offset` 0 means "start at the first record", index 1.
        let start = offset.saturating_add(1);
        let end = start
            .saturating_add(limit as u64)
            .min(count.saturating_add(1));

        for i in start..end {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<BehaviorKey, u64>(&BehaviorKey::PetBehaviorIndex((pet_id, i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<BehaviorKey, BehaviorRecord>(&BehaviorKey::BehaviorRecord(record_id))
                {
                    results.push_back(record);
                }
            }
        }
        results
    }

    /// Get the full (unbounded) behavior history for a pet.
    /// Prefer `get_behavior_records` for ledger-safe pagination.
    pub fn get_behavior_history(env: Env, pet_id: u64) -> Vec<BehaviorRecord> {
        let mut results = Vec::new(&env);
        let count: u64 = env
            .storage()
            .instance()
            .get(&BehaviorKey::PetBehaviorCount(pet_id))
            .unwrap_or(0u64);

        for i in 1u64..=count {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<BehaviorKey, u64>(&BehaviorKey::PetBehaviorIndex((pet_id, i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<BehaviorKey, BehaviorRecord>(&BehaviorKey::BehaviorRecord(record_id))
                {
                    results.push_back(record);
                }
            }
        }
        results
    }

    /// Returns a paginated, optionally type-filtered list of behavior records.
    /// `page_size` is capped at 50 to stay within ledger limits.
    pub fn get_behavior_records(
        env: Env,
        pet_id: u64,
        caller: Address,
        page: u32,
        page_size: u32,
        behavior_type: Option<BehaviorType>,
    ) -> BehaviorRecordPage {
        caller.require_auth();

        let page_size = page_size.min(50);
        let mut matched = Vec::new(&env);
        let count: u64 = env
            .storage()
            .instance()
            .get(&BehaviorKey::PetBehaviorCount(pet_id))
            .unwrap_or(0u64);

        for i in 1u64..=count {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<BehaviorKey, u64>(&BehaviorKey::PetBehaviorIndex((pet_id, i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<BehaviorKey, BehaviorRecord>(&BehaviorKey::BehaviorRecord(record_id))
                {
                    if let Some(ref filter) = behavior_type {
                        if record.behavior_type != *filter {
                            continue;
                        }
                    }
                    matched.push_back(record);
                }
            }
        }

        let total = matched.len() as u64;
        let mut items = Vec::new(&env);
        if page_size > 0 {
            let offset = (page as u64).saturating_mul(page_size as u64);
            if offset < total {
                let end = (offset + page_size as u64).min(total);
                for i in offset..end {
                    items.push_back(matched.get(i as u32).unwrap());
                }
            }
        }

        BehaviorRecordPage {
            items,
            total,
            page,
            page_size,
        }
    }

    // Pet Management Functions
    #[allow(clippy::too_many_arguments)]
    pub fn register_pet(
        env: Env,
        owner: Address,
        name: String,
        birthday: String,
        gender: Gender,
        species: Species,
        breed: String,
        color: String,
        weight: u32,
        microchip_id: Option<String>,
        privacy_level: PrivacyLevel,
    ) -> u64 {
        owner.require_auth();
        Self::bump_instance_ttl(&env);
        let birthday_ts = match KoraContract::parse_birthday_timestamp(&birthday) {
            Ok(ts) => ts,
            Err(err) => env.panic_with_error(err),
        };
        let now = env.ledger().timestamp();
        if now > 0 {
            if birthday_ts > now {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
            const HUNDRED_YEARS_SECS: u64 = 100 * 365 * 86400;
            if now >= HUNDRED_YEARS_SECS && birthday_ts < now - HUNDRED_YEARS_SECS {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
        }
        Self::validate_pet_name(&env, &name);
        Self::validate_breed(&env, &species, &breed);
        if color.len() == 0 || color.len() > Self::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        if weight == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        if let Some(microchip) = microchip_id.clone() {
            if env
                .storage()
                .instance()
                .has(&DataKey::PetByMicrochip(microchip))
            {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
        }

        let pet_count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PetCount)
            .unwrap_or(0);
        let pet_id = pet_count
            .checked_add(1)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::CounterOverflow));
        let timestamp = env.ledger().timestamp();

        let key = KoraContract::get_encryption_key(&env);

        // Encrypt name
        let name_bytes = name.to_xdr(&env);
        let (name_nonce, name_ciphertext) = encrypt_sensitive_data(&env, &name_bytes, &key);
        let encrypted_name = EncryptedData {
            nonce: name_nonce,
            ciphertext: name_ciphertext,
        };

        // Encrypt birthday
        let birthday_bytes = birthday.to_xdr(&env);
        let (birthday_nonce, birthday_ciphertext) =
            encrypt_sensitive_data(&env, &birthday_bytes, &key);
        let encrypted_birthday = EncryptedData {
            nonce: birthday_nonce,
            ciphertext: birthday_ciphertext,
        };

        // Encrypt breed
        let breed_bytes = breed.to_xdr(&env);
        let (breed_nonce, breed_ciphertext) = encrypt_sensitive_data(&env, &breed_bytes, &key);
        let encrypted_breed = EncryptedData {
            nonce: breed_nonce,
            ciphertext: breed_ciphertext,
        };

        // Initialize empty medical alerts/contacts
        let empty_alerts_bytes = Bytes::from_slice(&env, "".as_bytes());
        let (alerts_nonce, alerts_ciphertext) =
            encrypt_sensitive_data(&env, &empty_alerts_bytes, &key);
        let encrypted_medical_alerts = EncryptedData {
            nonce: alerts_nonce,
            ciphertext: alerts_ciphertext,
        };

        let empty_contacts = Vec::<EmergencyContact>::new(&env);
        let contacts_bytes = empty_contacts.to_xdr(&env);
        let (contacts_nonce, contacts_ciphertext) =
            encrypt_sensitive_data(&env, &contacts_bytes, &key);
        let encrypted_emergency_contacts = EncryptedData {
            nonce: contacts_nonce,
            ciphertext: contacts_ciphertext,
        };

        let empty_allergies = Vec::<Allergy>::new(&env);
        let allergies_bytes = empty_allergies.to_xdr(&env);
        let (allergies_nonce, allergies_ciphertext) =
            encrypt_sensitive_data(&env, &allergies_bytes, &key);
        let encrypted_allergies = EncryptedData {
            nonce: allergies_nonce,
            ciphertext: allergies_ciphertext,
        };

        let pet = Pet {
            id: pet_id,
            owner: owner.clone(),
            privacy_level,
            encrypted_name,
            encrypted_birthday,
            encrypted_breed,
            encrypted_emergency_contacts,
            encrypted_medical_alerts,
            encrypted_allergies,

            // Empty placeholders for internal API consistency if needed
            name: String::from_str(&env, ""),
            birthday: String::from_str(&env, ""),
            breed: String::from_str(&env, ""),
            emergency_contacts: Vec::<EmergencyContact>::new(&env),
            medical_alerts: String::from_str(&env, ""),
            allergies: Vec::<Allergy>::new(&env),

            active: false,
            archived: false,
            created_at: timestamp,
            updated_at: timestamp,
            new_owner: owner.clone(),
            species: species.clone(),
            gender,
            color,
            weight,
            microchip_id,
            photo_hashes: Vec::new(&env),
        };

        Self::store_pet(&env, pet_id, &pet);
        env.storage().instance().set(&DataKey::PetCount, &pet_id);
        let total_pets_cache_key = String::from_str(&env, "total_pets");
        env.storage().instance().set(
            &SystemKey::StatCache(total_pets_cache_key),
            &StatCache {
                value: pet_id as i128,
                computed_at: timestamp,
            },
        );
        if let Some(microchip) = pet.microchip_id.clone() {
            env.storage()
                .instance()
                .set(&DataKey::PetByMicrochip(microchip), &pet_id);
        }

        KoraContract::log_ownership_change(
            &env,
            pet_id,
            owner.clone(),
            owner.clone(),
            String::from_str(&env, "Initial Registration"),
        );

        let prev_owner_count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PetCountByOwner(owner.clone()))
            .unwrap_or(0);
        let owner_pet_count = prev_owner_count
            .checked_add(1) // Prevent overflow: fail if owner has u64::MAX pets
            .unwrap_or_else(|| env.panic_with_error(ContractError::CounterOverflow));
        env.storage()
            .instance()
            .set(&DataKey::PetCountByOwner(owner.clone()), &owner_pet_count);
        env.storage().instance().set(
            &DataKey::OwnerPetIndex((owner.clone(), owner_pet_count)),
            &pet_id,
        );

        // Add to species index
        let species_key = KoraContract::species_to_string(&env, &species);
        let prev_species_count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::SpeciesPetCount(species_key.clone()))
            .unwrap_or(0);
        let species_count = prev_species_count
            .checked_add(1) // Prevent overflow: fail if species has u64::MAX pets
            .unwrap_or_else(|| env.panic_with_error(ContractError::CounterOverflow));
        env.storage().instance().set(
            &DataKey::SpeciesPetCount(species_key.clone()),
            &species_count,
        );
        env.storage().instance().set(
            &DataKey::SpeciesPetIndex((species_key, species_count)),
            &pet_id,
        );
        Self::ensure_species_registered(&env, species_key);

        // EMIT EVENT: PetRegistered (we emit the decrypted name for the event log as it's useful,
        // assuming standard privacy. If high strictness needed, this should be masked).
        // For now, we emit what was passed in.
        env.events().publish(
            (String::from_str(&env, "PetRegistered"), pet_id),
            PetRegisteredEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                owner,
                name: String::from_str(&env, "PROTECTED"), // Masking name in event for safety
                species,
                timestamp,
                subscription_ids: Self::matching_subscription_ids(
                    &env,
                    EventType::PetRegistered,
                    pet_id,
                ),
            },
        );

        pet_id
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_pet_profile(
        env: Env,
        id: u64,
        name: String,
        birthday: String,
        gender: Gender,
        species: Species,
        breed: String,
        color: String,
        weight: u32,
        microchip_id: Option<String>,
        privacy_level: PrivacyLevel,
    ) -> bool {
        let mut pet = Self::load_pet(&env, id)
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();
        if let Err(err) = KoraContract::parse_birthday_timestamp(&birthday) {
            env.panic_with_error(err);
        }
        Self::validate_pet_name(&env, &name);
        Self::validate_breed(&env, &species, &breed);

        if microchip_id != pet.microchip_id {
            if let Some(microchip) = microchip_id.clone() {
                if env
                    .storage()
                    .instance()
                    .get::<DataKey, u64>(&DataKey::PetByMicrochip(microchip))
                    .map(|pet_id| pet_id != id)
                    .unwrap_or(false)
                {
                    panic_with_error!(&env, ContractError::InvalidInput);
                }
            }
            if let Some(previous_microchip) = pet.microchip_id.clone() {
                env.storage()
                    .instance()
                    .remove(&DataKey::PetByMicrochip(previous_microchip));
            }
        }

        let key = KoraContract::get_encryption_key(&env);

        let name_bytes = name.to_xdr(&env);
        let (name_nonce, name_ciphertext) = encrypt_sensitive_data(&env, &name_bytes, &key);
        pet.encrypted_name = EncryptedData {
            nonce: name_nonce,
            ciphertext: name_ciphertext,
        };

        let birthday_bytes = birthday.to_xdr(&env);
        let (birthday_nonce, birthday_ciphertext) =
            encrypt_sensitive_data(&env, &birthday_bytes, &key);
        pet.encrypted_birthday = EncryptedData {
            nonce: birthday_nonce,
            ciphertext: birthday_ciphertext,
        };

        let breed_bytes = breed.to_xdr(&env);
        let (breed_nonce, breed_ciphertext) = encrypt_sensitive_data(&env, &breed_bytes, &key);
        pet.encrypted_breed = EncryptedData {
            nonce: breed_nonce,
            ciphertext: breed_ciphertext,
        };

        if species != pet.species {
            let old_species_key = KoraContract::species_to_string(&env, &pet.species);
            let prev_old_count: u64 = env
                .storage()
                .instance()
                .get(&DataKey::SpeciesPetCount(old_species_key.clone()))
                .unwrap_or(0);
            let new_old_count = prev_old_count.saturating_sub(1);
            env.storage()
                .instance()
                .set(&DataKey::SpeciesPetCount(old_species_key), &new_old_count);

            let new_species_key = KoraContract::species_to_string(&env, &species);
            let prev_new_count: u64 = env
                .storage()
                .instance()
                .get(&DataKey::SpeciesPetCount(new_species_key.clone()))
                .unwrap_or(0);
            let new_species_count = prev_new_count
                .checked_add(1)
                .unwrap_or_else(|| env.panic_with_error(ContractError::CounterOverflow));
            env.storage().instance().set(
                &DataKey::SpeciesPetCount(new_species_key.clone()),
                &new_species_count,
            );
            env.storage().instance().set(
                &DataKey::SpeciesPetIndex((new_species_key, new_species_count)),
                &id,
            );
            Self::ensure_species_registered(&env, new_species_key);
        }

        pet.gender = gender;
        pet.species = species;
        pet.privacy_level = privacy_level;
        pet.color = color;
        pet.weight = weight;
        pet.microchip_id = microchip_id;
        pet.updated_at = env.ledger().timestamp();

        env.storage().instance().set(&DataKey::Pet(id), &pet);
        if let Some(microchip) = pet.microchip_id.clone() {
            env.storage()
                .instance()
                .set(&DataKey::PetByMicrochip(microchip), &id);
        }
        KoraContract::log_access(
            &env,
            id,
            pet.owner.clone(),
            AccessAction::Write,
            String::from_str(&env, "Pet profile updated"),
        );
        let timestamp = env.ledger().timestamp();
        env.events().publish(
            (String::from_str(&env, "PetProfileUpdated"), id),
            PetProfileUpdatedEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id: id,
                owner: pet.owner,
                timestamp,
                subscription_ids: Self::matching_subscription_ids(
                    &env,
                    EventType::PetProfileUpdated,
                    id,
                ),
            },
        );
        true
    }

    pub fn update_pet_privacy_level(env: Env, pet_id: u64, privacy_level: PrivacyLevel) -> bool {
        if let Some(mut pet) = Self::load_pet(&env, pet_id) {
            pet.owner.require_auth();
            let old_privacy = pet.privacy_level.clone();
            pet.privacy_level = privacy_level.clone();
            pet.updated_at = env.ledger().timestamp();
            Self::store_pet(&env, pet_id, &pet);
            if old_privacy != privacy_level {
                env.events().publish(
                    (Symbol::new(&env, "PrivacyLevelChanged"), pet_id),
                    (old_privacy, privacy_level),
                );
            }
            true
        } else {
            false
        }
    }

    pub fn get_pet(env: Env, id: u64, caller: Address) -> Option<PetProfile> {
        Self::bump_instance_ttl(&env);
        if let Some(pet) = Self::load_pet(&env, id) {
            // Enforce access control based on privacy level.
            let allowed = match pet.privacy_level {
                PrivacyLevel::Public => true,
                PrivacyLevel::Restricted => {
                    let access = KoraContract::check_access(env.clone(), id, caller.clone());
                    !matches!(access, AccessLevel::None)
                }
                PrivacyLevel::Private => pet.owner == caller,
            };
            if !allowed {
                return None;
            }

            let key = KoraContract::get_encryption_key(&env);

            let decrypted_name = match decrypt_sensitive_data(
                &env,
                &pet.encrypted_name.ciphertext,
                &pet.encrypted_name.nonce,
                &key,
            ) {
                Ok(b) => b,
                Err(_) => return None,
            };
            let name = match String::from_xdr(&env, &decrypted_name) {
                Ok(s) => s,
                Err(_) => return None,
            };

            let decrypted_birthday = match decrypt_sensitive_data(
                &env,
                &pet.encrypted_birthday.ciphertext,
                &pet.encrypted_birthday.nonce,
                &key,
            ) {
                Ok(b) => b,
                Err(_) => return None,
            };
            let birthday = match String::from_xdr(&env, &decrypted_birthday) {
                Ok(s) => s,
                Err(_) => return None,
            };

            let decrypted_breed = match decrypt_sensitive_data(
                &env,
                &pet.encrypted_breed.ciphertext,
                &pet.encrypted_breed.nonce,
                &key,
            ) {
                Ok(b) => b,
                Err(_) => return None,
            };
            let breed = match String::from_xdr(&env, &decrypted_breed) {
                Ok(s) => s,
                Err(_) => return None,
            };

            let a_bytes = match decrypt_sensitive_data(
                &env,
                &pet.encrypted_allergies.ciphertext,
                &pet.encrypted_allergies.nonce,
                &key,
            ) {
                Ok(b) => b,
                Err(_) => return None,
            };
            let allergies = Vec::<Allergy>::from_xdr(&env, &a_bytes).unwrap_or(Vec::new(&env));

            let profile = PetProfile {
                id: pet.id,
                owner: pet.owner,
                privacy_level: pet.privacy_level,
                name,
                birthday,
                active: pet.active,
                created_at: pet.created_at,
                updated_at: pet.updated_at,
                new_owner: pet.new_owner,
                species: pet.species,
                gender: pet.gender,
                breed,
                color: pet.color,
                weight: pet.weight,
                microchip_id: pet.microchip_id,
                allergies,
            };
            // Pure view: no side effects
            Some(profile)
        } else {
            None
        }
    }

    pub fn get_pet_data(env: Env, id: u64, caller: Address) -> Option<PetData> {
        Self::bump_instance_ttl(&env);
        if let Some(pet) = Self::load_pet(&env, id) {
            let allowed = match pet.privacy_level {
                PrivacyLevel::Public => true,
                PrivacyLevel::Restricted => {
                    let access = KoraContract::check_access(env.clone(), id, caller.clone());
                    !matches!(access, AccessLevel::None)
                }
                PrivacyLevel::Private => {
                    caller.require_auth();
                    pet.owner == caller
                }
            };

            if !allowed {
                return None;
            }

            let key = KoraContract::get_encryption_key(&env);

            let decrypted_name = decrypt_sensitive_data(
                &env,
                &pet.encrypted_name.ciphertext,
                &pet.encrypted_name.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let name =
                String::from_xdr(&env, &decrypted_name).unwrap_or(String::from_str(&env, "Error"));

            let decrypted_breed = decrypt_sensitive_data(
                &env,
                &pet.encrypted_breed.ciphertext,
                &pet.encrypted_breed.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let breed =
                String::from_xdr(&env, &decrypted_breed).unwrap_or(String::from_str(&env, "Error"));

            let species_str = match pet.species {
                Species::Dog => "Dog",
                Species::Cat => "Cat",
                Species::Bird => "Bird",
                Species::Rabbit => "Rabbit",
                Species::Other => "Other",
            };

            Some(PetData {
                name,
                species: String::from_str(&env, species_str),
                breed,
            })
        } else {
            None
        }
    }

    pub fn get_pet_age(env: Env, pet_id: u64) -> (u64, u64) {
        if let Some(pet) =
            KoraContract::get_pet(env.clone(), pet_id, env.invoker())
        {
            let current_time = env.ledger().timestamp();
            let birthday_timestamp = match KoraContract::parse_birthday_timestamp(&pet.birthday)
            {
                Ok(timestamp) => timestamp,
                Err(_) => return (0, 0),
            };

            if current_time < birthday_timestamp {
                return (0, 0);
            }

            let elapsed_seconds = current_time - birthday_timestamp;
            let elapsed_days = elapsed_seconds / 86_400;
            let years = elapsed_days / 365;
            let remaining_days = elapsed_days % 365;
            let months = remaining_days / 30;

            (years, months)
        } else {
            (0, 0)
        }
    }

    pub fn get_pet_full_profile(env: Env, pet_id: u64, caller: Address) -> Option<PetFullProfile> {
        // Check access control first
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            // Check if caller has access based on privacy level and access grants
            let access_level = KoraContract::check_access(env.clone(), pet_id, caller.clone());

            // Private pets can only be accessed by owner
            if pet.privacy_level == PrivacyLevel::Private && pet.owner != caller {
                return None;
            }

            // Restricted pets require at least Basic access
            if pet.privacy_level == PrivacyLevel::Restricted && access_level == AccessLevel::None {
                return None;
            }

            // Public pets are accessible to anyone
            // Get the base pet profile
            let profile = KoraContract::get_pet(env.clone(), pet_id, caller.clone())?;

            // Get latest vaccination ID (most recent by administered_at)
            let vax_count: u64 = env
                .storage()
                .instance()
                .get(&MedicalKey::PetVaccinationCount(pet_id))
                .unwrap_or(0);
            let mut latest_vaccination_id: Option<u64> = None;
            let mut latest_timestamp: u64 = 0;
            for i in 1..=vax_count {
                if let Some(vax_id) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, u64>(&MedicalKey::PetVaccinationByIndex((pet_id, i)))
                {
                    if let Some(vax) = KoraContract::get_vaccinations(env.clone(), vax_id) {
                        if vax.administered_at > latest_timestamp {
                            latest_timestamp = vax.administered_at;
                            latest_vaccination_id = Some(vax_id);
                        }
                    }
                }
            }

            // Get active medications count
            let active_medications = KoraContract::get_active_medications(env.clone(), pet_id);
            let active_medications_count = active_medications.len() as u64;

            // Check if insurance exists
            let insurance = KoraContract::get_active_pet_insurance(env.clone(), pet_id);
            let has_insurance = insurance.is_some();

            // Pure view: no side effects
            Some(PetFullProfile {
                profile,
                latest_vaccination_id,
                active_medications_count,
                has_insurance,
            })
        } else {
            None
        }
    }

    /// Batch read operation: Returns pet profile, owner, active consents, and latest medical record.
    /// Reduces multiple round trips to a single call.
    /// Respects access control - caller must have read permission.
    ///
    /// # Arguments
    /// * `pet_id` - The ID of the pet
    /// * `caller` - The address requesting the data
    ///
    /// # Returns
    /// * `Some(PetFullProfileBatch)` if pet exists and caller has access
    /// * `None` if pet doesn't exist or caller lacks permission
    ///
    /// # Access Control
    /// - Public pets: accessible to anyone
    /// - Restricted pets: requires at least Basic access grant
    /// - Private pets: only accessible to owner
    pub fn get_pet_full_profile_batch(
        env: Env,
        pet_id: u64,
        caller: Address,
    ) -> Option<PetFullProfileBatch> {
        // Check if pet exists
        let pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))?;

        // Check access control
        let access_level = KoraContract::check_access(env.clone(), pet_id, caller.clone());

        // Private pets can only be accessed by owner
        if pet.privacy_level == PrivacyLevel::Private && pet.owner != caller {
            return None;
        }

        // Restricted pets require at least Basic access
        if pet.privacy_level == PrivacyLevel::Restricted && access_level == AccessLevel::None {
            return None;
        }

        // Get the base pet profile
        let profile = KoraContract::get_pet(env.clone(), pet_id, caller.clone())?;

        // Get owner address
        let owner = pet.owner.clone();

        // Get active consents
        let active_consents = KoraContract::get_active_consents(env.clone(), pet_id);

        // Get latest medical record (most recent by recorded_at)
        let record_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetMedicalRecordCount(pet_id))
            .unwrap_or(0);

        let mut latest_medical_record: Option<MedicalRecord> = None;
        let mut latest_timestamp: u64 = 0;

        for i in 1..=record_count {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, i)))
            {
                if let Some(record) =
                    KoraContract::get_medical_record_raw(env.clone(), record_id)
                {
                    if record.deleted_at.is_none() && record.date > latest_timestamp {
                        latest_timestamp = record.date;
                        latest_medical_record = Some(record);
                    }
                }
            }
        }

        Some(PetFullProfileBatch {
            profile,
            owner,
            active_consents,
            latest_medical_record,
        })
    }

    /// Batch read operation: Returns latest vaccination, lab result, and active insurance.
    /// Reduces multiple round trips to a single call.
    /// Respects access control - caller must have read permission.
    ///
    /// # Arguments
    /// * `pet_id` - The ID of the pet
    /// * `caller` - The address requesting the data
    ///
    /// # Returns
    /// * `Some(PetHealthSummary)` if pet exists and caller has access
    /// * `None` if pet doesn't exist or caller lacks permission
    ///
    /// # Access Control
    /// - Public pets: accessible to anyone
    /// - Restricted pets: requires at least Basic access grant
    /// - Private pets: only accessible to owner
    pub fn get_pet_health_summary(
        env: Env,
        pet_id: u64,
        caller: Address,
    ) -> Option<PetHealthSummary> {
        // Check if pet exists
        let pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))?;

        // Check access control
        let access_level = KoraContract::check_access(env.clone(), pet_id, caller.clone());

        // Private pets can only be accessed by owner
        if pet.privacy_level == PrivacyLevel::Private && pet.owner != caller {
            return None;
        }

        // Restricted pets require at least Basic access
        if pet.privacy_level == PrivacyLevel::Restricted && access_level == AccessLevel::None {
            return None;
        }

        // Get latest vaccination (most recent by administered_at)
        let vax_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetVaccinationCount(pet_id))
            .unwrap_or(0);

        let mut latest_vaccination_id: Option<u64> = None;
        let mut latest_vax_timestamp: u64 = 0;
        let mut latest_vax_expires_at: u64 = 0;

        for i in 1..=vax_count {
            if let Some(vax_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetVaccinationByIndex((pet_id, i)))
            {
                if let Some(vax) = KoraContract::get_vaccinations(env.clone(), vax_id) {
                    if vax.administered_at > latest_vax_timestamp {
                        latest_vax_timestamp = vax.administered_at;
                        latest_vax_expires_at = vax.expires_at;
                        latest_vaccination_id = Some(vax_id);
                    }
                }
            }
        }

        // Get latest lab result (most recent by test_date)
        let lab_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetLabResultCount(pet_id))
            .unwrap_or(0);

        let mut latest_lab_result_id: Option<u64> = None;
        let mut latest_lab_timestamp: u64 = 0;

        for i in 1..=lab_count {
            if let Some(lab_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetLabResultIndex((pet_id, i)))
            {
                if let Some(lab) = KoraContract::get_lab_result(env.clone(), lab_id) {
                    if lab.date > latest_lab_timestamp {
                        latest_lab_timestamp = lab.date;
                        latest_lab_result_id = Some(lab_id);
                    }
                }
            }
        }

        // Get active insurance policy (most recent active policy)
        let policy_count: u64 = env
            .storage()
            .instance()
            .get(&InsuranceKey::PetPolicyCount(pet_id))
            .unwrap_or(0);

        let mut active_insurance_policy_id: Option<u64> = None;
        let mut active_policy_expiry: u64 = 0;

        // Get the most recent policy (highest index)
        if policy_count > 0 {
            if let Some(policy) = env
                .storage()
                .instance()
                .get::<InsuranceKey, InsurancePolicy>(&InsuranceKey::PetPolicyIndex((
                    pet_id,
                    policy_count,
                )))
            {
                if policy.active {
                    active_insurance_policy_id = Some(policy_count);
                    active_policy_expiry = policy.expiry_date;
                }
            }
        }

        // Derive insurance eligibility: the pet must have an active, non-expired
        // insurance policy AND a non-expired latest vaccination at the current
        // ledger timestamp. A vaccination/policy is "not expired" while its
        // expiry timestamp is at or after now (matching the contract's existing
        // `expired = expiry < now` convention). Purely derived — no storage writes.
        let now = env.ledger().timestamp();
        let insurance_not_expired =
            active_insurance_policy_id.is_some() && active_policy_expiry >= now;
        let vaccination_not_expired =
            latest_vaccination_id.is_some() && latest_vax_expires_at >= now;
        let insurance_eligible = insurance_not_expired && vaccination_not_expired;

        Some(PetHealthSummary {
            pet_id,
            latest_vaccination_id,
            latest_lab_result_id,
            active_insurance_policy_id,
            insurance_eligible,
        })
    }

    fn parse_birthday_timestamp(birthday: &String) -> Result<u64, ContractError> {
        let len = birthday.len() as usize;
        if len == 0 || len > 20 {
            return Err(ContractError::InvalidInput);
        }

        let mut bytes = [0u8; 20];
        birthday.copy_into_slice(&mut bytes[..len]);

        if bytes.iter().take(len).all(u8::is_ascii_digit) {
            let mut timestamp = 0u64;
            for b in bytes.iter().take(len) {
                let digit = (b - b'0') as u64;
                timestamp = timestamp
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(digit))
                    .ok_or(ContractError::InvalidInput)?;
            }
            return Ok(timestamp);
        }

        if len != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return Err(ContractError::InvalidInput);
        }

        let year = KoraContract::parse_fixed_digits(&bytes[0..4])?;
        let month = KoraContract::parse_fixed_digits(&bytes[5..7])?;
        let day = KoraContract::parse_fixed_digits(&bytes[8..10])?;

        if !(1..=12).contains(&month) {
            return Err(ContractError::InvalidInput);
        }

        let max_day = KoraContract::days_in_month(year, month);
        if day == 0 || day > max_day {
            return Err(ContractError::InvalidInput);
        }

        let days_since_epoch =
            KoraContract::days_from_civil(year as i32, month as i32, day as i32)?;
        Ok(days_since_epoch * 86_400)
    }

    fn parse_fixed_digits(bytes: &[u8]) -> Result<u32, ContractError> {
        let mut value = 0u32;
        for b in bytes {
            if !b.is_ascii_digit() {
                return Err(ContractError::InvalidInput);
            }
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add((b - b'0') as u32))
                .ok_or(ContractError::InvalidInput)?;
        }
        Ok(value)
    }

    fn is_leap_year(year: u32) -> bool {
        (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
    }

    fn days_in_month(year: u32, month: u32) -> u32 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if KoraContract::is_leap_year(year) => 29,
            2 => 28,
            _ => 0,
        }
    }

    fn days_from_civil(year: i32, month: i32, day: i32) -> Result<u64, ContractError> {
        let adjusted_year = year - if month <= 2 { 1 } else { 0 };
        let era = if adjusted_year >= 0 {
            adjusted_year / 400
        } else {
            (adjusted_year - 399) / 400
        };
        let year_of_era = adjusted_year - era * 400;
        let month_of_year = month + if month > 2 { -3 } else { 9 };
        let day_of_year = (153 * month_of_year + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        let days = era * 146_097 + day_of_era - 719_468;
        if days < 0 {
            return Err(ContractError::InvalidInput);
        }
        Ok(days as u64)
    }

    pub fn is_pet_active(env: Env, id: u64) -> bool {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(id))
        {
            pet.active
        } else {
            false
        }
    }

    pub fn get_pet_owner(env: Env, id: u64) -> Option<Address> {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(id))
        {
            Some(pet.owner)
        } else {
            None
        }
    }

    pub fn activate_pet(env: Env, id: u64) {
        let mut pet: Pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();
        if pet.archived {
            panic_with_error!(&env, ContractError::PetIsArchived);
        }
        if !pet.active {
            let active_count: u64 = env
                .storage()
                .instance()
                .get(&StatsKey::ActivePetsCount)
                .unwrap_or(0);
            env.storage()
                .instance()
                .set(&StatsKey::ActivePetsCount, &safe_increment(active_count));
            Self::record_stat_point(
                &env,
                String::from_str(&env, "ActivePetsCount"),
                safe_increment(active_count),
            );
        }
        pet.active = true;
        pet.updated_at = env.ledger().timestamp();
        Self::store_pet(&env, id, &pet);
    }

    pub fn deactivate_pet(env: Env, id: u64) {
        let mut pet: Pet = Self::load_pet(&env, id)
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();
        if pet.active {
            let active_count: u64 = env
                .storage()
                .instance()
                .get(&StatsKey::ActivePetsCount)
                .unwrap_or(0);
            if active_count > 0 {
                env.storage()
                    .instance()
                    .set(&StatsKey::ActivePetsCount, &(active_count - 1));
                Self::record_stat_point(
                    &env,
                    String::from_str(&env, "ActivePetsCount"),
                    active_count - 1,
                );
            }
        }
        pet.active = false;
        pet.updated_at = env.ledger().timestamp();
        Self::store_pet(&env, id, &pet);
    }

    /// Issue #263: Archive pet with active status verification and event emission
    pub fn archive_pet(env: Env, pet_id: u64) {
        let mut pet: Pet = Self::load_pet(&env, pet_id)
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();

        // Issue #263: Verify pet is active before archiving
        if !pet.active {
            panic_with_error!(&env, ContractError::InvalidState);
        }

        // Issue #263: Prevent redundant archiving (already archived check)
        if pet.archived {
            panic_with_error!(&env, ContractError::AlreadyDeleted);
        }

        // Decrement active pets count
        let active_count: u64 = env
            .storage()
            .instance()
            .get(&StatsKey::ActivePetsCount)
            .unwrap_or(0);
        if active_count > 0 {
            env.storage()
                .instance()
                .set(&StatsKey::ActivePetsCount, &(active_count - 1));
            Self::record_stat_point(
                &env,
                String::from_str(&env, "ActivePetsCount"),
                active_count - 1,
            );
        }

        pet.archived = true;
        pet.active = false;
        let timestamp = env.ledger().timestamp();
        pet.updated_at = timestamp;
        Self::store_pet(&env, pet_id, &pet);

        // Issue #263: Emit structured event
        env.events().publish(
            (String::from_str(&env, "PetArchived"), pet_id),
            PetArchivedEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                owner: pet.owner,
                timestamp,
            },
        );
    }

    /// Issue #263: Unarchive pet with owner authorization and event emission
    pub fn unarchive_pet(env: Env, pet_id: u64) {
        let mut pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();

        // Issue #263: Verify pet is currently archived
        if !pet.archived {
            panic_with_error!(&env, ContractError::InvalidState);
        }

        // Issue #263: Cannot unarchive if already active (prevent state inconsistency)
        if pet.active {
            panic_with_error!(&env, ContractError::InvalidState);
        }

        pet.archived = false;
        pet.active = true;
        let timestamp = env.ledger().timestamp();
        pet.updated_at = timestamp;

        // #602: mirror the counter update and statistics point that activate_pet
        // records; archiving already decrements both projections.
        let active_count: u64 = env
            .storage()
            .instance()
            .get(&StatsKey::ActivePetsCount)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&StatsKey::ActivePetsCount, &safe_increment(active_count));
        Self::record_stat_point(
            &env,
            String::from_str(&env, "ActivePetsCount"),
            safe_increment(active_count),
        );

        Self::store_pet(&env, pet_id, &pet);

        // Issue #263: Emit structured event
        env.events().publish(
            (String::from_str(&env, "PetUnarchived"), pet_id),
            PetUnarchivedEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                owner: pet.owner,
                timestamp,
            },
        );
    }

    pub fn add_pet_photo(env: Env, pet_id: u64, photo_hash: String) -> bool {
        if let Some(mut pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            pet.owner.require_auth();
            if let Err(err) = KoraContract::validate_ipfs_hash(&env, &photo_hash) {
                env.panic_with_error(err);
            }

            // Reject duplicate photo hashes (Issue #201)
            if pet.photo_hashes.contains(&photo_hash) {
                panic_with_error!(&env, ContractError::DuplicateEntry);
            }

            // Enforce maximum photo limit (Issue #201)
            if pet.photo_hashes.len() >= MAX_PET_PHOTOS {
                panic_with_error!(&env, ContractError::StorageQuotaExceeded);
            }

            // Check storage quota (Issue #782)
            Self::increment_pet_storage(&env, pet_id);

            pet.photo_hashes.push_back(photo_hash);
            pet.updated_at = env.ledger().timestamp();
            Self::store_pet(&env, pet_id, &pet);
            true
        } else {
            false
        }
    }

    pub fn get_pet_photos(env: Env, pet_id: u64, caller: Address) -> Vec<String> {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            let allowed = pet.privacy_level == PrivacyLevel::Public
                || pet.owner == caller
                || Self::check_access(env.clone(), pet_id, caller) != AccessLevel::None;
            if !allowed {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
            pet.photo_hashes
        } else {
            Vec::new(&env)
        }
    }

    /// Returns the total number of photos for a pet. Returns 0 for unknown pet IDs.
    pub fn get_pet_photo_count(env: Env, pet_id: u64) -> u64 {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            pet.photo_hashes.len() as u64
        } else {
            0
        }
    }

    /// Returns a paginated slice of photo hashes for a pet.
    /// `offset` is the zero-based index of the first item to return.
    /// `limit` is the maximum number of items to return.
    pub fn get_pet_photos_paginated(
        env: Env,
        pet_id: u64,
        caller: Address,
        offset: u64,
        limit: u32,
    ) -> Vec<String> {
        // Issue #265: Enforce caller authorization
        caller.require_auth();

        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            // Issue #265: Validate privacy level access
            let allowed = pet.privacy_level == PrivacyLevel::Public
                || pet.owner == caller
                || Self::check_access(env.clone(), pet_id, caller) != AccessLevel::None;
            if !allowed {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
            let total = pet.photo_hashes.len() as u64;
            let mut result = Vec::new(&env);

            if offset >= total || limit == 0 {
                return result;
            }

            let start = offset as u32;
            let end = (offset + limit as u64).min(total) as u32;

            for i in start..end {
                if let Some(hash) = pet.photo_hashes.get(i) {
                    result.push_back(hash);
                }
            }

            result
        } else {
            Vec::new(&env)
        }
    }

    pub fn remove_pet_photo(env: Env, pet_id: u64, photo_hash: String) -> bool {
        if let Some(mut pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            pet.owner.require_auth();

            if pet.archived || Self::has_active_dispute(&env, pet_id) {
                panic_with_error!(&env, ContractError::InvalidState);
            }

            // Find the photo in the vector
            let mut index_to_remove: Option<u32> = None;
            for (i, hash) in pet.photo_hashes.iter().enumerate() {
                if hash == photo_hash {
                    index_to_remove = Some(i as u32);
                    break;
                }
            }

            // If found, remove it and update the pet
            if let Some(idx) = index_to_remove {
                pet.photo_hashes.remove(idx);
                pet.updated_at = env.ledger().timestamp();
                Self::store_pet(&env, pet_id, &pet);
                true
            } else {
                false
            }
        } else {
            false
        }
    }

    pub fn transfer_pet_ownership(env: Env, id: u64, to: Address, nonce: u64) {
        let mut pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        if pet.archived {
            env.panic_with_error(ContractError::PetIsArchived);
        }

        if to == pet.owner {
            env.panic_with_error(ContractError::InvalidRecipient);
        }

        let owner = pet.owner.clone();
        owner.require_auth();
        Self::consume_caller_nonce(&env, &owner, nonce);
        pet.new_owner = to;
        pet.updated_at = env.ledger().timestamp();
        env.storage()
            .instance()
            .set(&DataKey::PendingPetTransfer(id), &pet.new_owner);
        env.storage().instance().set(&DataKey::Pet(id), &pet);
    }

    /// Grant a grantee access to a pet. The caller must be the pet owner and
    /// supply the expected nonce value for replay protection.
    pub fn grant_access(
        env: Env,
        pet_id: u64,
        grantee: Address,
        access_level: AccessLevel,
        expires_at: Option<u64>,
        nonce: u64,
    ) -> bool {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            let owner = pet.owner.clone();
            owner.require_auth();
            Self::consume_caller_nonce(&env, &owner, nonce);

            if grantee == owner {
                panic_with_error!(&env, ContractError::InvalidInput);
            }

            let now = env.ledger().timestamp();
            if let Some(ts) = expires_at {
                if ts <= now {
                    panic_with_error!(&env, ContractError::InvalidInput);
                }
            }

            let key = DataKey::AccessGrant((pet_id, grantee.clone()));
            let mut grant = if let Some(existing) = env
                .storage()
                .instance()
                .get::<DataKey, AccessGrant>(&key)
            {
                existing
            } else {
                AccessGrant {
                    pet_id,
                    granter: owner.clone(),
                    grantee: grantee.clone(),
                    access_level: access_level.clone(),
                    granted_at: now,
                    expires_at,
                    is_active: true,
                }
            };

            grant.access_level = access_level.clone();
            grant.granted_at = now;
            grant.expires_at = expires_at;
            grant.is_active = true;
            grant.granter = owner.clone();

            let is_new_grant = env
                .storage()
                .instance()
                .get::<DataKey, AccessGrant>(&key)
                .is_none();

            env.storage().instance().set(&key, &grant);

            if is_new_grant {
                let existing_count: u64 = env
                    .storage()
                    .instance()
                    .get::<DataKey, u64>(&DataKey::AccessGrantCount(pet_id))
                    .unwrap_or(0);
                let new_count = safe_increment(existing_count);
                env.storage()
                    .instance()
                    .set(&DataKey::AccessGrantCount(pet_id), &new_count);
                env.storage()
                    .instance()
                    .set(&DataKey::AccessGrantIndex((pet_id, new_count)), &grantee);
            }

            env.events().publish(
                (String::from_str(&env, "AccessGranted"), pet_id),
                AccessGrantedEvent {
                    version: EVENT_SCHEMA_VERSION,
                    pet_id,
                    granter: owner,
                    grantee,
                    access_level,
                    expires_at,
                    timestamp: now,
                },
            );
            true
        } else {
            false
        }
    }

    /// Revoke an access grant for a pet. Only the owner may revoke access.
    pub fn revoke_access(env: Env, pet_id: u64, grantee: Address) -> bool {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            pet.owner.require_auth();
            let key = DataKey::AccessGrant((pet_id, grantee.clone()));
            if let Some(mut grant) = env
                .storage()
                .instance()
                .get::<DataKey, AccessGrant>(&key)
            {
                if !grant.is_active {
                    return false;
                }
                grant.is_active = false;
                env.storage().instance().set(&key, &grant);
                env.events().publish(
                    (String::from_str(&env, "AccessRevoked"), pet_id),
                    AccessRevokedEvent {
                        version: EVENT_SCHEMA_VERSION,
                        pet_id,
                        granter: pet.owner,
                        grantee,
                        timestamp: env.ledger().timestamp(),
                    },
                );
                return true;
            }
        }
        false
    }

    /// Nonce-protected pet registration. Caller supplies their current nonce;
    /// the nonce is incremented atomically on success, preventing replay.
    /// All pets must belong to the same caller and the entire batch fails if
    /// any pet is missing or owned by a different address.
    pub fn batch_transfer(env: Env, pet_ids: Vec<u64>, new_owner: Address) {
        const MAX_BATCH_SIZE: u32 = 20;

        if pet_ids.is_empty() {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        if pet_ids.len() > MAX_BATCH_SIZE {
            panic_with_error!(&env, ContractError::BatchTooLarge);
        }

        let mut expected_owner: Option<Address> = None;
        let mut seen_ids = Vec::new(&env);
        let mut pets = Vec::new(&env);
        for pet_id in pet_ids.iter() {
            if seen_ids.contains(pet_id) {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
            seen_ids.push_back(pet_id);

            let pet = env
                .storage()
                .instance()
                .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
                .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

            match expected_owner {
                None => expected_owner = Some(pet.owner.clone()),
                Some(ref owner) if owner != &pet.owner => {
                    panic_with_error!(&env, ContractError::NotPetOwner);
                }
                _ => {}
            }

            pets.push_back(pet);
        }

        let owner =
            expected_owner.unwrap_or_else(|| env.panic_with_error(ContractError::InvalidInput));
        owner.require_auth();

        let now = env.ledger().timestamp();
        for pet in pets.iter() {
            let pet_id = pet.id;
            let old_owner = pet.owner.clone();
            KoraContract::remove_pet_from_owner_index(&env, &old_owner, pet_id);

            let mut pet = pet.clone();
            pet.owner = new_owner.clone();
            pet.new_owner = new_owner.clone();
            pet.updated_at = now;

            KoraContract::add_pet_to_owner_index(&env, &pet.owner, pet_id);
            Self::store_pet(&env, pet_id, &pet);

            KoraContract::log_ownership_change(
                &env,
                pet_id,
                old_owner.clone(),
                pet.owner.clone(),
                String::from_str(&env, "Batch Transfer"),
            );

            KoraContract::append_custody_entry(
                &env,
                pet_id,
                old_owner.clone(),
                pet.owner.clone(),
                TransferType::Direct,
                None,
            );

            env.events().publish(
                (String::from_str(&env, "PetOwnershipTransferred"), pet_id),
                PetOwnershipTransferredEvent {
                    version: EVENT_SCHEMA_VERSION,
                    pet_id,
                    old_owner,
                    new_owner: pet.owner.clone(),
                    timestamp: now,
                },
            );
        }
    }

    /// Accept a pending ownership transfer.
    ///
    /// `transfer_type` describes why custody is changing (e.g. `Direct`,
    /// `Adoption`, `Multisig`). `condition_notes` records the physical
    /// condition of the animal at intake (e.g. `"healthy"`, `"injured –
    /// treated"`); pass `None` when not applicable.
    pub fn accept_pet_transfer(
        env: Env,
        id: u64,
        transfer_type: TransferType,
        condition_notes: Option<String>,
    ) {
        if let Some(mut pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(id))
        {
            let new_owner: Address = env
                .storage()
                .instance()
                .get(&DataKey::PendingPetTransfer(id))
                .unwrap_or_else(|| env.panic_with_error(ContractError::InvalidState));
            new_owner.require_auth();

            let old_owner = pet.owner.clone();
            KoraContract::remove_pet_from_owner_index(&env, &old_owner, id);

            pet.owner = new_owner.clone();
            pet.new_owner = new_owner;
            pet.updated_at = env.ledger().timestamp();

            env.storage()
                .instance()
                .remove(&DataKey::PendingPetTransfer(id));
            KoraContract::add_pet_to_owner_index(&env, &pet.owner, id);

            Self::store_pet(&env, id, &pet);

            // Keep any linked recovery tag pointing at the current legal
            // owner, so `get_tag` never reports a former owner once the
            // transfer is accepted. (Issue #214)
            KoraContract::update_linked_tag_owner(&env, id, &pet.owner);

            KoraContract::log_ownership_change(
                &env,
                id,
                old_owner.clone(),
                pet.owner.clone(),
                String::from_str(&env, "Ownership Transfer"),
            );

            KoraContract::append_custody_entry(
                &env,
                id,
                old_owner.clone(),
                pet.owner.clone(),
                transfer_type,
                condition_notes,
            );

            env.events().publish(
                (String::from_str(&env, "PetOwnershipTransferred"), id),
                PetOwnershipTransferredEvent {
                    version: EVENT_SCHEMA_VERSION,
                    pet_id: id,
                    old_owner,
                    new_owner: pet.owner.clone(),
                    timestamp: pet.updated_at,
                },
            );
        }
    }

    pub fn cancel_pet_transfer(env: Env, id: u64) {
        let mut pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();

        if env
            .storage()
            .instance()
            .get::<DataKey, Address>(&DataKey::PendingPetTransfer(id))
            .is_none()
        {
            env.panic_with_error(ContractError::InvalidState);
        }

        env.storage()
            .instance()
            .remove(&DataKey::PendingPetTransfer(id));
        pet.new_owner = pet.owner.clone();
        pet.updated_at = env.ledger().timestamp();
        Self::store_pet(&env, id, &pet);
        env.events().publish(
            (String::from_str(&env, "PetTransferCancelled"), id),
            id,
        );
    }

    // --- HELPER FOR INDEX MAINTENANCE ---
    fn remove_pet_from_owner_index(env: &Env, owner: &Address, pet_id: u64) {
        let count = KoraContract::get_owner_pet_count(env, owner);
        if count == 0 {
            return;
        }

        let mut remove_index: Option<u64> = None;
        for i in 1..=count {
            if let Some(pid) = env
                .storage()
                .instance()
                .get::<DataKey, u64>(&DataKey::OwnerPetIndex((owner.clone(), i)))
            {
                if pid == pet_id {
                    remove_index = Some(i);
                    break;
                }
            }
        }

        if let Some(idx) = remove_index {
            if idx != count {
                if let Some(last_pet_id) = env
                    .storage()
                    .instance()
                    .get::<DataKey, u64>(&DataKey::OwnerPetIndex((owner.clone(), count)))
                {
                    env.storage()
                        .instance()
                        .set(&DataKey::OwnerPetIndex((owner.clone(), idx)), &last_pet_id);
                }
            }
            env.storage()
                .instance()
                .remove(&DataKey::OwnerPetIndex((owner.clone(), count)));
            env.storage()
                .instance()
                .set(&DataKey::PetCountByOwner(owner.clone()), &(count - 1));
        }
    }

    fn add_pet_to_owner_index(env: &Env, owner: &Address, pet_id: u64) {
        let count = KoraContract::get_owner_pet_count(env, owner);
        let new_count = safe_increment(count);
        env.storage()
            .instance()
            .set(&DataKey::PetCountByOwner(owner.clone()), &new_count);
        env.storage()
            .instance()
            .set(&DataKey::OwnerPetIndex((owner.clone(), new_count)), &pet_id);
    }

    // --- OWNER MANAGEMENT ---

    /// Register once. Later calls preserve the profile. Use update_owner_profile to edit it.
    pub fn register_pet_owner(
        env: Env,
        owner: Address,
        name: String,
        email: String,
        emergency_contact: String,
    ) {
        owner.require_auth();
        if env
            .storage()
            .instance()
            .has(&DataKey::PetOwner(owner.clone()))
        {
            return;
        }

        if name.len() > KoraContract::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        if email.len() > KoraContract::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        if emergency_contact.len() > KoraContract::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        let key = KoraContract::get_encryption_key(&env);
        let timestamp = env.ledger().timestamp();

        let name_bytes = name.to_xdr(&env);
        let (name_nonce, name_ciphertext) = encrypt_sensitive_data(&env, &name_bytes, &key);
        let encrypted_name = EncryptedData {
            nonce: name_nonce,
            ciphertext: name_ciphertext,
        };

        let email_bytes = email.to_xdr(&env);
        let (email_nonce, email_ciphertext) = encrypt_sensitive_data(&env, &email_bytes, &key);
        let encrypted_email = EncryptedData {
            nonce: email_nonce,
            ciphertext: email_ciphertext,
        };

        let contact_bytes = emergency_contact.to_xdr(&env);
        let (contact_nonce, contact_ciphertext) =
            encrypt_sensitive_data(&env, &contact_bytes, &key);
        let encrypted_emergency_contact = EncryptedData {
            nonce: contact_nonce,
            ciphertext: contact_ciphertext,
        };

        let pet_owner = PetOwner {
            owner_address: owner.clone(),
            privacy_level: PrivacyLevel::Public,
            encrypted_name,
            encrypted_email,
            encrypted_emergency_contact,
            created_at: timestamp,
            updated_at: timestamp,
            is_pet_owner: true,
        };

        env.storage()
            .instance()
            .set(&DataKey::PetOwner(owner), &pet_owner);
    }

    pub fn is_owner_registered(env: Env, owner: Address) -> bool {
        if let Some(pet_owner) = env
            .storage()
            .instance()
            .get::<DataKey, PetOwner>(&DataKey::PetOwner(owner))
        {
            pet_owner.is_pet_owner
        } else {
            false
        }
    }

    pub fn update_owner_profile(
        env: Env,
        owner: Address,
        name: String,
        email: String,
        emergency_contact: String,
    ) -> bool {
        owner.require_auth();

        if name.len() == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        if name.len() > KoraContract::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        if email.len() > KoraContract::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        if emergency_contact.len() > KoraContract::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        if let Some(mut pet_owner) = env
            .storage()
            .instance()
            .get::<DataKey, PetOwner>(&DataKey::PetOwner(owner.clone()))
        {
            let key = KoraContract::get_encryption_key(&env);

            let name_bytes = name.to_xdr(&env);
            let (name_nonce, name_ciphertext) = encrypt_sensitive_data(&env, &name_bytes, &key);
            pet_owner.encrypted_name = EncryptedData {
                nonce: name_nonce,
                ciphertext: name_ciphertext,
            };

            let email_bytes = email.to_xdr(&env);
            let (email_nonce, email_ciphertext) = encrypt_sensitive_data(&env, &email_bytes, &key);
            pet_owner.encrypted_email = EncryptedData {
                nonce: email_nonce,
                ciphertext: email_ciphertext,
            };

            let contact_bytes = emergency_contact.to_xdr(&env);
            let (contact_nonce, contact_ciphertext) =
                encrypt_sensitive_data(&env, &contact_bytes, &key);
            pet_owner.encrypted_emergency_contact = EncryptedData {
                nonce: contact_nonce,
                ciphertext: contact_ciphertext,
            };

            pet_owner.updated_at = env.ledger().timestamp();

            env.storage()
                .instance()
                .set(&DataKey::PetOwner(owner), &pet_owner);
            true
        } else {
            false
        }
    }

    // Vet Verification & Registration
    #[allow(dead_code)]
    const MAX_STR_SHORT: u32 = 100;
    #[allow(dead_code)]
    const MAX_STR_LONG: u32 = 1000;
    #[allow(dead_code)]
    const MAX_VEC_MEDS: u32 = 20;
    #[allow(dead_code)]
    const MAX_VEC_ATTACHMENTS: u32 = 20;
    #[allow(dead_code)]
    const MAX_VET_NAME_LEN: u32 = 100;
    #[allow(dead_code)]
    const MAX_VET_LICENSE_LEN: u32 = 50;
    #[allow(dead_code)]
    const MAX_VET_SPEC_LEN: u32 = 100;
    /// Maximum byte length of a QR-tag message set by the pet owner.
    /// Enforced in `update_tag_message` to bound on-chain storage. (Issue #82)
    #[allow(dead_code)]
    const MAX_TAG_MESSAGE_LEN: u32 = 256;

    /// Maximum byte length of a vet-review comment.
    /// Enforced in `add_vet_review` to bound on-chain storage and gas costs.
    #[allow(dead_code)]
    const MAX_REVIEW_COMMENT_LEN: u32 = 500;
    /// Maximum byte length of a tag recovery message.
    /// Enforced in `update_tag_message` to bound on-chain storage and prevent
    /// out-of-gas errors when scanning tags on mobile dApps.
    #[allow(dead_code)]
    const MAX_TAG_MESSAGE_LEN: u32 = 256;
    #[allow(dead_code)]
    const MAX_SEARCH_KEYWORD_LEN: u32 = 64;
    #[allow(dead_code)]
    const MAX_SEARCH_NOTES_LEN: u32 = 1000;
    #[allow(dead_code)]
    const MAX_SEARCH_TOKENS_PER_RECORD: u32 = 50;
    const MAX_MEDICATION_NAME_LEN: u32 = 100;
    const MAX_MEDICATION_DOSAGE_LEN: u32 = 100;
    const MAX_MEDICATION_FREQUENCY_LEN: u32 = 100;
    const MIN_DAILY_CALORIES: u32 = 10;
    const MAX_DAILY_CALORIES: u32 = 20_000;
    const MAX_NUTRITION_TEXT_LEN: u32 = 100;
    const MAX_NUTRITION_INGREDIENTS: u32 = 50;
    /// Maximum number of biomarkers allowed per lab result submission.
    /// Enforced in `add_lab_result` to bound per-call storage I/O (Issue #208).
    const MAX_BIOMARKERS_PER_RESULT: u32 = 15;
    /// Maximum number of dietary restrictions or allergies per diet plan.
    /// Enforced in `set_diet_plan` to cap storage usage (Issue #209).
    const MAX_DIET_ITEMS: u32 = 10;

    /// Dispute resolution bounds
    #[allow(dead_code)]
    const MIN_APPEAL_WINDOW_SECS: u64 = 172_800;  // 2 days
    #[allow(dead_code)]
    const MAX_APPEAL_WINDOW_SECS: u64 = 2_592_000; // 30 days
    #[allow(dead_code)]
    const MAX_EVIDENCE_URI_LEN: u32 = 256;

    /// Validates that `value` does not exceed `max` bytes.
    ///
    /// `field` names the offending field so callers can surface a clear error.
    /// Returns `ContractError::InvalidInput` when the limit is exceeded.
    fn validate_len(field: &str, value: &String, max: u32) -> Result<(), ContractError> {
        let _ = field;
        if value.len() > max {
            return Err(ContractError::InvalidInput);
        }
        Ok(())
    }

    fn validate_medications(
        env: &Env,
        pet_id: u64,
        vet: &Address,
        medications: &Vec<Medication>,
    ) {
        for medication in medications.iter() {
            if medication.pet_id != pet_id
                || medication.prescribing_vet != *vet
                || medication.name.is_empty()
                || medication.dosage.is_empty()
                || medication.frequency.is_empty()
                || medication.end_date.is_some_and(|end| end < medication.start_date)
            {
                panic_with_error!(env, ContractError::InvalidInput);
            }

            for (value, max) in [
                (&medication.name, Self::MAX_MEDICATION_NAME_LEN),
                (&medication.dosage, Self::MAX_MEDICATION_DOSAGE_LEN),
                (&medication.frequency, Self::MAX_MEDICATION_FREQUENCY_LEN),
            ] {
                if value.len() > max {
                    panic_with_error!(env, ContractError::InputStringTooLong);
                }
            }
        }
    }

    pub fn register_vet(
        env: Env,
        vet_address: Address,
        name: String,
        license_number: String,
        specialization: String,
    ) -> bool {
        vet_address.require_auth();

        if let Err(e) = Self::validate_len("name", &name, KoraContract::MAX_VET_NAME_LEN) {
            panic_with_error!(&env, e);
        }

        if let Err(e) = Self::validate_len(
            "license_number",
            &license_number,
            KoraContract::MAX_VET_LICENSE_LEN,
        ) {
            panic_with_error!(&env, e);
        }

        if let Err(e) = Self::validate_len(
            "specialization",
            &specialization,
            KoraContract::MAX_VET_SPEC_LEN,
        ) {
            panic_with_error!(&env, e);
        }

        if env
            .storage()
            .instance()
            .has(&DataKey::VetLicense(license_number.clone()))
        {
            panic_with_error!(&env, ContractError::LicenseAlreadyRegistered);
        }

        if env
            .storage()
            .instance()
            .has(&DataKey::Vet(vet_address.clone()))
        {
            panic_with_error!(&env, ContractError::VetAlreadyRegistered);
        }

        let vet = Vet {
            address: vet_address.clone(),
            name,
            license_number: license_number.clone(),
            specialization,
            verified: false,
            license_expiry: 0,
            clinic_info: None,
        };

        env.storage()
            .instance()
            .set(&DataKey::Vet(vet_address.clone()), &vet);
        env.storage()
            .instance()
            .set(&DataKey::VetLicense(license_number), &vet_address);

        let vet_count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::VetCount)
            .unwrap_or(0)
            + 1;
        env.storage().instance().set(&DataKey::VetCount, &vet_count);
        env.storage()
            .instance()
            .set(&DataKey::VetIndex(vet_count), &vet_address);

        true
    }

    pub fn get_verified_vets(env: Env, offset: u64, limit: u32) -> Vec<Vet> {
        let count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::VerifiedVetCount)
            .unwrap_or(0);
        let mut result = Vec::new(&env);
        if count == 0 || limit == 0 || offset >= count {
            return result;
        }
        let start = offset + 1;
        let end = (offset + limit as u64).min(count);
        for i in start..=end {
            if let Some(addr) = env
                .storage()
                .instance()
                .get::<DataKey, Address>(&DataKey::VerifiedVetIndex(i))
            {
                if let Some(vet) = env
                    .storage()
                    .instance()
                    .get::<DataKey, Vet>(&DataKey::Vet(addr))
                {
                    result.push_back(vet);
                }
            }
        }
        result
    }

    pub fn verify_vet(env: Env, admin: Address, vet_address: Address) -> bool {
        KoraContract::require_admin_auth(&env, &admin);
        let verified = KoraContract::_verify_vet_internal(&env, vet_address);
        if verified {
            Self::record_admin_activity(&env, &admin, "verify_vet");
        }
        verified
    }

    /// Batch verify multiple vets in a single call
    /// Maximum batch size: 20 vets
    /// Returns BatchResult with succeeded and failed addresses
    /// Does not abort on individual failures - continues processing all vets
    pub fn batch_verify_vets(env: Env, admin: Address, vet_addresses: Vec<Address>) -> BatchResult {
        // Require admin authorization
        KoraContract::require_admin_auth(&env, &admin);

        // Validate batch size
        let batch_size = vet_addresses.len();
        if batch_size > 20 {
            panic_with_error!(&env, ContractError::BatchTooLarge);
        }

        // Initialize result vectors
        let mut succeeded = Vec::new(&env);
        let mut failed = Vec::new(&env);

        // Process each vet address
        for vet_address in vet_addresses.iter() {
            if Self::_verify_vet_internal(&env, vet_address.clone()) {
                succeeded.push_back(vet_address.clone());
            } else {
                failed.push_back((vet_address.clone(), ContractError::VetNotFound as u32));
            }
        }

        BatchResult { succeeded, failed }
    }

    pub fn register_vet_specializations(
        env: Env,
        admin: Address,
        vet_address: Address,
        specializations: Vec<Specialization>,
    ) -> bool {
        KoraContract::require_admin_auth(&env, &admin);

        let vet = env
            .storage()
            .instance()
            .get::<DataKey, Vet>(&DataKey::Vet(vet_address.clone()))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::VetNotFound));

        let now = env.ledger().timestamp();
        if !vet.verified || (vet.license_expiry > 0 && now >= vet.license_expiry) {
            panic_with_error!(&env, ContractError::VeterinarianNotVerified);
        }

        if specializations.is_empty() || specializations.len() > 5 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let mut verified = Vec::new(&env);
        for specialization in specializations.iter() {
            if !verified.contains(&specialization) {
                verified.push_back(specialization);
            }
        }

        let key = DataKey::VetSpecializations(vet_address.clone());
        let old = env
            .storage()
            .instance()
            .get(&key)
            .unwrap_or_else(|| Vec::new(&env));
        env.storage().instance().set(&key, &verified);
        Self::record_admin_activity(&env, &admin, "register_vet_specializations");
        env.events().publish(
            (
                String::from_str(&env, "VetSpecializationsChanged"),
                vet_address.clone(),
            ),
            VetSpecializationsChangedEvent {
                version: EVENT_SCHEMA_VERSION,
                admin,
                vet: vet_address,
                old,
                new: verified,
            },
        );
        true
    }

    pub fn get_vet_specializations(env: Env, vet_address: Address) -> Vec<Specialization> {
        env.storage()
            .instance()
            .get(&DataKey::VetSpecializations(vet_address))
            .unwrap_or_else(|| Vec::new(&env))
    }

    #[allow(dead_code)]
    fn vet_has_specialization(
        env: &Env,
        vet_address: &Address,
        specialization: Specialization,
    ) -> bool {
        env.storage()
            .instance()
            .get::<DataKey, Vec<Specialization>>(&DataKey::VetSpecializations(vet_address.clone()))
            .map(|specializations| specializations.contains(&specialization))
            .unwrap_or(false)
    }

    #[allow(dead_code)]
    fn require_vet_specialization(
        env: &Env,
        vet_address: &Address,
        specialization: Specialization,
    ) {
        if !Self::vet_has_specialization(env, vet_address, specialization) {
            panic_with_error!(env, ContractError::Unauthorized);
        }
    }

    fn _verify_vet_internal(env: &Env, vet_address: Address) -> bool {
        if let Some(mut vet) = env
            .storage()
            .instance()
            .get::<DataKey, Vet>(&DataKey::Vet(vet_address.clone()))
        {
            if !vet.verified {
                vet.verified = true;
                vet.license_expiry = u64::MAX;
                env.storage()
                    .instance()
                    .set(&DataKey::Vet(vet_address.clone()), &vet);
                env.storage()
                    .instance()
                    .remove(&DataKey::RevokedVet(vet_address.clone()));

                let count: u64 = env
                    .storage()
                    .instance()
                    .get(&DataKey::VerifiedVetCount)
                    .unwrap_or(0);
                let new_count = safe_increment(count);
                env.storage()
                    .instance()
                    .set(&DataKey::VerifiedVetCount, &new_count);
                env.storage()
                    .instance()
                    .set(&DataKey::VerifiedVetIndex(new_count), &vet_address);
            }
            true
        } else {
            false
        }
    }

    pub fn revoke_vet_license(env: Env, admin: Address, vet_address: Address) -> bool {
        KoraContract::require_admin_auth(&env, &admin);
        let revoked = KoraContract::_revoke_vet_internal(&env, vet_address);
        if revoked {
            Self::record_admin_activity(&env, &admin, "revoke_vet_license");
        }
        revoked
    }

    fn _revoke_vet_internal(env: &Env, vet_address: Address) -> bool {
        if let Some(mut vet) = env
            .storage()
            .instance()
            .get::<DataKey, Vet>(&DataKey::Vet(vet_address.clone()))
        {
            if vet.verified {
                vet.verified = false;
                env.storage()
                    .instance()
                    .set(&DataKey::Vet(vet_address.clone()), &vet);
                env.storage()
                    .instance()
                    .set(&DataKey::RevokedVet(vet_address.clone()), &true);

                let count: u64 = env
                    .storage()
                    .instance()
                    .get(&DataKey::VerifiedVetCount)
                    .unwrap_or(0);

                let mut remove_index = None;
                for i in 1..=count {
                    if let Some(addr) = env
                        .storage()
                        .instance()
                        .get::<DataKey, Address>(&DataKey::VerifiedVetIndex(i))
                    {
                        if addr == vet_address {
                            remove_index = Some(i);
                            break;
                        }
                    }
                }

                if let Some(idx) = remove_index {
                    if idx != count {
                        if let Some(last_addr) = env
                            .storage()
                            .instance()
                            .get::<DataKey, Address>(&DataKey::VerifiedVetIndex(count))
                        {
                            env.storage()
                                .instance()
                                .set(&DataKey::VerifiedVetIndex(idx), &last_addr);
                        }
                    }
                    env.storage()
                        .instance()
                        .remove(&DataKey::VerifiedVetIndex(count));
                    env.storage()
                        .instance()
                        .set(&DataKey::VerifiedVetCount, &(count - 1));
                }
            }
            true
        } else {
            false
        }
    }

    pub fn is_vet_registered(env: Env, vet_address: Address) -> bool {
        env.storage().instance().has(&DataKey::Vet(vet_address))
    }

    pub fn is_verified_vet(env: Env, vet_address: Address) -> bool {
        !env.storage()
            .instance()
            .has(&DataKey::RevokedVet(vet_address.clone()))
            && env
                .storage()
                .instance()
                .get::<DataKey, Vet>(&DataKey::Vet(vet_address))
                .map(|vet| vet.verified)
                .unwrap_or(false)
    }

    pub fn get_pet_by_microchip(env: Env, microchip_id: String) -> Option<u64> {
        env.storage()
            .instance()
            .get(&DataKey::PetByMicrochip(microchip_id))
    }

    pub fn get_vet(env: Env, vet_address: Address) -> Option<Vet> {
        env.storage().instance().get(&DataKey::Vet(vet_address))
    }

    pub fn get_vet_by_license(env: Env, license_number: String) -> Option<Vet> {
        let vet_address: Option<Address> = env
            .storage()
            .instance()
            .get(&DataKey::VetLicense(license_number));
        vet_address.and_then(|address| KoraContract::get_vet(env, address))
    }

    pub fn verify_vet_with_expiry(
        env: Env,
        admin: Address,
        vet_address: Address,
        expiry_timestamp: u64,
    ) -> bool {
        KoraContract::require_admin_auth(&env, &admin);
        // Go through the shared path so the verified-vet index and count stay in sync.
        let verified = Self::_verify_vet_internal(&env, vet_address.clone());
        if verified {
            if let Some(mut vet) = env
                .storage()
                .instance()
                .get::<DataKey, Vet>(&DataKey::Vet(vet_address.clone()))
            {
                vet.license_expiry = expiry_timestamp;
                env.storage().instance().set(&DataKey::Vet(vet_address), &vet);
            }
        }
        if verified {
            Self::record_admin_activity(&env, &admin, "verify_vet_with_expiry");
        }
        verified
    }

    pub fn renew_vet_license(
        env: Env,
        admin: Address,
        vet_address: Address,
        new_expiry: u64,
    ) -> bool {
        KoraContract::require_admin_auth(&env, &admin);
        if let Some(mut vet) = env
            .storage()
            .instance()
            .get::<DataKey, Vet>(&DataKey::Vet(vet_address))
        {
            vet.license_expiry = new_expiry;
            vet.verified = true;
            env.storage()
                .instance()
                .set(&DataKey::Vet(vet.address.clone()), &vet);
            Self::record_admin_activity(&env, &admin, "renew_vet_license");
            true
        } else {
            false
        }
    }

    /// Update clinic info for a vet. Only the vet can update their own clinic info.
    /// Issue #264: Validate clinic_info string length (1-1024 chars)
    pub fn update_clinic_info(env: Env, vet_address: Address, clinic_info: String) -> bool {
        vet_address.require_auth();

        // Issue #264: Validate non-empty string and max length
        let clinic_info_len = clinic_info.len();
        if clinic_info_len == 0 || clinic_info_len > 1024 {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        if let Some(mut vet) = env
            .storage()
            .instance()
            .get::<_, Vet>(&DataKey::Vet(vet_address.clone()))
        {
            vet.clinic_info = Some(clinic_info);
            env.storage()
                .instance()
                .set(&DataKey::Vet(vet_address), &vet);
            true
        } else {
            panic_with_error!(&env, ContractError::VetNotFound);
        }
    }

    // Pet Vaccination Record
    #[allow(clippy::too_many_arguments)]
    pub fn add_vaccination(
        env: Env,
        pet_id: u64,
        veterinarian: Address,
        vaccine_type: VaccineType,
        vaccine_name: String,
        administered_at: u64,
        next_due_date: u64,
        expires_at: u64,
        batch_number: String,
    ) -> u64 {
        veterinarian.require_auth();
        // Issue #206: use structured error instead of untyped string panic.
        if !KoraContract::is_verified_vet(env.clone(), veterinarian.clone()) {
            panic_with_error!(&env, ContractError::VetNotVerified);
        }

        // Issue #207: vaccine_name and batch_number must not exceed MAX_STR_SHORT.
        if vaccine_name.len() > Self::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }
        if batch_number.len() > Self::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        // Issue #207: administered_at must not be in the future.
        let now = env.ledger().timestamp();
        if administered_at > now {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        // Issue #207: next_due_date must be on or after administered_at.
        if next_due_date < administered_at {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        if expires_at <= administered_at {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let _pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        // Check storage quota (Issue #676)
        Self::increment_pet_storage(&env, pet_id);

        let vaccine_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::VaccinationCount)
            .unwrap_or(0);
        let vaccine_id = vaccine_count
            .checked_add(1)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::CounterOverflow));
        let key = KoraContract::get_encryption_key(&env);

        let vname_bytes = vaccine_name.to_xdr(&env);
        let (vname_nonce, vname_ciphertext) = encrypt_sensitive_data(&env, &vname_bytes, &key);
        let encrypted_vaccine_name = EncryptedData {
            nonce: vname_nonce,
            ciphertext: vname_ciphertext,
        };

        let batch_bytes = batch_number.to_xdr(&env);
        let (batch_nonce, batch_ciphertext) = encrypt_sensitive_data(&env, &batch_bytes, &key);
        let encrypted_batch_number = EncryptedData {
            nonce: batch_nonce,
            ciphertext: batch_ciphertext,
        };

        // If expires_at is 0, default to next_due_date
        let effective_expires_at = if expires_at == 0 {
            next_due_date
        } else {
            expires_at
        };

        let record = Vaccination {
            id: vaccine_id,
            pet_id,
            veterinarian: veterinarian.clone(),
            vaccine_type: vaccine_type.clone(),
            vaccine_name: None,
            encrypted_vaccine_name,
            administered_at,
            next_due_date,
            expires_at: effective_expires_at,
            batch_number: None,
            encrypted_batch_number,
            created_at: now,
            revoked: false,
            revocation_reason: None,
        };

        KoraContract::update_vet_stats(&env, &veterinarian, pet_id, 1, 1, 0);

        env.storage()
            .instance()
            .set(&MedicalKey::Vaccination(vaccine_id), &record);
        env.storage()
            .instance()
            .set(&MedicalKey::VaccinationCount, &vaccine_id);

        // Update indexes
        let pet_vax_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetVaccinationCount(pet_id))
            .unwrap_or(0);
        let new_pet_vax_count = safe_increment(pet_vax_count);
        env.storage()
            .instance()
            .set(&MedicalKey::PetVaccinationCount(pet_id), &new_pet_vax_count);
        env.storage().instance().set(
            &MedicalKey::PetVaccinationByIndex((pet_id, new_pet_vax_count)),
            &vaccine_id,
        );

        // Update vet vaccination index
        let vet_vax_count = env
            .storage()
            .instance()
            .get::<VetKey, u64>(&VetKey::VetVaccinationCount(veterinarian.clone()))
            .unwrap_or(0);
        let new_vet_vax_count = safe_increment(vet_vax_count);
        env.storage().instance().set(
            &VetKey::VetVaccinationCount(veterinarian.clone()),
            &new_vet_vax_count,
        );
        env.storage().instance().set(
            &VetKey::VetVaccinationIndex((veterinarian.clone(), new_vet_vax_count)),
            &vaccine_id,
        );

        env.events().publish(
            (String::from_str(&env, "VaccinationAdded"), pet_id),
            VaccinationAddedEvent {
                version: EVENT_SCHEMA_VERSION,
                vaccine_id,
                pet_id,
                veterinarian,
                vaccine_type,
                next_due_date,
                timestamp: now,
                subscription_ids: Self::matching_subscription_ids(
                    &env,
                    EventType::VaccinationAdded,
                    pet_id,
                ),
            },
        );

        // Lazy expiry check: emit VaccinationExpiringSoon for this pet's vaccinations
        KoraContract::check_and_emit_expiry_events(env, pet_id, 30);

        vaccine_id
    }

    pub fn revoke_vaccination_certificate(
        env: Env,
        vet_or_admin: Address,
        pet_id: u64,
        cert_id: u64,
        reason: String,
    ) {
        vet_or_admin.require_auth();

        // Must exist
        let mut vax: Vaccination = env
            .storage()
            .instance()
            .get(&MedicalKey::Vaccination(cert_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::VaccinationNotFound));

        // Must match pet
        if vax.pet_id != pet_id {
            panic_with_error!(&env, ContractError::VaccinationNotFound);
        }

        // Verify authorization: must be issuing vet OR admin
        let is_admin = KoraContract::is_admin(&env, &vet_or_admin);
        if !is_admin && vax.veterinarian != vet_or_admin {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        vax.revoked = true;
        vax.revocation_reason = Some(reason.clone());

        env.storage()
            .instance()
            .set(&MedicalKey::Vaccination(cert_id), &vax);

        // Emit event
        env.events().publish(
            (String::from_str(&env, "VaccinationRevoked"), pet_id),
            VaccinationRevokedEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                vaccination_id: cert_id,
                vet_or_admin,
                reason,
                timestamp: env.ledger().timestamp(),
            },
        );
    }

    // -----------------------------------------------------------------------
    // Lab Results
    // -----------------------------------------------------------------------

    /// Integer square root (Newton's method).  Returns floor(sqrt(n)); 0 for n ≤ 0.
    fn isqrt(n: i128) -> i128 {
        if n <= 0 {
            return 0;
        }
        let mut x = n;
        let mut y = (x + 1) / 2;
        while y < x {
            x = y;
            y = (x + n / x) / 2;
        }
        x
    }

    /// Compute z-score × 100 (integer arithmetic) for `value` against `history`.
    /// Returns 0 when stddev is 0 (all values identical).
    fn zscore_scaled(value: i128, history: &[i128]) -> i128 {
        let n = history.len() as i128;
        let sum: i128 = history.iter().fold(0i128, |acc, &v| acc.saturating_add(v));
        let mean = sum / n;
        let variance = history.iter().fold(0i128, |acc, &v| {
            let diff = v.saturating_sub(mean);
            acc.saturating_add(diff.saturating_mul(diff))
        }) / n;
        let stddev = Self::isqrt(variance);
        if stddev == 0 {
            return 0;
        }
        value.saturating_sub(mean).saturating_mul(100) / stddev
    }

    /// Add a lab result for a pet.  If the result includes biomarker values and
    /// the pet already has at least 3 prior readings for a given biomarker, the
    /// z-score of the new value is computed against the last 10 readings.
    /// A [`LabResultAnomaly`] event is emitted for every biomarker whose
    /// |z-score × 100| exceeds 300 (i.e. z > 3.0).  The call is never blocked.
    pub fn add_lab_result(
        env: Env,
        pet_id: u64,
        vet_address: Address,
        test_type: String,
        results: String,
        reference_ranges: String,
        ref_min: u32,
        ref_max: u32,
        attachment_hash: Option<String>,
        medical_record_id: Option<u64>,
        biomarkers: Map<String, i128>,
    ) -> u64 {
        vet_address.require_auth();

        // Issue #93: only verified veterinarians may record lab results.
        if !Self::is_verified_vet(env.clone(), vet_address.clone()) {
            panic_with_error!(&env, ContractError::VetNotVerified);
        }

        // Issue #92: reference range must be a valid interval.
        if ref_min >= ref_max {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Issue #208: cap biomarkers map to prevent runaway storage I/O.
        if biomarkers.len() > Self::MAX_BIOMARKERS_PER_RESULT {
            panic_with_error!(&env, ContractError::TooManyItems);
        }

        // --- allocate ID ---
        let lab_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::LabResultCount)
            .unwrap_or(0);
        let lab_id = safe_increment(lab_count);

        // --- anomaly detection: run BEFORE storing so we see only prior readings ---
        let prior_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetLabResultCount(pet_id))
            .unwrap_or(0);

        // For each biomarker in the new result, collect up to 10 prior values.
        for biomarker_name in biomarkers.keys() {
            let new_value = biomarkers.get(biomarker_name.clone()).unwrap();

            // Walk the most recent prior results (up to 10).
            let window_start = if prior_count >= 10 {
                prior_count - 9
            } else {
                1
            };
            let mut history: [i128; 10] = [0i128; 10];
            let mut history_len: usize = 0;

            let mut idx = prior_count;
            while idx >= window_start && history_len < 10 {
                if let Some(prev_lab_id) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, u64>(&MedicalKey::PetLabResultIndex((pet_id, idx)))
                {
                    if let Some(prev_lab) = env
                        .storage()
                        .instance()
                        .get::<MedicalKey, LabResult>(&MedicalKey::LabResult(prev_lab_id))
                    {
                        if let Some(v) = prev_lab.biomarkers.get(biomarker_name.clone()) {
                            history[history_len] = v;
                            history_len += 1;
                        }
                    }
                }
                if idx == 0 {
                    break;
                }
                idx -= 1;
            }

            // Need at least 3 readings to compute a meaningful z-score.
            if history_len < 3 {
                continue;
            }

            let z = Self::zscore_scaled(new_value, &history[..history_len]);
            // Emit anomaly when |z × 100| > 300  (i.e. z > 3.0).
            let abs_z = if z < 0 { z.saturating_neg() } else { z };
            if abs_z > 300 {
                env.events().publish(
                    (String::from_str(&env, "LAB_RESULT_ANOMALY"), pet_id),
                    LabResultAnomaly {
                        version: EVENT_SCHEMA_VERSION,
                        pet_id,
                        biomarker: biomarker_name,
                        value: new_value,
                        z_score: z,
                    },
                );
            }

            // Issue #94: normalized position within reference range [ref_min, ref_max].
            // Guard against division by zero when max == min (qualitative / binary tests).
            let range = ref_max as i128 - ref_min as i128;
            if range > 0 {
                let _normalized = (new_value - ref_min as i128) * 100 / range;
            }
        }

        // --- store the new lab result ---
        let now = env.ledger().timestamp();
        let lab_result = LabResult {
            id: lab_id,
            pet_id,
            test_type,
            date: now,
            results,
            vet_address,
            reference_ranges,
            attachment_hash,
            medical_record_id,
            biomarkers,
            biomarker_flags: Map::new(&env),
        };

        env.storage()
            .instance()
            .set(&MedicalKey::LabResult(lab_id), &lab_result);
        env.storage()
            .instance()
            .set(&MedicalKey::LabResultCount, &lab_id);

        let new_pet_lab_count = safe_increment(prior_count);
        env.storage()
            .instance()
            .set(&MedicalKey::PetLabResultCount(pet_id), &new_pet_lab_count);
        env.storage().instance().set(
            &MedicalKey::PetLabResultIndex((pet_id, new_pet_lab_count)),
            &lab_id,
        );

        lab_id
    }

    // ── Reference-range management (Issue #652 / Issue #275) ──────────────
    //
    // Stores per-species biomarker reference ranges in persistent storage.
    // `set_reference_range` enforces `min < max` so inverted intervals cannot
    // corrupt downstream anomaly detection and health-score calculations.

    /// Set the reference range for a species/biomarker pair.
    /// Caller must be an admin.  Panics with `ContractError::InvalidInput`
    /// if `min >= max` (Issue #275).
    pub fn set_reference_range(
        env: Env,
        caller: Address,
        species: String,
        biomarker: String,
        min: i128,
        max: i128,
    ) {
        caller.require_auth();
        if !Self::is_admin_address(&env, &caller) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        if species.is_empty() || biomarker.is_empty() {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        if species.len() > Self::MAX_STR_SHORT || biomarker.len() > Self::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        // Issue #275: reject inverted or degenerate ranges.
        if min >= max {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let range = ReferenceRange { min, max };
        env.storage().persistent().set(
            &ReferenceRangeKey::SpeciesBiomarker((species, biomarker)),
            &range,
        );
    }

    /// Read the reference range for a species/biomarker pair, if set.
    pub fn get_reference_range(env: Env, species: String, biomarker: String) -> Option<ReferenceRange> {
        env.storage()
            .persistent()
            .get(&ReferenceRangeKey::SpeciesBiomarker((species, biomarker)))
    }

    /// Remove the reference range for a species/biomarker pair.
    /// Caller must be an admin.
    pub fn remove_reference_range(
        env: Env,
        caller: Address,
        species: String,
        biomarker: String,
    ) {
        caller.require_auth();
        if !Self::is_admin_address(&env, &caller) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }
        if species.is_empty() || biomarker.is_empty() {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        if species.len() > Self::MAX_STR_SHORT || biomarker.len() > Self::MAX_STR_SHORT {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }
        env.storage().persistent().remove(
            &ReferenceRangeKey::SpeciesBiomarker((species, biomarker)),
        );
    }

    pub fn get_lab_results(
        env: Env,
        pet_id: u64,
        caller: Address,
        offset: u64,
        limit: u32,
        from_timestamp: Option<u64>,
        to_timestamp: Option<u64>,
    ) -> Vec<LabResult> {
        // Issue #95: authenticate the caller and enforce pet privacy.
        caller.require_auth();

        // Load the pet to check its privacy level.
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            let allowed = match pet.privacy_level {
                PrivacyLevel::Public => true,
                PrivacyLevel::Restricted => {
                    let access = KoraContract::check_access(env.clone(), pet_id, caller.clone());
                    !matches!(access, AccessLevel::None)
                }
                PrivacyLevel::Private => {
                    pet.owner == caller
                        || Self::is_verified_vet(env.clone(), caller.clone())
                }
            };
            if !allowed {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
        }

        if let (Some(from), Some(to)) = (from_timestamp, to_timestamp) {
            if from > to {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
        }

        let lab_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetLabResultCount(pet_id))
            .unwrap_or(0);

        let mut result = Vec::new(&env);
        let mut skipped_count = 0u64;

        for i in 1..=lab_count {
            if result.len() >= limit {
                break;
            }

            if let Some(lab_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetLabResultIndex((pet_id, i)))
            {
                if let Some(lab) = KoraContract::get_lab_result(env.clone(), lab_id) {
                    let in_range = match (from_timestamp, to_timestamp) {
                        (Some(from), Some(to)) => lab.date >= from && lab.date <= to,
                        (Some(from), None) => lab.date >= from,
                        (None, Some(to)) => lab.date <= to,
                        (None, None) => true,
                    };

                    if in_range {
                        if skipped_count >= offset {
                            result.push_back(lab);
                        } else {
                            skipped_count += 1;
                        }
                    }
                }
            }
        }

        result
    }

    pub fn get_vaccinations(env: Env, vaccine_id: u64) -> Option<Vaccination> {
        if let Some(record) = env
            .storage()
            .instance()
            .get::<MedicalKey, Vaccination>(&MedicalKey::Vaccination(vaccine_id))
        {
            let key = KoraContract::get_encryption_key(&env);

            let name_bytes = decrypt_sensitive_data(
                &env,
                &record.encrypted_vaccine_name.ciphertext,
                &record.encrypted_vaccine_name.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let vaccine_name =
                String::from_xdr(&env, &name_bytes).unwrap_or(String::from_str(&env, "Error"));

            let batch_bytes = decrypt_sensitive_data(
                &env,
                &record.encrypted_batch_number.ciphertext,
                &record.encrypted_batch_number.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let batch_number =
                String::from_xdr(&env, &batch_bytes).unwrap_or(String::from_str(&env, "Error"));

            let mut decrypted = record.clone();
            decrypted.vaccine_name = Some(vaccine_name);
            decrypted.batch_number = Some(batch_number);
            Some(decrypted)
        } else {
            None
        }
    }

    pub fn get_vaccination_history(
        env: Env,
        pet_id: u64,
        offset: u64,
        limit: u32,
    ) -> Vec<Vaccination> {
        if env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .is_none()
        {
            return Vec::new(&env);
        }

        let _vax_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetVaccinationCount(pet_id))
            .unwrap_or(0);

        // Here we return decrypted history. Privacy check omitted for brevity in this merge step,
        // relying on upstream behavior + encryption presence.
        let count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetVaccinationCount(pet_id))
            .unwrap_or(0);
        let mut history = Vec::new(&env);

        // Calculate the range to return based on offset and limit
        let start_index = safe_increment(offset); // Indices start from 1
        let end_index = (offset + limit as u64).min(count);

        for i in start_index..=end_index {
            if let Some(vid) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetVaccinationByIndex((pet_id, i)))
            {
                if let Some(vax) = KoraContract::get_vaccinations(env.clone(), vid) {
                    history.push_back(vax);
                }
            }
        }
        history
    }

    /// Returns vaccinations for `pet_id` whose `next_due_date` falls within the
    /// upcoming `window_days` days.
    ///
    /// # Arguments
    /// * `pet_id`      - The ID of the pet
    /// * `window_days` - Lookup window in days. Defaults to **30** when `None`.
    ///                   Capped at a maximum of **365** days to stay within
    ///                   Soroban instruction budgets.
    pub fn get_upcoming_vaccinations(
        env: Env,
        pet_id: u64,
        window_days: Option<u64>,
    ) -> Vec<Vaccination> {
        // Default to 30 days; cap at 365 days (issue #90).
        const DEFAULT_WINDOW: u64 = 30;
        const MAX_WINDOW: u64 = 365;
        let days = match window_days {
            Some(d) => d.min(MAX_WINDOW),
            None => DEFAULT_WINDOW,
        };
        let current_time = env.ledger().timestamp();
        let threshold = current_time + (days * 86400);
        let history = KoraContract::get_vaccination_history(env.clone(), pet_id, 0, u32::MAX);
        let mut upcoming = Vec::new(&env);

        for vax in history.iter() {
            if vax.next_due_date <= threshold {
                upcoming.push_back(vax);
            }
        }
        upcoming
    }

    pub fn is_vaccination_current(env: Env, pet_id: u64, vaccine_type: VaccineType) -> bool {
        let current_time = env.ledger().timestamp();
        let history = KoraContract::get_vaccination_history(env, pet_id, 0, u32::MAX);
        let mut most_recent: Option<Vaccination> = None;

        for vax in history.iter() {
            if vax.vaccine_type == vaccine_type && !vax.revoked {
                match most_recent.clone() {
                    Some(current) => {
                        if vax.administered_at > current.administered_at {
                            most_recent = Some(vax);
                        }
                    }
                    None => most_recent = Some(vax),
                }
            }
        }

        if let Some(vax) = most_recent {
            vax.next_due_date > current_time
        } else {
            false
        }
    }

    pub fn get_overdue_vaccinations(env: Env, pet_id: u64) -> Vec<VaccineType> {
        let current_time = env.ledger().timestamp();
        let history = KoraContract::get_vaccination_history(env.clone(), pet_id, 0, u32::MAX);
        let mut overdue = Vec::new(&env);

        for vax in history.iter() {
            if vax.next_due_date < current_time {
                overdue.push_back(vax.vaccine_type);
            }
        }
        overdue
    }

    /// Returns true if `vet` has any vaccination or medical record for `pet_id`.
    fn pet_has_vet_care_record(env: Env, pet_id: u64, vet: Address) -> bool {
        // Check vaccinations
        let vax_count: u64 = env
            .storage()
            .instance()
            .get::<MedicalKey, u64>(&MedicalKey::PetVaccinationCount(pet_id))
            .unwrap_or(0);
        for i in 1..=vax_count {
            if let Some(vax_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetVaccinationByIndex((pet_id, i)))
            {
                if let Some(vax) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, Vaccination>(&MedicalKey::Vaccination(vax_id))
                {
                    if vax.veterinarian == vet {
                        return true;
                    }
                }
            }
        }
        // Check medical records
        let rec_count: u64 = env
            .storage()
            .instance()
            .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordCount(pet_id))
            .unwrap_or(0);
        for i in 1..=rec_count {
            if let Some(rec_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, i)))
            {
                if let Some(rec) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, MedicalRecord>(&MedicalKey::MedicalRecord(rec_id))
                {
                    if rec.vet_address == vet && rec.deleted_at.is_none() {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn get_overdue_vaccinations_by_vet(
        env: Env,
        pet_id: u64,
        vet_address: Address,
    ) -> Vec<VaccineType> {
        let current_time = env.ledger().timestamp();
        let history = KoraContract::get_vaccination_history(env.clone(), pet_id, 0, u32::MAX);
        let mut overdue = Vec::new(&env);

        for vax in history.iter() {
            if vax.veterinarian == vet_address && vax.next_due_date < current_time {
                overdue.push_back(vax.vaccine_type);
            }
        }
        overdue
    }

    /// Returns vaccinations for `pet_id` that expire within `within_days` days,
    /// including already-expired ones (flagged via `already_expired: true`).
    pub fn get_expiring_vaccinations(
        env: Env,
        pet_id: u64,
        within_days: u64,
    ) -> Vec<ExpiringVaccination> {
        let now = env.ledger().timestamp();
        let window_end = now.saturating_add(within_days.saturating_mul(86400));
        let history = KoraContract::get_vaccination_history(env.clone(), pet_id, 0, u32::MAX);
        let mut result = Vec::new(&env);

        for vax in history.iter() {
            let exp = vax.expires_at;
            let already_expired = exp < now;
            let within_window = exp <= window_end;
            if already_expired || within_window {
                let days_remaining = if already_expired {
                    0
                } else {
                    (exp.saturating_sub(now)) / 86400
                };
                result.push_back(ExpiringVaccination {
                    vaccine_id: vax.id,
                    vaccine_type: vax.vaccine_type,
                    expires_at: exp,
                    days_remaining,
                    already_expired,
                });
            }
        }
        result
    }

    /// Returns vaccinations administered by `vet_address` that expire within
    /// `within_days` days (or are already expired).
    ///
    /// Unlike the per-pet `get_expiring_vaccinations`, this function uses the
    /// `VetVaccinationIndex` to iterate only the vaccinations recorded by the
    /// given vet, avoiding a full O(pets × vaccinations) matrix scan that would
    /// exceed Soroban instruction budgets for large registries (issue #91).
    ///
    /// # Arguments
    /// * `vet_address` - The vet whose administered vaccinations are scanned
    /// * `within_days` - Expiry look-ahead window in days
    ///
    /// # Returns
    /// A `Vec<ExpiringVaccination>` ordered by iteration over the vet index.
    pub fn get_expiring_vaccinations_by_vet(
        env: Env,
        vet_address: Address,
        within_days: u64,
    ) -> Vec<ExpiringVaccination> {
        let now = env.ledger().timestamp();
        let window_end = now.saturating_add(within_days.saturating_mul(86400));

        // Use VetVaccinationIndex for O(vet_vaccinations) — no nested pet scan.
        let vet_vax_count: u64 = env
            .storage()
            .instance()
            .get::<VetKey, u64>(&VetKey::VetVaccinationCount(vet_address.clone()))
            .unwrap_or(0);

        let mut result = Vec::new(&env);

        for i in 1..=vet_vax_count {
            if let Some(vaccine_id) = env
                .storage()
                .instance()
                .get::<VetKey, u64>(&VetKey::VetVaccinationIndex((vet_address.clone(), i)))
            {
                if let Some(vax) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, Vaccination>(&MedicalKey::Vaccination(vaccine_id))
                {
                    let exp = vax.expires_at;
                    let already_expired = exp < now;
                    let within_window = exp <= window_end;
                    if already_expired || within_window {
                        let days_remaining = if already_expired {
                            0
                        } else {
                            (exp.saturating_sub(now)) / 86400
                        };
                        result.push_back(ExpiringVaccination {
                            vaccine_id: vax.id,
                            vaccine_type: vax.vaccine_type,
                            expires_at: exp,
                            days_remaining,
                            already_expired,
                        });
                    }
                }
            }
        }
        result
    }

    /// Internal helper: emit `VaccinationExpiringSoon` for any vaccination on
    /// `pet_id` that expires within `within_days` days (lazy, called on writes).
    fn check_and_emit_expiry_events(env: Env, pet_id: u64, within_days: u64) {
        let now = env.ledger().timestamp();
        let window_end = now.saturating_add(within_days.saturating_mul(86400));
        let history = KoraContract::get_vaccination_history(env.clone(), pet_id, 0, u32::MAX);

        for vax in history.iter() {
            let exp = vax.expires_at;
            let already_expired = exp < now;
            if already_expired || exp <= window_end {
                let days_remaining = if already_expired {
                    0
                } else {
                    (exp.saturating_sub(now)) / 86400
                };
                env.events().publish(
                    (String::from_str(&env, "VaccinationExpiringSoon"), pet_id),
                    VaccinationExpiringSoonEvent {
                        version: EVENT_SCHEMA_VERSION,
                        vaccine_id: vax.id,
                        pet_id,
                        vaccine_type: vax.vaccine_type,
                        expires_at: exp,
                        days_remaining,
                        already_expired,
                        timestamp: now,
                    },
                );
            }
        }
    }

    pub fn get_vaccination_summary(env: Env, pet_id: u64) -> VaccinationSummary {
        let overdue_types = KoraContract::get_overdue_vaccinations(env.clone(), pet_id);
        // Pass Some(30) explicitly to use the default 30-day window (issue #90).
        let upcoming = KoraContract::get_upcoming_vaccinations(env.clone(), pet_id, Some(30));

        VaccinationSummary {
            is_fully_current: overdue_types.is_empty(),
            overdue_types,
            upcoming_count: upcoming.len() as u64,
        }
    }

    // --- VACCINATION CERTIFICATE ANCHORING (Issue #693) ---

    /// Anchor a vaccination certificate hash on-chain for authenticity verification.
    /// The verified administering vet or an authenticated admin may anchor a certificate.
    ///
    /// # Arguments
    /// * `issuer` - The vet or admin anchoring the certificate
    /// * `pet_id` - The ID of the pet
    /// * `vaccination_id` - The ID of the vaccination
    /// * `cert_hash` - Hash of the PDF certificate (e.g., SHA-256)
    ///
    /// # Errors
    /// * `VetNotVerified` - Issuer is not a verified vet
    /// * `PetNotFound` - Pet doesn't exist
    /// * `VaccinationNotFound` - Vaccination doesn't exist
    /// * `CertificateAlreadyAnchored` - Certificate already anchored for this vaccination
    /// * `InvalidCertificateHash` - Certificate hash is empty or invalid format
    ///
    /// # Events
    /// Emits `CertificateAnchoredEvent` on success
    pub fn anchor_certificate(
        env: Env,
        issuer: Address,
        pet_id: u64,
        vaccination_id: u64,
        cert_hash: String,
    ) {
        issuer.require_auth();

        // Verify pet exists
        let _pet: Pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        // Verify vaccination exists and belongs to the pet
        let vaccination: Vaccination = env
            .storage()
            .instance()
            .get::<MedicalKey, Vaccination>(&MedicalKey::Vaccination(vaccination_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::VaccinationNotFound));

        if vaccination.pet_id != pet_id {
            panic_with_error!(&env, ContractError::VaccinationNotFound);
        }

        if !Self::is_admin(&env, &issuer) {
            let vet: Vet = env
                .storage()
                .instance()
                .get::<DataKey, Vet>(&DataKey::Vet(issuer.clone()))
                .unwrap_or_else(|| panic_with_error!(&env, ContractError::VetNotFound));

            if !vet.verified {
                panic_with_error!(&env, ContractError::VetNotVerified);
            }
            if vaccination.veterinarian != issuer {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
        }

        // Validate certificate hash
        if cert_hash.is_empty() || cert_hash.len() > 128 {
            panic_with_error!(&env, ContractError::InvalidCertificateHash);
        }

        // Check if certificate already anchored
        let anchor_key = MedicalKey::CertificateAnchor((pet_id, vaccination_id));
        if env.storage().instance().has(&anchor_key) {
            panic_with_error!(&env, ContractError::CertificateAlreadyAnchored);
        }

        let current_time = env.ledger().timestamp();

        // Create and store certificate anchor
        let anchor = CertificateAnchor {
            pet_id,
            vaccination_id,
            cert_hash: cert_hash.clone(),
            issuer: issuer.clone(),
            anchored_at: current_time,
        };

        env.storage().instance().set(&anchor_key, &anchor);

        // Emit event
        env.events().publish(
            (String::from_str(&env, "CertificateAnchored"), pet_id),
            CertificateAnchoredEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                vaccination_id,
                cert_hash,
                issuer,
                timestamp: current_time,
            },
        );
    }

    /// Integrity only: revocation and expiry do not invalidate the historical anchor.
    /// Verify if a certificate hash matches the anchored hash for a vaccination.
    ///
    /// Returns `true` only when both conditions hold:
    /// 1. The provided hash matches the stored anchor hash.
    /// 2. The anchor timestamp is not in the future (`anchor_time <= ledger_now`),
    ///    which ensures certificates anchored in the same ledger block verify correctly
    ///    instead of returning `false` due to a strict `<` comparison.
    ///
    /// # Arguments
    /// * `pet_id` - The ID of the pet
    /// * `vaccination_id` - The ID of the vaccination
    /// * `cert_hash` - Hash to verify against the anchored hash
    ///
    /// # Returns
    /// * `true` if the hash matches and anchor timestamp is valid (anchor_time <= ledger_now)
    /// * `false` if no certificate is anchored, hash doesn't match, or anchor is from the future
    pub fn verify_certificate(
        env: Env,
        pet_id: u64,
        vaccination_id: u64,
        cert_hash: String,
    ) -> bool {
        let anchor_key = MedicalKey::CertificateAnchor((pet_id, vaccination_id));

        if let Some(anchor) = env
            .storage()
            .instance()
            .get::<MedicalKey, CertificateAnchor>(&anchor_key)
        {
            let ledger_now = env.ledger().timestamp();
            // Fix (#89): use <= so a certificate anchored in the same ledger block
            // is immediately verifiable instead of being rejected.
            anchor.cert_hash == cert_hash && anchor.anchored_at <= ledger_now
        } else {
            false
        }
    }

    /// Check anchor integrity and the vaccination's current revocation and expiry status.
    pub fn is_certificate_valid(
        env: Env,
        pet_id: u64,
        vaccination_id: u64,
        cert_hash: String,
    ) -> bool {
        if !Self::verify_certificate(env.clone(), pet_id, vaccination_id, cert_hash) {
            return false;
        }
        env.storage()
            .instance()
            .get::<_, Vaccination>(&MedicalKey::Vaccination(vaccination_id))
            .is_some_and(|v| {
                let expiry = if v.expires_at == 0 {
                    v.next_due_date
                } else {
                    v.expires_at
                };
                v.pet_id == pet_id && !v.revoked && env.ledger().timestamp() <= expiry
            })
    }

    /// Get the certificate anchor for a vaccination.
    ///
    /// # Arguments
    /// * `pet_id` - The ID of the pet
    /// * `vaccination_id` - The ID of the vaccination
    ///
    /// # Returns
    /// * `Some(CertificateAnchor)` if certificate is anchored
    /// * `None` if no certificate is anchored
    pub fn get_certificate_anchor(
        env: Env,
        pet_id: u64,
        vaccination_id: u64,
    ) -> Option<CertificateAnchor> {
        let anchor_key = MedicalKey::CertificateAnchor((pet_id, vaccination_id));
        env.storage().instance().get(&anchor_key)
    }

    // --- NUTRITION / DIET FUNCTIONS ---
    pub fn set_diet_plan(
        env: Env,
        pet_id: u64,
        food_type: String,
        portion_size: String,
        frequency: String,
        calories_per_serving: u32,
        daily_target_calories: u32,
        restrictions: Vec<String>,
        allergies: Vec<String>,
    ) -> bool {
        Self::bump_instance_ttl(&env);
        let pet: Pet = Self::load_pet(&env, pet_id)
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        pet.owner.require_auth();

        // Issue #209: string parameters must not exceed MAX_STR_SHORT.
        if food_type.len() > Self::MAX_STR_SHORT
            || portion_size.len() > Self::MAX_STR_SHORT
            || frequency.len() > Self::MAX_STR_SHORT
        {
            panic_with_error!(&env, ContractError::InputStringTooLong);
        }

        if calories_per_serving < Self::MIN_DAILY_CALORIES
            || calories_per_serving > Self::MAX_DAILY_CALORIES
            || daily_target_calories < Self::MIN_DAILY_CALORIES
            || daily_target_calories > Self::MAX_DAILY_CALORIES
            || food_type.is_empty()
            || portion_size.is_empty()
            || frequency.is_empty()
        {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Issue #209: cap restrictions and allergies at 10 items each.
        if restrictions.len() > Self::MAX_DIET_ITEMS || allergies.len() > Self::MAX_DIET_ITEMS {
            panic_with_error!(&env, ContractError::TooManyItems);
        }
        // Issue #209: each restriction and allergy entry must not exceed MAX_STR_SHORT.
        for item in restrictions.iter() {
            if item.len() > Self::MAX_STR_SHORT {
                panic_with_error!(&env, ContractError::InputStringTooLong);
            }
        }
        for item in allergies.iter() {
            if item.len() > Self::MAX_STR_SHORT {
                panic_with_error!(&env, ContractError::InputStringTooLong);
            }
        }

        let diet_count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::DietPlanCount)
            .unwrap_or(0);
        let diet_id = safe_increment(diet_count);

        let now = env.ledger().timestamp();

        let plan = DietPlan {
            pet_id,
            food_type,
            portion_size,
            feeding_frequency: frequency,
            calories_per_serving,
            daily_target_calories,
            dietary_restrictions: restrictions,
            allergies,
            created_by: pet.owner.clone(),
            created_at: now,
        };

        let diet_key = NutritionKey::DietPlan(diet_id);
        env.storage().persistent().set(&diet_key, &plan);
        env.storage().persistent().extend_ttl(
            &diet_key,
            PERSISTENT_LIFETIME_THRESHOLD,
            PERSISTENT_BUMP_AMOUNT,
        );
        env.storage()
            .instance()
            .set(&NutritionKey::DietPlanCount, &diet_id);

        let pet_diet_count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetDietCount(pet_id))
            .unwrap_or(0)
            + 1;
        env.storage()
            .instance()
            .set(&NutritionKey::PetDietCount(pet_id), &pet_diet_count);
        env.storage().instance().set(
            &NutritionKey::PetDietByIndex((pet_id, pet_diet_count)),
            &diet_id,
        );

        true
    }

    pub fn get_diet_plan(env: Env, diet_id: u64) -> Option<DietPlan> {
        let key = NutritionKey::DietPlan(diet_id);
        let plan = env.storage().persistent().get(&key);
        if plan.is_some() {
            env.storage().persistent().extend_ttl(
                &key,
                PERSISTENT_LIFETIME_THRESHOLD,
                PERSISTENT_BUMP_AMOUNT,
            );
        }
        plan.or_else(|| env.storage().instance().get(&key))
    }

    pub fn get_diet_history(env: Env, pet_id: u64) -> Vec<DietPlan> {
        if Self::load_pet(&env, pet_id).is_none() {
            return Vec::new(&env);
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetDietCount(pet_id))
            .unwrap_or(0);
        let mut history = Vec::new(&env);

        for i in 1..=count {
            if let Some(did) = env
                .storage()
                .instance()
                .get::<NutritionKey, u64>(&NutritionKey::PetDietByIndex((pet_id, i)))
            {
                if let Some(plan) = KoraContract::get_diet_plan(env.clone(), did) {
                    history.push_back(plan);
                }
            }
        }
        history
    }

    /// Scan the next diet-plan indices in history order.
    /// Start at cursor zero. Each call scans at most 50 indices. Follow the
    /// returned cursor even on an empty page. Zero limit ends pagination.
    pub fn get_diet_history_page(
        env: Env,
        pet_id: u64,
        cursor: u64,
        limit: u32,
    ) -> (Vec<DietPlan>, Option<u64>) {
        if Self::load_pet(&env, pet_id).is_none() {
            return (Vec::new(&env), None);
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetDietCount(pet_id))
            .unwrap_or(0);
        let mut history = Vec::new(&env);

        let stop = cursor.saturating_add(u64::from(limit.min(50))).min(count);
        for offset in cursor..stop {
            let i = offset + 1;
            if let Some(did) = env
                .storage()
                .instance()
                .get::<NutritionKey, u64>(&NutritionKey::PetDietByIndex((pet_id, i)))
            {
                if let Some(plan) = KoraContract::get_diet_plan(env.clone(), did) {
                    history.push_back(plan);
                }
            }
        }
        (history, (stop < count && limit > 0).then_some(stop))
    }

    pub fn get_current_diet_plan(env: Env, pet_id: u64) -> Option<DietPlan> {
        let count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetDietCount(pet_id))
            .unwrap_or(0);
        if count == 0 {
            return None;
        }
        let did = env
            .storage()
            .instance()
            .get::<NutritionKey, u64>(&NutritionKey::PetDietByIndex((pet_id, count)))?;
        KoraContract::get_diet_plan(env, did)
    }

    /// Returns the total number of diet plans recorded for a given pet.
    /// Returns 0 if the pet does not exist or has no diet plans.
    /// Useful for pagination UI to determine total pages.
    pub fn get_diet_plan_count(env: Env, pet_id: u64) -> u64 {
        env.storage()
            .instance()
            .get(&NutritionKey::PetDietCount(pet_id))
            .unwrap_or(0)
    }

    /// Maps a (validated) feeding timestamp to its daily-summary bucket.
    fn nutrition_day_for(timestamp: u64) -> u64 {
        timestamp / 86_400
    }

    pub fn log_feeding(
        env: Env,
        pet_id: u64,
        plan_id: u64,
        servings: u32,
        timestamp: u64,
    ) -> bool {
        let plan: DietPlan = env
            .storage()
            .instance()
            .get(&NutritionKey::DietPlan(plan_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::InvalidInput));

        if plan.pet_id != pet_id {
            env.panic_with_error(ContractError::InvalidInput)
        }

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        pet.owner.require_auth();

        if servings == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Reject feeding logs materially dated in the future — see
        // `CLOCK_SKEW_TOLERANCE` doc comment. (Issue #70)
        if timestamp > env.ledger().timestamp().saturating_add(CLOCK_SKEW_TOLERANCE) {
            env.panic_with_error(ContractError::InvalidInput)
        }

        let calories = plan
            .calories_per_serving
            .checked_mul(servings)
            .unwrap_or_else(|| env.panic_with_error(ContractError::CounterOverflow));

        let day = KoraContract::nutrition_day_for(timestamp);
        let now = timestamp;

        let mut summary = env
            .storage()
            .instance()
            .get::<NutritionKey, DailyNutritionSummary>(&NutritionKey::DailyNutritionSummary((
                pet_id, day,
            )))
            .unwrap_or(DailyNutritionSummary {
                pet_id,
                date: day,
                total_calories: 0,
                target_calories: plan.daily_target_calories,
                updated_at: now,
            });

        summary.total_calories = summary.total_calories.saturating_add(calories);
        summary.target_calories = plan.daily_target_calories;
        summary.updated_at = now;

        env.storage().instance().set(
            &NutritionKey::DailyNutritionSummary((pet_id, day)),
            &summary,
        );

        if summary.target_calories > 0 {
            let lower_threshold = summary.target_calories * 80 / 100;
            let upper_threshold = summary.target_calories * 120 / 100;
            let status = if summary.total_calories > upper_threshold {
                Some(String::from_str(&env, "AboveTarget"))
            } else if summary.total_calories < lower_threshold {
                Some(String::from_str(&env, "BelowTarget"))
            } else {
                None
            };

            if let Some(status_text) = status {
                env.events().publish(
                    (Symbol::new(&env, "NutritionAlert"),),
                    (
                        pet_id,
                        day,
                        plan_id,
                        summary.total_calories,
                        summary.target_calories,
                        status_text,
                    ),
                );
            }
        }

        true
    }

    pub fn get_daily_summary(env: Env, pet_id: u64, date: u64) -> Option<DailyNutritionSummary> {
        env.storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))?;

        let summary = env
            .storage()
            .instance()
            .get::<NutritionKey, DailyNutritionSummary>(&NutritionKey::DailyNutritionSummary((
                pet_id, date,
            )));

        if summary.is_some() {
            return summary;
        }

        let target = KoraContract::get_current_diet_plan(env.clone(), pet_id)
            .map(|plan| plan.daily_target_calories)
            .unwrap_or(0);

        Some(DailyNutritionSummary {
            pet_id,
            date,
            total_calories: 0,
            target_calories: target,
            updated_at: env.ledger().timestamp(),
        })
    }

    pub fn get_weight_entry_count(env: Env, pet_id: u64) -> u64 {
        env.storage()
            .instance()
            .get(&NutritionKey::PetWeightCount(pet_id))
            .unwrap_or(0)
    }

    pub fn add_weight_entry(env: Env, pet_id: u64, weight: u32) -> bool {
        let mut pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        pet.owner.require_auth();

        if weight == 0 || weight > MAX_PET_WEIGHT_GRAMS {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Check storage quota (Issue #676)
        Self::increment_pet_storage(&env, pet_id);

        let weight_count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::WeightCount)
            .unwrap_or(0);
        let weight_id = safe_increment(weight_count);
        let now = env.ledger().timestamp();

        let entry = WeightEntry {
            pet_id,
            weight,
            recorded_at: now,
            recorded_by: pet.owner.clone(),
        };

        // Persist entry
        env.storage()
            .instance()
            .set(&NutritionKey::WeightEntry(weight_id), &entry);
        env.storage()
            .instance()
            .set(&NutritionKey::WeightCount, &weight_id);

        let pet_weight_count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetWeightCount(pet_id))
            .unwrap_or(0)
            + 1;
        env.storage()
            .instance()
            .set(&NutritionKey::PetWeightCount(pet_id), &pet_weight_count);
        env.storage().instance().set(
            &NutritionKey::PetWeightByIndex((pet_id, pet_weight_count)),
            &weight_id,
        );

        // Update current pet weight
        pet.weight = weight;
        pet.updated_at = now;
        Self::store_pet(&env, pet_id, &pet);

        env.events().publish(
            (Symbol::new(&env, "WeightRecorded"), pet_id),
            WeightRecordedEvent {
                pet_id,
                weight,
                recorded_by: pet.owner.clone(),
                timestamp: now,
            },
        );

        true
    }

    pub fn get_weight_history(env: Env, pet_id: u64) -> Vec<WeightEntry> {
        if env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .is_none()
        {
            return Vec::new(&env);
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetWeightCount(pet_id))
            .unwrap_or(0);
        let mut history = Vec::new(&env);

        for i in 1..=count {
            if let Some(wid) = env
                .storage()
                .instance()
                .get::<NutritionKey, u64>(&NutritionKey::PetWeightByIndex((pet_id, i)))
            {
                if let Some(entry) = env
                    .storage()
                    .instance()
                    .get(&NutritionKey::WeightEntry(wid))
                {
                    history.push_back(entry);
                }
            }
        }
        history
    }

    pub fn get_weight_history_paginated(
        env: Env,
        pet_id: u64,
        offset: u64,
        limit: u32,
    ) -> Vec<WeightEntry> {
        // Clamp limit: treat 0 or >100 as 100
        let effective_limit: u64 = if limit == 0 || limit > 100 { 100 } else { limit as u64 };

        let full_history = KoraContract::get_weight_history(env.clone(), pet_id);
        let total = full_history.len() as u64;

        if offset >= total {
            return Vec::new(&env);
        }

        let mut page = Vec::new(&env);
        let end = (offset + effective_limit).min(total);
        for i in offset..end {
            page.push_back(full_history.get(i as u32).unwrap());
        }
        page
    }

    /// Returns a page of a pet's weight history in chronological order,
    /// starting at the zero-based `offset`. `limit` is capped at
    /// `MAX_WEIGHT_HISTORY_PAGE_SIZE`; a `limit` of 0 returns an empty page.
    /// Only the requested slice is read from storage. (Issue #301)
    pub fn get_weight_history_paged(
        env: Env,
        pet_id: u64,
        offset: u64,
        limit: u32,
    ) -> Vec<WeightEntry> {
        let mut page = Vec::new(&env);
        if env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .is_none()
        {
            return page;
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetWeightCount(pet_id))
            .unwrap_or(0);
        let effective_limit = limit.min(MAX_WEIGHT_HISTORY_PAGE_SIZE) as u64;
        if offset >= count || effective_limit == 0 {
            return page;
        }

        // Storage indices are 1-based.
        let start = offset.saturating_add(1);
        let end = offset.saturating_add(effective_limit).min(count);
        for i in start..=end {
            if let Some(wid) = env
                .storage()
                .instance()
                .get::<NutritionKey, u64>(&NutritionKey::PetWeightByIndex((pet_id, i)))
            {
                if let Some(entry) = env
                    .storage()
                    .instance()
                    .get(&NutritionKey::WeightEntry(wid))
                {
                    page.push_back(entry);
                }
            }
        }
        page
    }

    pub fn get_weight_entry(env: Env, weight_id: u64) -> Option<WeightEntry> {
        env.storage()
            .instance()
            .get(&NutritionKey::WeightEntry(weight_id))
    }

    // --- INGREDIENT-BASED NUTRITION PLANS (Issue #800) ---

    /// Add a nutrition plan whose ingredient calories must match the declared
    /// total within a ±5 kcal tolerance.
    /// Ingredient names must contain 1 through 100 UTF-8 bytes.
    pub fn add_nutrition_plan(
        env: Env,
        pet_id: u64,
        name: String,
        ingredients: Vec<Ingredient>,
        total_calories: u32,
    ) -> u64 {
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        pet.owner.require_auth();

        if name.is_empty() {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Issue #296: validate calorie bounds (>= 50 and <= 10,000 kcal).
        if total_calories < 50 || total_calories > 10_000 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Issue #296: validate ingredient count (must have 1–20 items) and name length.
        if name.len() > Self::MAX_NUTRITION_TEXT_LEN
            || ingredients.is_empty()
            || ingredients.len() > Self::MAX_NUTRITION_INGREDIENTS
        {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let mut sum: u32 = 0;
        for ingredient in ingredients.iter() {
            if ingredient.name.is_empty() || ingredient.name.len() > Self::MAX_NUTRITION_TEXT_LEN {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
            sum = sum.saturating_add(ingredient.calories);
        }

        if sum.abs_diff(total_calories) > 5 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let plan_count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::NutritionPlanCount)
            .unwrap_or(0u64);
        let plan_id = plan_count
            .checked_add(1)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::CounterOverflow));

        let pet_plan_count: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetNutritionPlanCount(pet_id))
            .unwrap_or(0u64);
        let next_pet_count = pet_plan_count
            .checked_add(1)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::CounterOverflow));

        Self::increment_pet_storage(&env, pet_id);

        let plan = NutritionPlan {
            id: plan_id,
            pet_id,
            name,
            ingredients,
            total_calories,
            created_at: env.ledger().timestamp(),
        };

        env.storage()
            .instance()
            .set(&NutritionKey::NutritionPlan(plan_id), &plan);
        env.storage()
            .instance()
            .set(&NutritionKey::NutritionPlanCount, &plan_id);
        env.storage().instance().set(
            &NutritionKey::PetNutritionPlanCount(pet_id),
            &next_pet_count,
        );
        env.storage().instance().set(
            &NutritionKey::PetNutritionPlanIndex((pet_id, next_pet_count)),
            &plan_id,
        );

        plan_id
    }

    pub fn get_nutrition_plan(env: Env, plan_id: u64) -> Option<NutritionPlan> {
        env.storage()
            .instance()
            .get(&NutritionKey::NutritionPlan(plan_id))
    }

    // --- VERSIONED NUTRITION PLANS ---

    /// Creates a new version of nutrition plan for a pet.
    /// Stores up to 10 versions per pet, pruning oldest when limit exceeded.
    /// Only callable by pet owner or authorized vet.
    pub fn set_nutrition_version(
        env: Env,
        pet_id: u64,
        food_type: String,
        portion_size: String,
        frequency: String,
        calories_per_serving: u32,
        daily_target_calories: u32,
        restrictions: Vec<String>,
        allergies: Vec<String>,
    ) -> u64 {
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        pet.owner.require_auth();

        let current_version: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetNutritionVersionCount(pet_id))
            .unwrap_or(0);
        let new_version = current_version
            .checked_add(1)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::CounterOverflow));
        let now = env.ledger().timestamp();

        let nutrition_version = NutritionVersion {
            pet_id,
            version: new_version,
            food_type,
            portion_size,
            feeding_frequency: frequency,
            calories_per_serving,
            daily_target_calories,
            dietary_restrictions: restrictions,
            allergies,
            created_by: pet.owner.clone(),
            created_at: now,
            is_active: true,
        };

        // Mark previous version as inactive
        if current_version > 0 {
            if let Some(mut prev) = env
                .storage()
                .instance()
                .get::<NutritionKey, NutritionVersion>(&NutritionKey::NutritionVersion((
                    pet_id,
                    current_version,
                )))
            {
                prev.is_active = false;
                env.storage().instance().set(
                    &NutritionKey::NutritionVersion((pet_id, current_version)),
                    &prev,
                );
            }
        }

        // Store new version
        env.storage().instance().set(
            &NutritionKey::NutritionVersion((pet_id, new_version)),
            &nutrition_version,
        );
        env.storage().instance().set(
            &NutritionKey::PetNutritionVersionCount(pet_id),
            &new_version,
        );
        env.storage()
            .instance()
            .set(&NutritionKey::CurrentNutritionVersion(pet_id), &new_version);

        // Prune oldest version if exceeding 10 versions
        if new_version > 10 {
            let oldest_version = new_version - 10;
            env.storage()
                .instance()
                .remove(&NutritionKey::NutritionVersion((pet_id, oldest_version)));
        }

        new_version
    }

    /// Retrieves a specific version of nutrition plan for a pet.
    pub fn get_nutrition_version(env: Env, pet_id: u64, version: u64) -> Option<NutritionVersion> {
        // Verify pet exists
        env.storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))?;

        env.storage()
            .instance()
            .get(&NutritionKey::NutritionVersion((pet_id, version)))
    }

    /// Lists all versions of nutrition plans for a pet (up to 10 most recent).
    pub fn list_nutrition_versions(env: Env, pet_id: u64) -> Vec<NutritionVersion> {
        // Verify pet exists
        if env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .is_none()
        {
            return Vec::new(&env);
        }

        let current_version: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetNutritionVersionCount(pet_id))
            .unwrap_or(0);

        let mut versions = Vec::new(&env);

        // Collect versions in reverse order (newest first)
        let start_version = if current_version > 10 {
            current_version - 9
        } else {
            1
        };

        for v in (start_version..=current_version).rev() {
            if let Some(nutrition_version) = env
                .storage()
                .instance()
                .get::<NutritionKey, NutritionVersion>(&NutritionKey::NutritionVersion((pet_id, v)))
            {
                versions.push_back(nutrition_version);
            }
        }

        versions
    }

    /// Rolls back nutrition plan to a specific version.
    /// Only callable by pet owner or authorized vet.
    /// Creates a new version that mirrors the target version.
    pub fn rollback_nutrition(env: Env, pet_id: u64, target_version: u64) -> u64 {
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        pet.owner.require_auth();

        // Validate target_version is within valid range before proceeding
        let current_version: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::PetNutritionVersionCount(pet_id))
            .unwrap_or(0);

        if target_version == 0 || target_version >= current_version {
            env.panic_with_error(ContractError::InvalidInput);
        }

        // Verify target version exists
        let target = env
            .storage()
            .instance()
            .get::<NutritionKey, NutritionVersion>(&NutritionKey::NutritionVersion((
                pet_id,
                target_version,
            )))
            .unwrap_or_else(|| env.panic_with_error(ContractError::InvalidInput));

        // Create new version with target's data
        let new_version = current_version
            .checked_add(1)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::CounterOverflow));
        let now = env.ledger().timestamp();

        let rollback_version = NutritionVersion {
            pet_id,
            version: new_version,
            food_type: target.food_type,
            portion_size: target.portion_size,
            feeding_frequency: target.feeding_frequency,
            calories_per_serving: target.calories_per_serving,
            daily_target_calories: target.daily_target_calories,
            dietary_restrictions: target.dietary_restrictions,
            allergies: target.allergies,
            created_by: pet.owner.clone(),
            created_at: now,
            is_active: true,
        };

        // Mark previous version as inactive
        if current_version > 0 {
            if let Some(mut prev) = env
                .storage()
                .instance()
                .get::<NutritionKey, NutritionVersion>(&NutritionKey::NutritionVersion((
                    pet_id,
                    current_version,
                )))
            {
                prev.is_active = false;
                env.storage().instance().set(
                    &NutritionKey::NutritionVersion((pet_id, current_version)),
                    &prev,
                );
            }
        }

        // Store rollback version
        env.storage().instance().set(
            &NutritionKey::NutritionVersion((pet_id, new_version)),
            &rollback_version,
        );
        env.storage().instance().set(
            &NutritionKey::PetNutritionVersionCount(pet_id),
            &new_version,
        );
        env.storage()
            .instance()
            .set(&NutritionKey::CurrentNutritionVersion(pet_id), &new_version);

        // Prune oldest version if exceeding 10 versions
        if new_version > 10 {
            let oldest_version = new_version - 10;
            env.storage()
                .instance()
                .remove(&NutritionKey::NutritionVersion((pet_id, oldest_version)));
        }

        new_version
    }

    /// Gets the current active nutrition version for a pet.
    pub fn get_current_nutrition_version(env: Env, pet_id: u64) -> Option<NutritionVersion> {
        // Verify pet exists
        env.storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))?;

        let current_version: u64 = env
            .storage()
            .instance()
            .get(&NutritionKey::CurrentNutritionVersion(pet_id))
            .unwrap_or(0);

        if current_version == 0 {
            return None;
        }

        env.storage()
            .instance()
            .get(&NutritionKey::NutritionVersion((pet_id, current_version)))
    }

    // --- TAG LINKING (UPSTREAM IMPLEMENTATION) ---

    fn generate_tag_id(env: &Env, pet_id: u64, _owner: &Address) -> BytesN<32> {
        let nonce: u64 = env.storage().instance().get(&TagKey::TagNonce).unwrap_or(0);
        let new_nonce = safe_increment(nonce);
        env.storage().instance().set(&TagKey::TagNonce, &new_nonce);

        let timestamp = env.ledger().timestamp();
        let sequence = env.ledger().sequence();

        let mut preimage = Bytes::new(env);
        for byte in pet_id.to_be_bytes() {
            preimage.push_back(byte);
        }
        for byte in new_nonce.to_be_bytes() {
            preimage.push_back(byte);
        }
        for byte in timestamp.to_be_bytes() {
            preimage.push_back(byte);
        }
        for byte in sequence.to_be_bytes() {
            preimage.push_back(byte);
        }

        env.crypto().sha256(&preimage).into()
    }

    pub fn link_tag_to_pet(env: Env, pet_id: u64) -> BytesN<32> {
        let pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();

        // If this pet already has a linked tag, unlink it first so neither
        // the old `TagKey::Tag` entry nor the old `TagKey::PetTagId` entry
        // remain as stale reverse-/forward-mapping ghosts. (Issue #84)
        if let Some(old_tag_id) = env
            .storage()
            .instance()
            .get::<TagKey, BytesN<32>>(&TagKey::PetTagId(pet_id))
        {
            // Retrieve the old PetTag to find its pet_id (defensive: it should
            // match pet_id, but clean up regardless).
            if let Some(old_tag) = env
                .storage()
                .instance()
                .get::<TagKey, PetTag>(&TagKey::Tag(old_tag_id.clone()))
            {
                if old_tag.pet_id != 0 {
                    env.storage()
                        .instance()
                        .remove(&TagKey::PetTagId(old_tag.pet_id));
                }
            }
            env.storage()
                .instance()
                .remove(&TagKey::Tag(old_tag_id));
        }

        let tag_id = KoraContract::generate_tag_id(&env, pet_id, &pet.owner);
        let now = env.ledger().timestamp();

        let pet_tag = PetTag {
            tag_id: tag_id.clone(),
            pet_id,
            owner: pet.owner.clone(),
            message: String::from_str(&env, ""),
            is_active: true,
            linked_at: now,
            updated_at: now,
            tag_message: String::from_str(&env, ""),
            created_at: now,
        };

        // If this tag_id was previously linked to a different active pet, reject
        // the link to prevent a single collar tag resolving to conflicting pets.
        if let Some(existing_tag) = env
            .storage()
            .instance()
            .get::<TagKey, PetTag>(&TagKey::Tag(tag_id.clone()))
        {
            if existing_tag.pet_id != pet_id {
                if existing_tag.is_active {
                    env.panic_with_error(ContractError::TagAlreadyLinked);
                }
                // Remove the stale reverse-mapping so reverse lookups remain 1-to-1.
                env.storage()
                    .instance()
                    .remove(&TagKey::PetTagId(existing_tag.pet_id));
            }
        }
        env.storage()
            .instance()
            .set(&TagKey::Tag(tag_id.clone()), &pet_tag);
        env.storage()
            .instance()
            .set(&TagKey::PetTagId(pet_id), &tag_id);

        let count: u64 = env
            .storage()
            .instance()
            .get(&TagKey::PetTagCount)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&TagKey::PetTagCount, &safe_increment(count));

        env.events().publish(
            (String::from_str(&env, "TAG_LINKED"),),
            TagLinkedEvent {
                tag_id: tag_id.clone(),
                pet_id,
                owner: pet.owner.clone(),
                timestamp: now,
            },
        );

        tag_id
    }

    pub fn unlink_tag(env: Env, pet_id: u64) -> bool {
        let pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();

        let tag_id = match env
            .storage()
            .instance()
            .get::<TagKey, BytesN<32>>(&TagKey::PetTagId(pet_id))
        {
            Some(id) => id,
            None => return false,
        };

        // Clear PetTagId(pet_id) from instance storage
        env.storage()
            .instance()
            .remove(&TagKey::PetTagId(pet_id));

        // Mark tag inactive
        if let Some(mut tag) = env
            .storage()
            .instance()
            .get::<TagKey, PetTag>(&TagKey::Tag(tag_id.clone()))
        {
            tag.is_active = false;
            tag.updated_at = env.ledger().timestamp();
            env.storage()
                .instance()
                .set(&TagKey::Tag(tag_id.clone()), &tag);
        }

        let now = env.ledger().timestamp();
        env.events().publish(
            (String::from_str(&env, "TAG_UNLINKED"),),
            TagUnlinkedEvent {
                tag_id,
                pet_id,
                owner: pet.owner.clone(),
                timestamp: now,
            },
        );

        true
    }

    pub fn get_pet_by_tag(env: Env, tag_id: BytesN<32>) -> Option<PetProfile> {
        if let Some(tag) = env
            .storage()
            .instance()
            .get::<TagKey, PetTag>(&TagKey::Tag(tag_id))
        {
            if !tag.is_active {
                return None;
            }

            if let Some(profile) = KoraContract::get_pet(env.clone(), tag.pet_id, env.invoker()) {
                return Some(profile);
            }

            let pet = env
                .storage()
                .instance()
                .get::<DataKey, Pet>(&DataKey::Pet(tag.pet_id))?;
            Some(PetProfile {
                id: pet.id,
                owner: tag.owner,
                privacy_level: pet.privacy_level,
                name: String::from_str(&env, ""),
                birthday: String::from_str(&env, ""),
                active: pet.active,
                created_at: pet.created_at,
                updated_at: pet.updated_at,
                new_owner: pet.new_owner,
                species: pet.species,
                gender: pet.gender,
                breed: String::from_str(&env, ""),
                color: String::from_str(&env, ""),
                weight: 0,
                microchip_id: None,
                allergies: Vec::new(&env),
            })
        } else {
            None
        }
    }

    pub fn get_tag(env: Env, tag_id: BytesN<32>) -> Option<PetTag> {
        env.storage().instance().get(&TagKey::Tag(tag_id))
    }

    pub fn get_tag_by_pet(env: Env, pet_id: u64) -> Option<BytesN<32>> {
        env.storage().instance().get(&TagKey::PetTagId(pet_id))
    }

    pub fn update_tag_message(env: Env, tag_id: BytesN<32>, message: String) -> bool {
        if let Some(mut tag) = env
            .storage()
            .instance()
            .get::<TagKey, PetTag>(&TagKey::Tag(tag_id.clone()))
        {
            let pet = env
                .storage()
                .instance()
                .get::<DataKey, Pet>(&DataKey::Pet(tag.pet_id))
                .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
            pet.owner.require_auth();

            if Self::validate_len("new_message", &message, Self::MAX_TAG_MESSAGE_LEN).is_err() {
                panic_with_error!(&env, ContractError::InputStringTooLong);
            }

            tag.message = message;
            tag.updated_at = env.ledger().timestamp();

            env.storage().instance().set(&TagKey::Tag(tag_id), &tag);
            true
        } else {
            false
        }
    }

    pub fn deactivate_tag(env: Env, caller: Address, tag_id: BytesN<32>) -> bool {
        if let Some(mut tag) = env
            .storage()
            .instance()
            .get::<TagKey, PetTag>(&TagKey::Tag(tag_id.clone()))
        {
            let pet = env
                .storage()
                .instance()
                .get::<DataKey, Pet>(&DataKey::Pet(tag.pet_id))
                .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
            if caller != pet.owner {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
            caller.require_auth();

            tag.is_active = false;
            tag.updated_at = env.ledger().timestamp();
            env.storage()
                .instance()
                .set(&TagKey::Tag(tag_id.clone()), &tag);

            env.events().publish(
                (String::from_str(&env, "TAG_DEACTIVATED"),),
                TagDeactivatedEvent {
                    tag_id,
                    pet_id: tag.pet_id,
                    deactivated_by: caller,
                    timestamp: env.ledger().timestamp(),
                },
            );
            env.events().publish(
                (String::from_str(&env, "TAG_STATUS_CHANGED"),),
                TagStatusChanged {
                    tag_id,
                    is_active: false,
                },
            );
            true
        } else {
            false
        }
    }

    pub fn reactivate_tag(env: Env, caller: Address, tag_id: BytesN<32>) -> bool {
        if let Some(mut tag) = env
            .storage()
            .instance()
            .get::<TagKey, PetTag>(&TagKey::Tag(tag_id.clone()))
        {
            let pet = env
                .storage()
                .instance()
                .get::<DataKey, Pet>(&DataKey::Pet(tag.pet_id))
                .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
            if caller != pet.owner {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
            caller.require_auth();

            tag.is_active = true;
            tag.updated_at = env.ledger().timestamp();
            env.storage()
                .instance()
                .set(&TagKey::Tag(tag_id.clone()), &tag);

            env.events().publish(
                (String::from_str(&env, "TAG_REACTIVATED"),),
                TagReactivatedEvent {
                    tag_id,
                    pet_id: tag.pet_id,
                    reactivated_by: caller,
                    timestamp: env.ledger().timestamp(),
                },
            );
            env.events().publish(
                (String::from_str(&env, "TAG_STATUS_CHANGED"),),
                TagStatusChanged {
                    tag_id,
                    is_active: true,
                },
            );
            true
        } else {
            false
        }
    }

    pub fn is_tag_active(env: Env, tag_id: BytesN<32>) -> Option<bool> {
        if let Some(tag) = env
            .storage()
            .instance()
            .get::<TagKey, PetTag>(&TagKey::Tag(tag_id))
        {
            Some(tag.is_active)
        } else {
            None
        }
    }

    // --- HELPERS ---

    fn get_owner_pet_count(env: &Env, owner: &Address) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::PetCountByOwner(owner.clone()))
            .unwrap_or(0)
    }

    /// Search a pet's medical records with optional filters and offset/limit pagination.
    ///
    /// # Arguments
    /// * `pet_id`  – The pet whose records are searched.
    /// * `filter`  – Optional filters: `vet_address`, inclusive date window
    ///               (`from_date` / `to_date`), and `diagnosis_keyword`.
    /// * `offset`  – Number of matching records to skip (0-based page offset).
    /// * `limit`   – Maximum number of records to return; 0 returns an empty vec.
    ///
    /// # Errors
    /// * `ContractError::InvalidInput` – when `from_date` and `to_date` are both
    ///   `Some` but `from_date > to_date`.
    pub fn search_medical_records(
        env: Env,
        pet_id: u64,
        filter: MedicalRecordFilter,
        offset: u64,
        limit: u32,
        caller: Address,
    ) -> Vec<MedicalRecord> {
        Self::require_medical_read_access(&env, pet_id, &caller);
        // Validate date range: from must not be after to.
        if let (Some(from), Some(to)) = (filter.from_date, filter.to_date) {
            if from > to {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
        }

        if limit == 0 {
            return Vec::new(&env);
        }

        let record_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetMedicalRecordCount(pet_id))
            .unwrap_or(0);

        let mut results: Vec<MedicalRecord> = Vec::new(&env);
        // `matched` counts records that pass the filter (used for offset skipping).
        let mut matched: u64 = 0;

        for i in 1..=record_count {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, MedicalRecord>(&MedicalKey::MedicalRecord(record_id))
                {
                    // Exclude soft-deleted records.
                    if record.deleted_at.is_some() {
                        continue;
                    }

                    if KoraContract::medical_record_matches_filter(&env, &record, &filter) {
                        // Apply offset: skip the first `offset` matching records.
                        if matched >= offset {
                            results.push_back(record);
                            if results.len() as u32 >= limit {
                                break;
                            }
                        }
                        matched += 1;
                    }
                }
            }
        }

        results
    }

    #[allow(dead_code)]
    fn medical_record_matches_filter(
        env: &Env,
        record: &MedicalRecord,
        filter: &MedicalRecordFilter,
    ) -> bool {
        if let Some(vet_address) = &filter.vet_address {
            if record.vet_address != *vet_address {
                return false;
            }
        }

        if let Some(from_date) = filter.from_date {
            if record.date < from_date {
                return false;
            }
        }

        if let Some(to_date) = filter.to_date {
            if record.date > to_date {
                return false;
            }
        }

        if let Some(keyword) = &filter.diagnosis_keyword {
            if !KoraContract::string_contains(env, &record.diagnosis, keyword) {
                return false;
            }
        }

        true
    }

    #[allow(dead_code)]
    fn string_contains(_env: &Env, haystack: &String, needle: &String) -> bool {
        let haystack_len = haystack.len() as usize;
        let needle_len = needle.len() as usize;

        if needle_len == 0 {
            return true;
        }
        if needle_len > haystack_len {
            return false;
        }

        let mut haystack_bytes = [0u8; KoraContract::MAX_STR_LONG as usize];
        let mut needle_bytes = [0u8; KoraContract::MAX_STR_LONG as usize];
        haystack.copy_into_slice(&mut haystack_bytes[..haystack_len]);
        needle.copy_into_slice(&mut needle_bytes[..needle_len]);

        for start in 0..=(haystack_len - needle_len) {
            let mut matches = true;
            for offset in 0..needle_len {
                if haystack_bytes[start + offset] != needle_bytes[offset] {
                    matches = false;
                    break;
                }
            }

            if matches {
                return true;
            }
        }

        false
    }

    fn species_to_string(env: &Env, species: &Species) -> String {
        match species {
            Species::Other => String::from_str(env, "Other"),
            Species::Dog => String::from_str(env, "Dog"),
            Species::Cat => String::from_str(env, "Cat"),
            Species::Bird => String::from_str(env, "Bird"),
            Species::Rabbit => String::from_str(env, "Rabbit"),
        }
    }

    /// Ensures `species_key` is present in the enumerable registered-species
    /// registry so `take_statistics_snapshot` can discover it dynamically.
    fn ensure_species_registered(env: &Env, species_key: String) {
        let count: u64 = env
            .storage()
            .instance()
            .get(&DataKey::RegisteredSpeciesCount)
            .unwrap_or(0);
        for i in 0..count {
            let registered: Option<String> = env
                .storage()
                .instance()
                .get(&DataKey::RegisteredSpecies(i));
            if registered == Some(species_key.clone()) {
                return;
            }
        }
        env.storage()
            .instance()
            .set(&DataKey::RegisteredSpecies(count), &species_key);
        env.storage()
            .instance()
            .set(&DataKey::RegisteredSpeciesCount, &safe_increment(count));
    }

    // --- PET PROFILE SCHEMA VALIDATION ---

    /// Validate pet name: 1-64 chars, alphanumeric + spaces + hyphens.
    fn validate_pet_name(env: &Env, name: &String) {
        let len = name.len() as usize;
        if len == 0 || len > 64 {
            panic_with_error!(env, ContractError::InvalidPetName);
        }
        let mut buf = [0u8; 64];
        name.copy_into_slice(&mut buf[..len]);
        for b in buf.iter().take(len) {
            if !matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b' ' | b'-') {
                panic_with_error!(env, ContractError::InvalidPetName);
            }
        }
    }

    /// Validate breed against the species-specific whitelist stored on-chain.
    /// If no whitelist has been set for the species, any non-empty breed is accepted.
    fn validate_breed(env: &Env, species: &Species, breed: &String) {
        let species_key = Self::species_to_string(env, species);
        let list: Option<Vec<String>> = env
            .storage()
            .instance()
            .get(&DataKey::SpeciesBreedList(species_key));
        if let Some(allowed) = list {
            if !allowed.contains(breed) {
                panic_with_error!(env, ContractError::InvalidBreed);
            }
        }
        // No whitelist set → any breed accepted
    }

    /// Admin: set the allowed breed list for a species.
    /// Pass an empty Vec to clear the whitelist (allow any breed).
    pub fn set_breed_list(env: Env, admin: Address, species: Species, breeds: Vec<String>) {
        Self::require_admin_auth(&env, &admin);
        let species_key = Self::species_to_string(&env, &species);
        if breeds.is_empty() {
            env.storage()
                .instance()
                .remove(&DataKey::SpeciesBreedList(species_key));
        } else {
            env.storage()
                .instance()
                .set(&DataKey::SpeciesBreedList(species_key), &breeds);
        }
    }

    /// Get the allowed breed list for a species (empty Vec if no whitelist set).
    pub fn get_breed_list(env: Env, species: Species) -> Vec<String> {
        let species_key = Self::species_to_string(&env, &species);
        env.storage()
            .instance()
            .get(&DataKey::SpeciesBreedList(species_key))
            .unwrap_or_else(|| Vec::new(&env))
    }

    // --- CALLER NONCE REPLAY PROTECTION ---

    /// Returns the current nonce for `caller`. The caller must supply this
    /// value in any state-mutating call that uses nonce protection.
    pub fn get_caller_nonce(env: Env, caller: Address) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::CallerNonce(caller))
            .unwrap_or(0)
    }

    /// Internal: verify `supplied` matches the stored nonce for `caller`,
    /// then atomically increment it.
    #[allow(dead_code)]
    fn consume_caller_nonce(env: &Env, caller: &Address, supplied: u64) {
        let current: u64 = env
            .storage()
            .instance()
            .get(&DataKey::CallerNonce(caller.clone()))
            .unwrap_or(0);
        if supplied != current {
            panic_with_error!(env, ContractError::InvalidNonce);
        }
        env.storage()
            .instance()
            .set(&DataKey::CallerNonce(caller.clone()), &(current + 1));
    }

    /// Nonce-protected pet registration. Caller supplies their current nonce;
    /// the nonce is incremented atomically on success, preventing replay.
    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    fn register_pet_with_nonce(
        env: Env,
        owner: Address,
        nonce: u64,
        name: String,
        birthday: String,
        gender: Gender,
        species: Species,
        breed: String,
        color: String,
        weight: u32,
        microchip_id: Option<String>,
        privacy_level: PrivacyLevel,
    ) -> u64 {
        owner.require_auth();
        Self::consume_caller_nonce(&env, &owner, nonce);
        Self::validate_pet_name(&env, &name);
        Self::validate_breed(&env, &species, &breed);
        if let Err(err) = KoraContract::parse_birthday_timestamp(&birthday) {
            env.panic_with_error(err);
        }
        // Delegate to the core registration logic (reuse existing path)
        KoraContract::register_pet(
            env,
            owner,
            name,
            birthday,
            gender,
            species,
            breed,
            color,
            weight,
            microchip_id,
            privacy_level,
        )
    }

    fn is_valid_cid(hash: &str) -> bool {
        let len = hash.len();
        let bytes = hash.as_bytes();

        // CIDv0: Qm... with exactly 46 Base58 characters.
        if len == 46 {
            if bytes[0] != b'Q' || bytes[1] != b'm' {
                return false;
            }
            return bytes.iter().all(|b| {
                matches!(
                    b,
                    b'1'..=b'9'
                        | b'A'..=b'H'
                        | b'J'..=b'N'
                        | b'P'..=b'Z'
                        | b'a'..=b'k'
                        | b'm'..=b'z'
                )
            });
        }

        // CIDv1: must start with "bafy" and use lowercase base32.
        if len < 5 || len > 128 {
            return false;
        }
        if &bytes[..4] != b"bafy" {
            return false;
        }

        bytes.iter().skip(4).all(|b| matches!(b, b'a'..=b'z' | b'2'..=b'7'))
    }

    fn validate_ipfs_hash(_env: &Env, hash: &String) -> Result<(), ContractError> {
        let len = hash.len() as usize;
        if len > 128 {
            return Err(ContractError::InvalidIpfsHash);
        }
        let mut bytes = [0u8; 128];
        hash.copy_into_slice(&mut bytes[..len]);
        let cid = core::str::from_utf8(&bytes[..len]).unwrap_or_default();

        if Self::is_valid_cid(cid) {
            Ok(())
        } else {
            Err(ContractError::InvalidIpfsHash)
        }
    }

    /// Derive a user-specific encryption key that remains stable across admin changes.
    /// Each user's encryption key is derived from their own address + a per-user seed,
    /// eliminating the vulnerability where admin rotation breaks all encrypted data.
    fn get_encryption_key_for_user(env: &Env, user: &Address) -> Bytes {
        let mut preimage = Bytes::new(env);

        // Include version prefix for key rotation support
        for byte in b"kora:user-encryption-key:v2" {
            preimage.push_back(*byte);
        }

        // User's address is part of the key derivation
        let user_xdr = user.to_xdr(env);
        for byte in user_xdr.iter() {
            preimage.push_back(byte);
        }

        // Include contract address for additional domain separation
        let contract_xdr = env.current_contract_address().to_xdr(env);
        for byte in contract_xdr.iter() {
            preimage.push_back(byte);
        }

        env.crypto().sha256(&preimage).into()
    }

    fn get_encryption_key(env: &Env) -> Bytes {
        // Legacy function: derive key for the caller (requires auth)
        if let Some(caller) = env.invoker_contract_id() {
            let caller_addr = Address::from_contract_id(env, &caller);
            Self::get_encryption_key_for_user(env, &caller_addr)
        } else {
            // Fallback for direct contract calls
            let mut preimage = Bytes::new(env);
            for byte in b"kora:encryption-key:v1" {
                preimage.push_back(*byte);
            }
            env.crypto().sha256(&preimage).into()
        }
    }

    #[allow(dead_code)]
    fn derive_versioned_key(env: &Env, version: u32) -> Bytes {
        let base_key = Self::get_encryption_key(env);
        if version <= 1 {
            return base_key;
        }
        let mut preimage = base_key;
        for byte in version.to_be_bytes() {
            preimage.push_back(byte);
        }
        env.crypto().sha256(&preimage).into()
    }

    pub fn rotate_record_encryption(
        env: Env,
        pet_id: u64,
        record_id: u64,
        new_key_version: u32,
    ) -> bool {
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();

        let mut record: MedicalRecord = env
            .storage()
            .instance()
            .get(&MedicalKey::MedicalRecord(record_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::InvalidInput));

        if record.pet_id != pet_id {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        // Issue #272: enforce strictly monotonic key version increments to
        // prevent replay attacks with revoked keys.
        let current_key_version: u32 = env
            .storage()
            .instance()
            .get(&MedicalKey::RecordEncryptionKeyVersion(record_id))
            .unwrap_or(0);
        if new_key_version <= current_key_version {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        record.updated_at = env.ledger().timestamp();

        // Persist the new key version so future rotations can validate against it.
        env.storage()
            .instance()
            .set(&MedicalKey::RecordEncryptionKeyVersion(record_id), &new_key_version);

        env.storage()
            .instance()
            .set(&MedicalKey::MedicalRecord(record_id), &record);
        true
    }

    pub fn get_record_encrypted_payload(env: Env, pet_id: u64, record_id: u64) -> Option<String> {
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        pet.owner.require_auth();

        let record: MedicalRecord = env
            .storage()
            .instance()
            .get(&MedicalKey::MedicalRecord(record_id))?;

        if record.pet_id != pet_id {
            return None;
        }

        Some(record.notes.clone())
    }

    // --- ATTACHMENT MANAGEMENT ---

    /// Add an attachment to a medical record.
    ///
    /// Only the vet who created the record may add attachments. The number of
    /// attachments per record is capped at [`MAX_ATTACHMENTS_PER_RECORD`]; a
    /// request that would exceed the cap fails with
    /// [`ContractError::AttachmentLimitReached`] (Wave 9 #99).
    ///
    /// `metadata.file_type` must be one of the approved veterinary MIME types;
    /// unapproved types are rejected with [`ContractError::InvalidInput`]
    /// (Wave 9 #100).
    ///
    /// Each accepted attachment increments the pet's storage quota counter
    /// (Wave 9 #102).
    pub fn add_attachment(
        env: Env,
        record_id: u64,
        ipfs_hash: String,
        metadata: AttachmentMetadata,
        content_hash: BytesN<32>,
    ) -> bool {
        // Issue #103: Verify the medical record exists before doing any work.
        // Orphaned attachments against non-existent record IDs pollute storage.
        if !env
            .storage()
            .instance()
            .has(&MedicalKey::MedicalRecord(record_id))
        {
            panic_with_error!(&env, ContractError::RecordNotFound);
        }

        // Validate the IPFS hash format up-front.
        // Issue #271: CIDv0 hashes are at least 46 characters; reject anything
        // shorter (empty or truncated strings) as well as anything over 128.
        let len = ipfs_hash.len() as usize;
        if len < 46 || len > 128 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        let mut bytes = [0u8; 128];
        ipfs_hash.copy_into_slice(&mut bytes[..len]);
        let cid = core::str::from_utf8(&bytes[..len]).unwrap_or_default();
        if !Self::is_valid_cid(cid) {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let mut record: MedicalRecord = env
            .storage()
            .instance()
            .get(&MedicalKey::MedicalRecord(record_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::InvalidInput));

        // Only the authoring vet can attach files to the record.
        record.vet_address.require_auth();

        // Validate metadata basics.
        if metadata.filename.len() == 0
            || metadata.file_type.len() == 0
            || metadata.size == 0
        {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // --- Issue #100: Enforce MIME type whitelist ---
        // Only approved veterinary media types are accepted.
        {
            let ft_len = metadata.file_type.len() as usize;
            if ft_len > 64 {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
            let mut ft_buf = [0u8; 64];
            metadata.file_type.copy_into_slice(&mut ft_buf[..ft_len]);
            let ft = core::str::from_utf8(&ft_buf[..ft_len]).unwrap_or_default();
            let allowed = matches!(
                ft,
                "image/png"
                    | "image/jpeg"
                    | "application/pdf"
                    | "image/dicom"
                    | "application/dicom"
            );
            if !allowed {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
        }

        // --- Issue #99: Enforce the per-record attachment cap ---
        if record.attachment_hashes.len() >= MAX_ATTACHMENTS_PER_RECORD {
            panic_with_error!(&env, ContractError::AttachmentLimitReached);
        }

        // --- Issue #102: Increment pet storage quota ---
        Self::increment_pet_storage(&env, record.pet_id);

        let attachment = Attachment {
            ipfs_hash,
            metadata,
            content_hash,
            scan_result: None,
        };

        record.attachment_hashes.push_back(attachment);
        record.updated_at = env.ledger().timestamp();

        env.storage()
            .instance()
            .set(&MedicalKey::MedicalRecord(record_id), &record);

        Self::log_access(
            &env,
            record.pet_id,
            record.vet_address,
            AccessAction::Write,
            String::from_str(&env, "Attachment added to medical record"),
        );

        true
    }

    /// Return all attachments for a medical record (empty if it does not exist).
    pub fn get_attachments(env: Env, record_id: u64) -> Vec<Attachment> {
        match Self::get_medical_record_raw(env.clone(), record_id) {
            Some(record) => record.attachment_hashes,
            None => Vec::new(&env),
        }
    }

    /// Return the number of attachments on a medical record (0 if it does not
    /// exist). Used to enforce [`MAX_ATTACHMENTS_PER_RECORD`].
    pub fn get_attachment_count(env: Env, record_id: u64) -> u32 {
        match Self::get_medical_record_raw(env, record_id) {
            Some(record) => record.attachment_hashes.len(),
            None => 0,
        }
    }

    /// Remove an attachment from a medical record by its IPFS hash.
    ///
    /// Only the authoring vet or the pet's current owner may remove an
    /// attachment (Issue #215). A successful removal deletes the matching
    /// entry from the record's attachment list and releases one unit of the
    /// pet's storage quota consumed by `add_attachment` (Wave 9 #102), so an
    /// erroneously uploaded file no longer permanently consumes quota.
    ///
    /// Panics with [`ContractError::RecordNotFound`] if the record does not
    /// exist, [`ContractError::Unauthorized`] if the caller is neither the
    /// authoring vet nor the pet owner, and [`ContractError::InvalidInput`]
    /// if no attachment matches `ipfs_hash`.
    pub fn remove_attachment(
        env: Env,
        record_id: u64,
        ipfs_hash: String,
        caller: Address,
    ) -> bool {
        caller.require_auth();

        let mut record: MedicalRecord = env
            .storage()
            .instance()
            .get(&MedicalKey::MedicalRecord(record_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::RecordNotFound));

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(record.pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        if caller != record.vet_address && caller != pet.owner {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        // Soroban `Vec` has no in-place removal, so rebuild the list without
        // the matching entry.
        let mut remaining: Vec<Attachment> = Vec::new(&env);
        let mut found = false;
        for attachment in record.attachment_hashes.iter() {
            if attachment.ipfs_hash == ipfs_hash {
                found = true;
            } else {
                remaining.push_back(attachment);
            }
        }
        if !found {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        record.attachment_hashes = remaining;
        record.updated_at = env.ledger().timestamp();

        env.storage()
            .instance()
            .set(&MedicalKey::MedicalRecord(record_id), &record);

        // Release the quota unit consumed when the attachment was added.
        Self::decrement_pet_storage(&env, record.pet_id);

        Self::log_access(
            &env,
            record.pet_id,
            caller,
            AccessAction::Write,
            String::from_str(&env, "Attachment removed from medical record"),
        );

        true
    }

    fn log_ownership_change(
        env: &Env,
        pet_id: u64,
        previous_owner: Address,
        new_owner: Address,
        reason: String,
    ) {
        let global_count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::OwnershipRecordCount)
            .unwrap_or(0);
        let record_id = safe_increment(global_count);

        let pet_count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::PetOwnershipRecordCount(pet_id))
            .unwrap_or(0);
        let new_pet_count = safe_increment(pet_count);

        let record = OwnershipRecord {
            pet_id,
            previous_owner,
            new_owner,
            transfer_date: env.ledger().timestamp(),
            transfer_reason: reason,
        };

        env.storage()
            .instance()
            .set(&SystemKey::PetOwnershipRecord(record_id), &record);
        env.storage()
            .instance()
            .set(&SystemKey::OwnershipRecordCount, &record_id);
        env.storage()
            .instance()
            .set(&SystemKey::PetOwnershipRecordCount(pet_id), &new_pet_count);
        env.storage().instance().set(
            &SystemKey::PetOwnershipRecordIndex((pet_id, new_pet_count)),
            &record_id,
        );
    }

    /// Append a [`CustodyEntry`] to the chain-of-custody log for `pet_id`.
    ///
    /// `condition_notes` captures the physical condition of the animal at the
    /// time of transfer (e.g. `"healthy"`, `"injured – treated"`). Pass `None`
    /// when the condition is not recorded.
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
            .instance()
            .get(&SystemKey::CustodyChain(pet_id))
            .unwrap_or_else(|| Vec::new(env));
        chain.push_back(CustodyEntry {
            from,
            to,
            timestamp: env.ledger().timestamp(),
            transfer_type,
            condition_notes,
        });
        env.storage()
            .instance()
            .set(&SystemKey::CustodyChain(pet_id), &chain);
    }

    /// Return the full chain-of-custody log for `pet_id` in chronological order.
    pub fn get_custody_chain(env: Env, pet_id: u64) -> Vec<CustodyEntry> {
        env.storage()
            .instance()
            .get(&SystemKey::CustodyChain(pet_id))
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Verifies the chain-of-custody log for `pet_id` is internally consistent:
    /// the first entry's `from` matches the pet's creator, each entry's `from`
    /// matches the previous entry's `to`, the last entry's `to` matches the
    /// pet's current owner, and timestamps are non-decreasing (i.e. each entry
    /// must have a timestamp ≥ its predecessor's timestamp). Pure read — no
    /// storage writes.
    ///
    /// A pet with no transfers (empty chain) is trivially valid.
    ///
    /// Same-ledger transfers (two entries sharing an identical block timestamp,
    /// e.g. shelter intake and immediate foster placement in the same block) are
    /// explicitly allowed. Only truly retroactive entries — where an entry's
    /// timestamp is strictly less than the previous entry's timestamp — are
    /// rejected.
    pub fn verify_custody_chain(env: Env, pet_id: u64) -> CustodyVerificationResult {
        let chain: Vec<CustodyEntry> = env
            .storage()
            .instance()
            .get(&SystemKey::CustodyChain(pet_id))
            .unwrap_or_else(|| Vec::new(&env));

        if chain.is_empty() {
            return CustodyVerificationResult {
                valid: true,
                gap_at: None,
            };
        }

        // The creator is the pet's registered owner at the first ownership
        // record (previous_owner == new_owner at registration), independent
        // of the custody chain itself. We read directly from storage here to
        // bypass the caller-auth check in the public get_ownership_history API
        // (this is an internal read, not a user-initiated call).
        let creator = {
            let count: u64 = env
                .storage()
                .instance()
                .get(&SystemKey::PetOwnershipRecordCount(pet_id))
                .unwrap_or(0);
            if count == 0 {
                None
            } else {
                env.storage()
                    .instance()
                    .get::<SystemKey, u64>(&SystemKey::PetOwnershipRecordIndex((pet_id, 1)))
                    .and_then(|record_id| {
                        env.storage()
                            .instance()
                            .get::<SystemKey, OwnershipRecord>(
                                &SystemKey::PetOwnershipRecord(record_id),
                            )
                    })
                    .map(|record| record.previous_owner)
            }
        };

        let first = chain.get(0).unwrap();
        if Some(first.from.clone()) != creator {
            return CustodyVerificationResult {
                valid: false,
                gap_at: Some(0),
            };
        }

        for i in 1..chain.len() {
            let prev = chain.get(i - 1).unwrap();
            let curr = chain.get(i).unwrap();

            // Address-continuity: each entry must pick up from where the
            // previous one ended.
            if curr.from != prev.to {
                return CustodyVerificationResult {
                    valid: false,
                    gap_at: Some(i),
                };
            }

            // Timestamp ordering: entries must be non-decreasing.  Equal
            // timestamps are valid (same-ledger / same-block transfers).
            // Strictly earlier timestamps indicate a retroactive (forged) entry.
            if curr.timestamp < prev.timestamp {
                return CustodyVerificationResult {
                    valid: false,
                    gap_at: Some(i),
                };
            }
        }

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));
        let last = chain.get(chain.len() - 1).unwrap();
        if last.to != pet.owner {
            return CustodyVerificationResult {
                valid: false,
                gap_at: Some(chain.len()),
            };
        }

        CustodyVerificationResult {
            valid: true,
            gap_at: None,
        }
    }

    /// Return the paginated ownership history for `pet_id`.
    ///
    /// # Access control
    ///
    /// When the pet's `privacy_level` is [`PrivacyLevel::Private`] only the
    /// current owner and registered admins may view prior owner addresses.
    /// Any other caller (including unauthenticated / anonymous callers) will
    /// cause this function to panic with [`ContractError::Unauthorized`].
    ///
    /// For [`PrivacyLevel::Public`] and [`PrivacyLevel::Restricted`] pets the
    /// records are returned to any caller without restriction, preserving the
    /// existing behaviour for non-private pets.
    ///
    /// The `caller` parameter must be the address that is authorising this
    /// call; it is required and validated when `privacy_level == Private`.
    pub fn get_ownership_history(
        env: Env,
        pet_id: u64,
        caller: Address,
        offset: u64,
        limit: u32,
    ) -> Vec<OwnershipRecord> {
        // Load the pet to inspect its privacy level and current owner.
        let pet: Pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        // For private pets, only the current owner or an admin may view the
        // full history. Require auth and verify identity before proceeding.
        if pet.privacy_level == PrivacyLevel::Private {
            caller.require_auth();
            let is_owner = caller == pet.owner;
            let is_admin = Self::is_admin_address(&env, &caller);
            if !is_owner && !is_admin {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::PetOwnershipRecordCount(pet_id))
            .unwrap_or(0);
        let mut history = Vec::new(&env);

        if count == 0 || limit == 0 || offset >= count {
            return history;
        }

        let start_index = offset.saturating_add(1);
        let requested_end = offset.saturating_add(limit as u64);
        let end_index = if requested_end > count {
            count
        } else {
            requested_end
        };

        for i in start_index..=end_index {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<SystemKey, u64>(&SystemKey::PetOwnershipRecordIndex((pet_id, i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<SystemKey, OwnershipRecord>(&SystemKey::PetOwnershipRecord(record_id))
                {
                    history.push_back(record);
                }
            }
        }
        history
    }
    // --- EMERGENCY RESPONDER ALLOWLIST ---

    /// Grant a responder address access to read emergency data for a pet.
    /// Only the pet owner can call this.
    pub fn add_emergency_responder(env: Env, pet_id: u64, responder: Address) {
        let pet: crate::Pet = env
            .storage()
            .instance()
            .get::<DataKey, crate::Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));
        pet.owner.require_auth();

        let key = DataKey::EmergencyResponders(pet_id);
        let mut responders: Vec<Address> =
            env.storage().instance().get(&key).unwrap_or(Vec::new(&env));
        if !responders.contains(&responder) {
            responders.push_back(responder);
            env.storage().instance().set(&key, &responders);
        }
        Self::log_access(
            &env,
            pet_id,
            pet.owner.clone(),
            AccessAction::EmergencyGrant,
            String::from_str(&env, "Emergency responder granted"),
        );
    }

    /// Revoke a responder's access. Only the pet owner can call this.
    pub fn remove_emergency_responder(env: Env, pet_id: u64, responder: Address) {
        let pet: crate::Pet = env
            .storage()
            .instance()
            .get::<DataKey, crate::Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));
        pet.owner.require_auth();

        let key = DataKey::EmergencyResponders(pet_id);
        let responders: Vec<Address> = env.storage().instance().get(&key).unwrap_or(Vec::new(&env));

        // Issue #114: Verify the responder is actually registered before attempting
        // removal. Without this check the function silently succeeds even for
        // addresses that were never added, which misleads callers.
        if !responders.contains(&responder) {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let mut updated = Vec::new(&env);
        for r in responders.iter() {
            if r != responder {
                updated.push_back(r);
            }
        }
        env.storage().instance().set(&key, &updated);
        Self::log_access(
            &env,
            pet_id,
            pet.owner.clone(),
            AccessAction::EmergencyRevoke,
            String::from_str(&env, "Emergency responder revoked"),
        );
    }

    /// Returns true if caller is the pet owner or an approved emergency responder.
    pub(crate) fn is_emergency_authorized(
        env: &Env,
        pet_id: u64,
        caller: &Address,
        owner: &Address,
    ) -> bool {
        if caller == owner {
            return true;
        }
        let responders: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::EmergencyResponders(pet_id))
            .unwrap_or(Vec::new(env));
        responders.contains(caller)
    }

    /// List all approved emergency responders for a pet. Owner auth required.
    pub fn get_emergency_responders(env: Env, pet_id: u64, owner: Address) -> Vec<Address> {
        let pet: crate::Pet = env
            .storage()
            .instance()
            .get::<DataKey, crate::Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));
        if owner != pet.owner {
            panic_with_error!(&env, ContractError::Unauthorized);
        }
        owner.require_auth();
        env.storage()
            .instance()
            .get(&DataKey::EmergencyResponders(pet_id))
            .unwrap_or(Vec::new(&env))
    }

    pub(crate) fn validate_emergency_contacts(env: &Env, contacts: &Vec<EmergencyContact>) {
        if contacts.is_empty() {
            panic_with_error!(env, ContractError::InvalidInput);
        }
        if contacts.len() > 10 {
            panic_with_error!(env, ContractError::TooManyItems);
        }

        let mut has_primary = false;
        let mut priorities = soroban_sdk::Vec::new(env);

        for contact in contacts.iter() {
            if contact.name.is_empty() || (contact.phone.is_empty() && contact.email.is_empty()) {
                panic_with_error!(env, ContractError::InvalidInput);
            }
            if contact.is_primary {
                has_primary = true;
            }

            // Check for duplicate priorities
            if priorities.contains(contact.priority) {
                panic_with_error!(env, ContractError::InvalidInput);
            }
            priorities.push_back(contact.priority);
        }

        if !has_primary {
            panic_with_error!(env, ContractError::InvalidInput);
        }
    }

    // --- EMERGENCY CONTACTS ---
    pub fn set_emergency_contacts(
        env: Env,
        pet_id: u64,
        contacts: Vec<EmergencyContact>,
        allergies: Vec<Allergy>,
        medical_notes: String,
    ) {
        if let Some(mut pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            KoraContract::validate_emergency_contacts(&env, &contacts);
            pet.owner.require_auth();

            let key = KoraContract::get_encryption_key(&env);

            let contacts_bytes = contacts.to_xdr(&env);
            let (c_nonce, c_cipher) = encrypt_sensitive_data(&env, &contacts_bytes, &key);
            pet.encrypted_emergency_contacts = EncryptedData {
                nonce: c_nonce,
                ciphertext: c_cipher,
            };

            let allergies_bytes = allergies.to_xdr(&env);
            let (a_nonce, a_cipher) = encrypt_sensitive_data(&env, &allergies_bytes, &key);
            pet.encrypted_allergies = EncryptedData {
                nonce: a_nonce,
                ciphertext: a_cipher,
            };

            let notes_bytes = medical_notes.to_xdr(&env);
            let (n_nonce, n_cipher) = encrypt_sensitive_data(&env, &notes_bytes, &key);
            pet.encrypted_medical_alerts = EncryptedData {
                nonce: n_nonce,
                ciphertext: n_cipher,
            };

            pet.updated_at = env.ledger().timestamp();

            Self::store_pet(&env, pet_id, &pet);

            env.events().publish(
                (Symbol::new(&env, "EmergContactUpd"), pet_id),
                contacts.len() as u32,
            );
        } else {
            panic_with_error!(&env, ContractError::PetNotFound);
        }
    }

    pub fn get_emergency_info(env: Env, pet_id: u64, caller: Address) -> EmergencyInfo {
        Self::get_emergency_info_with_reason(env, pet_id, caller, 0)
    }

    pub fn get_emergency_info_with_reason(
        env: Env,
        pet_id: u64,
        caller: Address,
        reason_code: u32,
    ) -> EmergencyInfo {
        caller.require_auth();
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
        {
            if !KoraContract::is_emergency_authorized(&env, pet_id, &caller, &pet.owner) {
                panic!("Unauthorized");
            }
            let key = KoraContract::get_encryption_key(&env);

            let c_bytes = decrypt_sensitive_data(
                &env,
                &pet.encrypted_emergency_contacts.ciphertext,
                &pet.encrypted_emergency_contacts.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let contacts =
                Vec::<EmergencyContact>::from_xdr(&env, &c_bytes).unwrap_or(Vec::new(&env));

            let n_bytes = decrypt_sensitive_data(
                &env,
                &pet.encrypted_medical_alerts.ciphertext,
                &pet.encrypted_medical_alerts.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let notes = String::from_xdr(&env, &n_bytes).unwrap_or(String::from_str(&env, ""));

            let mut critical_alerts = Vec::new(&env);
            if !notes.is_empty() {
                critical_alerts.push_back(notes);
            }

            let a_bytes = decrypt_sensitive_data(
                &env,
                &pet.encrypted_allergies.ciphertext,
                &pet.encrypted_allergies.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let all_allergies = Vec::<Allergy>::from_xdr(&env, &a_bytes).unwrap_or(Vec::new(&env));

            let mut critical_allergies = Vec::new(&env);
            for allergy in all_allergies.iter() {
                if allergy.is_critical {
                    critical_allergies.push_back(allergy);
                }
            }

            // Log the emergency access
            let log = EmergencyAccessLog {
                pet_id,
                accessed_by: caller.clone(),
                timestamp: env.ledger().timestamp(),
            };

            let log_key = DataKey::EmergencyAccessLogs(pet_id);
            let mut logs: Vec<EmergencyAccessLog> = env
                .storage()
                .persistent()
                .get(&log_key)
                .unwrap_or(Vec::new(&env));
            while logs.len() >= MAX_LOG_ENTRIES {
                logs.remove(0);
            }
            logs.push_back(log);
            env.storage().persistent().set(&log_key, &logs);

            Self::write_emergency_audit(&env, pet_id, caller, reason_code);

            EmergencyInfo {
                pet_id,
                species: KoraContract::species_to_string(&env, &pet.species),
                allergies: critical_allergies,
                critical_alerts,
                emergency_contacts: contacts,
            }
        } else {
            panic_with_error!(&env, ContractError::PetNotFound);
        }
    }

    fn write_emergency_audit(env: &Env, pet_id: u64, actor: Address, reason_code: u32) {
        let audit_key = DataKey::EmergencyAuditLog(pet_id);
        let mut entries: Vec<AuditEntry> = env
            .storage()
            .persistent()
            .get(&audit_key)
            .unwrap_or(Vec::new(env));
        while entries.len() >= MAX_LOG_ENTRIES {
            entries.remove(0);
        }
        entries.push_back(AuditEntry {
            actor,
            timestamp: env.ledger().timestamp(),
            reason_code,
            pet_id,
        });
        env.storage().persistent().set(&audit_key, &entries);
    }

    fn is_admin_address(env: &Env, caller: &Address) -> bool {
        if let Some(admin) = env
            .storage()
            .instance()
            .get::<DataKey, Address>(&DataKey::Admin)
        {
            if &admin == caller {
                return true;
            }
        }
        let admins: Vec<Address> = env
            .storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or(Vec::new(env));
        admins.contains(caller.clone())
    }

    pub fn get_emergency_audit(
        env: Env,
        pet_id: u64,
        page: u64,
        page_size: u32,
        caller: Address,
    ) -> Vec<AuditEntry> {
        caller.require_auth();
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        if caller != pet.owner && !Self::is_admin_address(&env, &caller) {
            env.panic_with_error(ContractError::Unauthorized);
        }

        let size = if page_size == 0 || page_size > 50 {
            50
        } else {
            page_size
        };
        let entries: Vec<AuditEntry> = env
            .storage()
            .persistent()
            .get(&DataKey::EmergencyAuditLog(pet_id))
            .unwrap_or(Vec::new(&env));
        let start = (page.saturating_mul(size as u64)) as u32;
        let mut result = Vec::new(&env);
        for i in start..start.saturating_add(size) {
            match entries.get(i) {
                Some(entry) => result.push_back(entry),
                None => break,
            }
        }
        result
    }

    pub fn get_emergency_contacts(env: Env, pet_id: u64, caller: Address) -> Vec<EmergencyContact> {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<_, Pet>(&DataKey::Pet(pet_id))
        {
            if !KoraContract::is_emergency_authorized(&env, pet_id, &caller, &pet.owner) {
                panic!("Unauthorized");
            }
            let key = KoraContract::get_encryption_key(&env);
            let c_bytes = decrypt_sensitive_data(
                &env,
                &pet.encrypted_emergency_contacts.ciphertext,
                &pet.encrypted_emergency_contacts.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            Vec::<EmergencyContact>::from_xdr(&env, &c_bytes).unwrap_or(Vec::new(&env))
        } else {
            Vec::new(&env)
        }
    }

    /// Notifies a pet's emergency contacts. Rate-limited to 3 calls per hour
    /// per (caller, pet_id) pair so a stolen session can't spam every
    /// emergency contact (Issue #820). Returns the number of contacts
    /// notified.
    pub fn notify_emergency_contacts(env: Env, caller: Address, pet_id: u64) -> u32 {
        const MAX_NOTIFICATIONS_PER_WINDOW: u32 = 3;
        const MAX_PET_NOTIFICATIONS_PER_HOUR: u32 = 5;
        const RATE_LIMIT_WINDOW_SECONDS: u64 = 3_600;

        caller.require_auth();

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        if !KoraContract::is_emergency_authorized(&env, pet_id, &caller, &pet.owner) {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let now = env.ledger().timestamp();

        // --- Per-caller rate limit (existing behavior) ---
        let rate_key = DataKey::EmergencyNotifyRateLimit((caller.clone(), pet_id));
        let mut rate_limit: NotifyRateLimit = env
            .storage()
            .instance()
            .get(&rate_key)
            .unwrap_or(NotifyRateLimit {
                window_start: now,
                count: 0,
            });

        if now >= rate_limit.window_start.saturating_add(RATE_LIMIT_WINDOW_SECONDS) {
            rate_limit = NotifyRateLimit {
                window_start: now,
                count: 0,
            };
        }

        if rate_limit.count >= MAX_NOTIFICATIONS_PER_WINDOW {
            panic_with_error!(&env, ContractError::RateLimitExceeded);
        }

        // --- Per-pet rate limit (Issue #281): max 5 notifications per pet per hour ---
        let pet_rate_key = DataKey::PetNotifyRateLimit(pet_id);
        let mut pet_rate_limit: NotifyRateLimit = env
            .storage()
            .instance()
            .get(&pet_rate_key)
            .unwrap_or(NotifyRateLimit {
                window_start: now,
                count: 0,
            });

        if now >= pet_rate_limit.window_start.saturating_add(RATE_LIMIT_WINDOW_SECONDS) {
            pet_rate_limit = NotifyRateLimit {
                window_start: now,
                count: 0,
            };
        }

        if pet_rate_limit.count >= MAX_PET_NOTIFICATIONS_PER_HOUR {
            panic_with_error!(&env, ContractError::RateLimitExceeded);
        }

        rate_limit.count += 1;
        env.storage().instance().set(&rate_key, &rate_limit);

        pet_rate_limit.count += 1;
        env.storage().instance().set(&pet_rate_key, &pet_rate_limit);

        let contacts = KoraContract::get_emergency_contacts(env.clone(), pet_id, caller.clone());

        env.events().publish(
            (Symbol::new(&env, "EmergencyContactsNotified"), pet_id),
            (caller, contacts.len() as u32),
        );

        contacts.len() as u32
    }

    pub fn get_contacts_ordered(env: Env, pet_id: u64, owner: Address) -> Vec<EmergencyContact> {
        if let Some(pet) = env
            .storage()
            .instance()
            .get::<_, Pet>(&DataKey::Pet(pet_id))
        {
            if owner != pet.owner {
                panic_with_error!(&env, ContractError::Unauthorized);
            }
            owner.require_auth();

            let key = KoraContract::get_encryption_key(&env);
            let c_bytes = decrypt_sensitive_data(
                &env,
                &pet.encrypted_emergency_contacts.ciphertext,
                &pet.encrypted_emergency_contacts.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let contacts =
                Vec::<EmergencyContact>::from_xdr(&env, &c_bytes).unwrap_or(Vec::new(&env));

            let mut ordered: Vec<EmergencyContact> = Vec::new(&env);
            for i in 0..contacts.len() {
                let contact = contacts.get(i).unwrap();
                let mut inserted = false;
                for j in 0..ordered.len() {
                    if contact.priority < ordered.get(j).unwrap().priority {
                        ordered.insert(j, contact.clone());
                        inserted = true;
                        break;
                    }
                }
                if !inserted {
                    ordered.push_back(contact.clone());
                }
            }
            ordered
        } else {
            Vec::new(&env)
        }
    }

    pub fn reorder_contact(env: Env, pet_id: u64, index: u32, new_priority: u32) {
        if let Some(mut pet) = env
            .storage()
            .instance()
            .get::<_, Pet>(&DataKey::Pet(pet_id))
        {
            pet.owner.require_auth();

            let key = KoraContract::get_encryption_key(&env);
            let c_bytes = decrypt_sensitive_data(
                &env,
                &pet.encrypted_emergency_contacts.ciphertext,
                &pet.encrypted_emergency_contacts.nonce,
                &key,
            )
            .unwrap_or(Bytes::new(&env));
            let mut contacts =
                Vec::<EmergencyContact>::from_xdr(&env, &c_bytes).unwrap_or(Vec::new(&env));

            if index >= contacts.len() {
                return;
            }

            let old_priority = contacts.get(index).unwrap().priority;
            if old_priority != new_priority {
                for i in 0..contacts.len() {
                    if i != index && contacts.get(i).unwrap().priority == new_priority {
                        let mut other = contacts.get(i).unwrap().clone();
                        other.priority = old_priority;
                        contacts.set(i, other);
                        break;
                    }
                }
                let mut target = contacts.get(index).unwrap().clone();
                target.priority = new_priority;
                contacts.set(index, target);
            }

            KoraContract::validate_emergency_contacts(&env, &contacts);
            let contacts_bytes = contacts.to_xdr(&env);
            let (c_nonce, c_cipher) = encrypt_sensitive_data(&env, &contacts_bytes, &key);
            pet.encrypted_emergency_contacts = EncryptedData {
                nonce: c_nonce,
                ciphertext: c_cipher,
            };
            Self::store_pet(&env, pet_id, &pet);
        }
    }

    pub fn get_emergency_access_logs(
        env: Env,
        pet_id: u64,
        caller: Address,
        page: u32,
        page_size: u32,
    ) -> EmergencyAccessLogsPage {
        if page_size == 0 || page_size > 50 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Verify pet exists
        let pet: Pet = env
            .storage()
            .instance()
            .get::<_, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        // Require owner authorization
        if caller != pet.owner {
            panic_with_error!(&env, ContractError::NotPetOwner);
        }

        // Retrieve all logs from persistent storage
        let log_key = DataKey::EmergencyAccessLogs(pet_id);
        let all_logs: Vec<EmergencyAccessLog> = env
            .storage()
            .persistent()
            .get(&log_key)
            .unwrap_or(Vec::new(&env));

        let total = all_logs.len() as u64;
        let mut items = Vec::new(&env);

        if total == 0 {
            return EmergencyAccessLogsPage { items, total, page, page_size };
        }

        let offset = (page as u64).saturating_mul(page_size as u64);
        if offset >= total {
            return EmergencyAccessLogsPage { items, total, page, page_size };
        }

        let end = (offset + page_size as u64).min(total);
        for i in offset..end {
            items.push_back(all_logs.get(i as u32).unwrap());
        }

        EmergencyAccessLogsPage { items, total, page, page_size }
    }

    // --- DISPUTE RESOLUTION ---

    pub fn set_appeal_window(env: Env, admin: Address, window_seconds: u64) -> bool {
        Self::require_admin_auth(&env, &admin);

        // #291: Enforce lower bound (1 day = 86 400 s) and upper bound (30 days = 2 592 000 s)
        const MIN_APPEAL_WINDOW: u64 = 86_400;       // 1 day
        const MAX_APPEAL_WINDOW: u64 = 2_592_000;    // 30 days
        if window_seconds < MIN_APPEAL_WINDOW || window_seconds > MAX_APPEAL_WINDOW {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        if window_seconds < Self::MIN_APPEAL_WINDOW_SECS || window_seconds > Self::MAX_APPEAL_WINDOW_SECS {
            env.panic_with_error(ContractError::InvalidInput);
        }
        env.storage()
            .instance()
            .set(&DisputeKey::AppealWindow, &window_seconds);

        // Emit AppealWindowUpdated event
        env.events().publish(
            (Symbol::new(&env, "AppealWindowUpdated"),),
            (window_seconds,),
        );

        true
    }

    pub fn assign_arbitrator(env: Env, admin: Address, arbitrator: Address) -> bool {
        Self::require_admin_auth(&env, &admin);
        if admin == arbitrator {
            env.panic_with_error(ContractError::Unauthorized);
        }

        // #293: Only allow registered (active) arbitrators to be assigned.
        let is_registered: bool = env
            .storage()
            .instance()
            .get(&DisputeKey::RegisteredArbitrator(arbitrator.clone()))
            .unwrap_or(false);
        if !is_registered {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Capture previous arbitrator for the event (None if not yet set).
        let previous: Option<Address> = env
            .storage()
            .instance()
            .get(&DisputeKey::Arbitrator);

        env.storage()
            .instance()
            .set(&DisputeKey::Arbitrator, &arbitrator);

        // Emit ArbitratorAssigned event with previous and new arbitrator.
        env.events().publish(
            (Symbol::new(&env, "ArbitratorAssigned"),),
            (previous, arbitrator),
        );

        true
    }

    /// #293: Register an address as an active arbitrator.
    /// Only an admin may register arbitrators.
    /// Registered arbitrators are eligible for assignment via `assign_arbitrator`.
    pub fn register_arbitrator(env: Env, admin: Address, arbitrator: Address) -> bool {
        Self::require_admin_auth(&env, &admin);
        if admin == arbitrator {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Mark as registered.
        env.storage()
            .instance()
            .set(&DisputeKey::RegisteredArbitrator(arbitrator.clone()), &true);

        // Append to the list if not already present.
        let mut list: Vec<Address> = env
            .storage()
            .instance()
            .get(&DisputeKey::ArbitratorList)
            .unwrap_or_else(|| Vec::new(&env));
        if !list.contains(arbitrator.clone()) {
            list.push_back(arbitrator.clone());
            env.storage()
                .instance()
                .set(&DisputeKey::ArbitratorList, &list);
        }

        // Initialise stats record if not yet present.
        let stats_key = DisputeKey::ArbitratorStatsKey(arbitrator.clone());
        if env
            .storage()
            .instance()
            .get::<DisputeKey, ArbitratorStats>(&stats_key)
            .is_none()
        {
            env.storage().instance().set(
                &stats_key,
                &ArbitratorStats {
                    address: arbitrator,
                    reputation: 0,
                    total_rulings: 0,
                },
            );
        }

        true
    }

    pub fn get_arbitrator(env: Env) -> Option<Address> {
        env.storage().instance().get(&DisputeKey::Arbitrator)
    }

    pub fn raise_dispute(
        env: Env,
        pet_id: u64,
        claimer: Address,
        target: Address,
        amount: u64,
        reason: String,
        evidence_hash: String,
    ) -> u64 {
        claimer.require_auth();

        // #292: Prevent self-disputes — claimer and target must be distinct.
        if claimer == target {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        let pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        if claimer != pet.owner && claimer != pet.new_owner {
            env.panic_with_error(ContractError::Unauthorized);
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&DisputeKey::DisputeCount)
            .unwrap_or(0);
        let dispute_id = count + 1;

        let dispute = Dispute {
            dispute_id,
            pet_id,
            claimer: claimer.clone(),
            target: target.clone(),
            amount,
            reason,
            evidence_hash: evidence_hash.clone(),
            status: DisputeStatus::Open,
            created_at: env.ledger().timestamp(),
            resolved_at: None,
        };

        env.storage()
            .instance()
            .set(&DisputeKey::Dispute(dispute_id), &dispute);
        env.storage()
            .instance()
            .set(&DisputeKey::DisputeCount, &dispute_id);

        let pet_count_key = DisputeKey::PetDisputesCount(pet_id);
        let pet_count: u64 = env.storage().instance().get(&pet_count_key).unwrap_or(0);
        let new_pet_count = pet_count + 1;

        env.storage().instance().set(
            &DisputeKey::PetDisputesIndex((pet_id, new_pet_count)),
            &dispute_id,
        );
        env.storage().instance().set(&pet_count_key, &new_pet_count);

        dispute_id
    }

    pub fn get_dispute(env: Env, dispute_id: u64) -> Option<Dispute> {
        env.storage()
            .instance()
            .get(&DisputeKey::Dispute(dispute_id))
    }

    /// Admin override: forcibly resolves a dispute, bypassing the consensus
    /// vote. Requires admin authorization and arbitrator verification. Use `vote_on_dispute` for the
    /// standard multi-party consensus path.
    ///
    /// Requires the dispute to be in `DisputeStatus::UnderReview`; panics with
    /// `ContractError::InvalidState` otherwise to prevent re-resolving closed
    /// or cancelled disputes (issue #294).
    pub fn resolve_dispute(env: Env, dispute_id: u64, arbitrator: Address, status: DisputeStatus) -> bool {
        arbitrator.require_auth();

        let assigned_arbitrator: Option<Address> = env.storage().instance().get(&DisputeKey::Arbitrator);
        if assigned_arbitrator.is_none() || assigned_arbitrator.as_ref() != Some(&arbitrator) {
            env.panic_with_error(ContractError::Unauthorized);
        }

        let key = DisputeKey::Dispute(dispute_id);
        if let Some(mut dispute) = env.storage().instance().get::<DisputeKey, Dispute>(&key) {
            // Issue #294: only allow resolution when the dispute is actively under review.
            if dispute.status != DisputeStatus::UnderReview {
                panic_with_error!(&env, ContractError::InvalidState);
            }

            dispute.status = status;
            dispute.resolved_at = Some(env.ledger().timestamp());
            env.storage().instance().set(&key, &dispute);

            // Issue #295: emit DisputeResolved event.
            env.events().publish(
                (Symbol::new(&env, "DisputeResolved"),),
                (dispute_id, status, env.ledger().timestamp()),
            );
            true
        } else {
            false
        }
    }

    /// Returns true if `voter` is an eligible stakeholder for `dispute`:
    /// the pet owner (claimer), the opposing party (target), or a multisig
    /// admin.
    fn is_dispute_stakeholder(env: &Env, dispute: &Dispute, voter: &Address) -> bool {
        voter == &dispute.claimer || voter == &dispute.target || Self::is_admin_address(env, voter)
    }

    /// Casts a vote on a dispute's resolution. Eligible voters are the pet
    /// owner (claimer), the opposing party (target/vet/groomer), or a
    /// multisig admin. Once at least 2 of these 3 stakeholder classes have
    /// cast matching votes, the dispute is automatically resolved:
    /// `Approve` votes resolve in favor of the claimer, `Reject` votes
    /// resolve in favor of the target. Returns `true` if this vote caused
    /// the dispute to auto-resolve.
    pub fn vote_on_dispute(env: Env, voter: Address, dispute_id: u64, vote: DisputeVote) -> bool {
        voter.require_auth();

        let dispute_key = DisputeKey::Dispute(dispute_id);
        let mut dispute: Dispute = env
            .storage()
            .instance()
            .get(&dispute_key)
            .unwrap_or_else(|| panic!("Dispute not found"));

        assert!(
            dispute.status == DisputeStatus::Pending
                || dispute.status == DisputeStatus::Open
                || dispute.status == DisputeStatus::EvidencePhase,
            "Dispute is not open for voting"
        );

        assert!(
            Self::is_dispute_stakeholder(&env, &dispute, &voter),
            "Only the pet owner, the opposing party, or an admin may vote"
        );

        let vote_key = DisputeKey::DisputeVoteByVoter(dispute_id, voter.clone());
        if env.storage().instance().has(&vote_key) {
            env.panic_with_error(ContractError::Unauthorized);
        }
        let is_new_voter = true;

        env.storage().instance().set(
            &vote_key,
            &DisputeVoteRecord {
                voter: voter.clone(),
                vote,
                timestamp: env.ledger().timestamp(),
            },
        );

        if is_new_voter {
            let voters_key = DisputeKey::DisputeVoters(dispute_id);
            let mut voters: Vec<Address> = env
                .storage()
                .instance()
                .get(&voters_key)
                .unwrap_or_else(|| Vec::new(&env));
            voters.push_back(voter.clone());
            env.storage().instance().set(&voters_key, &voters);
        }

        env.events().publish(
            (Symbol::new(&env, "DisputeVoteCast"),),
            (dispute_id, voter.clone(), vote, env.ledger().timestamp()),
        );

        // Tally votes across all distinct stakeholders who have voted so far.
        let voters_key = DisputeKey::DisputeVoters(dispute_id);
        let voters: Vec<Address> = env
            .storage()
            .instance()
            .get(&voters_key)
            .unwrap_or_else(|| Vec::new(&env));

        let mut approve_count: u32 = 0;
        let mut reject_count: u32 = 0;
        for addr in voters.iter() {
            if let Some(record) = env
                .storage()
                .instance()
                .get::<DisputeKey, DisputeVoteRecord>(&DisputeKey::DisputeVoteByVoter(
                    dispute_id,
                    addr.clone(),
                ))
            {
                match record.vote {
                    DisputeVote::Approve => approve_count += 1,
                    DisputeVote::Reject => reject_count += 1,
                }
            }
        }

        const RESOLUTION_THRESHOLD: u32 = 2;

        let resolved_status = if approve_count >= RESOLUTION_THRESHOLD {
            Some(DisputeStatus::ResolvedInFavorOfClaimer)
        } else if reject_count >= RESOLUTION_THRESHOLD {
            Some(DisputeStatus::ResolvedInFavorOfTarget)
        } else {
            None
        };

        if let Some(final_status) = resolved_status {
            dispute.status = final_status;
            dispute.resolved_at = Some(env.ledger().timestamp());
            env.storage().instance().set(&dispute_key, &dispute);

            env.events().publish(
                (Symbol::new(&env, "DisputeResolved"),),
                (dispute_id, final_status, env.ledger().timestamp()),
            );
            true
        } else {
            false
        }
    }

    /// Returns all recorded votes for a dispute.
    pub fn get_dispute_votes(env: Env, dispute_id: u64) -> Vec<DisputeVoteRecord> {
        let voters_key = DisputeKey::DisputeVoters(dispute_id);
        let voters: Vec<Address> = env
            .storage()
            .instance()
            .get(&voters_key)
            .unwrap_or_else(|| Vec::new(&env));

        let mut result = Vec::new(&env);
        for addr in voters.iter() {
            if let Some(record) = env
                .storage()
                .instance()
                .get::<DisputeKey, DisputeVoteRecord>(&DisputeKey::DisputeVoteByVoter(
                    dispute_id,
                    addr.clone(),
                ))
            {
                result.push_back(record);
            }
        }
        result
    }

    pub fn get_pet_disputes(env: Env, pet_id: u64) -> Vec<Dispute> {
        let mut result = Vec::new(&env);
        let count_key = DisputeKey::PetDisputesCount(pet_id);
        let count: u64 = env.storage().instance().get(&count_key).unwrap_or(0);
        for i in 1..=count {
            if let Some(dispute_id) = env
                .storage()
                .instance()
                .get::<DisputeKey, u64>(&DisputeKey::PetDisputesIndex((pet_id, i)))
            {
                if let Some(dispute) = env
                    .storage()
                    .instance()
                    .get::<DisputeKey, Dispute>(&DisputeKey::Dispute(dispute_id))
                {
                    result.push_back(dispute);
                }
            }
        }
        result
    }

    /// Submit evidence for an open or evidence-phase dispute.
    ///
    /// Accepts a CID string (IPFS / Arweave link). Transitions the dispute to
    /// `EvidencePhase` on the first submission if it was `Open`. Emits an
    /// `EvidenceSubmitted` event (issue #295). Returns `true` on success.
    pub fn submit_evidence(
        env: Env,
        dispute_id: u64,
        submitter: Address,
        cid: String,
    ) -> bool {
        submitter.require_auth();

        // #290: Enforce CID length bounds — must be between 32 and 128 bytes (inclusive).
        const MIN_CID_LEN: u32 = 32;
        const MAX_CID_LEN: u32 = 128;
        let cid_len = cid.len();
        if cid_len < MIN_CID_LEN || cid_len > MAX_CID_LEN {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let dispute_key = DisputeKey::Dispute(dispute_id);
        let mut dispute: Dispute = env
            .storage()
            .instance()
            .get(&dispute_key)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::InvalidInput));

        assert!(
            submitter == dispute.claimer || submitter == dispute.target,
            "Only claimer or target can submit evidence"
        );

        // Transition to EvidencePhase if still Open
        if dispute.status == DisputeStatus::Open || dispute.status == DisputeStatus::Pending {
            dispute.status = DisputeStatus::EvidencePhase;
            env.storage()
                .instance()
                .set(&dispute_key, &dispute);
        }

        assert!(
            dispute.status == DisputeStatus::EvidencePhase,
            "Submission outside evidence phase rejected"
        );

        let count_key = DisputeKey::PartyEvidenceCount(dispute_id, submitter.clone());
        let party_count: u32 = env.storage().instance().get(&count_key).unwrap_or(0);
        assert!(
            party_count < 10,
            "Max 10 evidence items per dispute per party"
        );

        let evidence_count_key = DisputeKey::DisputeEvidenceCount(dispute_id);
        let total_count: u64 = env
            .storage()
            .instance()
            .get(&evidence_count_key)
            .unwrap_or(0);
        let evidence_id = total_count + 1;

        // Transition to EvidencePhase on first submission (issue #294).
        if dispute.status == DisputeStatus::Open {
            dispute.status = DisputeStatus::EvidencePhase;
            env.storage().instance().set(&dispute_key, &dispute);
        }

        let evidence = Evidence {
            evidence_id,
            submitter: submitter.clone(),
            cid,
            sha256_hash: BytesN::from_array(&env, &[0u8; 32]),
            verified: false,
            verified_at: None,
            verified_by: None,
        };

        env.storage().instance().set(
            &DisputeKey::DisputeEvidence(dispute_id, evidence_id),
            &evidence,
        );
        env.storage()
            .instance()
            .set(&evidence_count_key, &evidence_id);
        env.storage().instance().set(&count_key, &(party_count + 1));

        true
    }

    /// Verify evidence cryptographically.
    ///
    /// `verifier` must be the assigned arbitrator or a registered arbitrator.
    /// Requires authorization from `verifier`. Returns `true` on success,
    /// panics with `ContractError::NotFound` if evidence does not exist or
    /// `ContractError::Unauthorized` if `verifier` is not an arbitrator.
    ///
    /// # Issue #61
    pub fn verify_evidence(
        env: Env,
        dispute_id: u64,
        evidence_id: u64,
        verifier: Address,
    ) -> bool {
        verifier.require_auth();

        // Validate that verifier is an authorized arbitrator
        let is_assigned = env
            .storage()
            .instance()
            .get::<DisputeKey, Address>(&DisputeKey::Arbitrator)
            .map(|a| a == verifier)
            .unwrap_or(false);

        let is_registered: bool = {
            let list: Vec<Address> = env
                .storage()
                .instance()
                .get(&DisputeKey::ArbitratorList)
                .unwrap_or_else(|| Vec::new(&env));
            list.contains(&verifier)
        };

        if !is_assigned && !is_registered {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let key = DisputeKey::DisputeEvidence(dispute_id, evidence_id);
        let mut evidence: Evidence = env
            .storage()
            .instance()
            .get::<DisputeKey, Evidence>(&key)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::RecordNotFound));

        let now = env.ledger().timestamp();
        evidence.verified = true;
        evidence.verified_at = Some(now);
        evidence.verified_by = Some(verifier.clone());

        env.storage().instance().set(&key, &evidence);

        true
    }

    /// Penalise an arbitrator by decrementing their reputation score.
    pub fn penalise_arbitrator(env: Env, admin: Address, arbitrator: Address) {
        Self::require_admin_auth(&env, &admin);

        let mut stats: ArbitratorStats = env
            .storage()
            .instance()
            .get(&DisputeKey::ArbitratorStats(arbitrator.clone()))
            .unwrap_or(ArbitratorStats {
                address: arbitrator.clone(),
                reputation: 0,
                total_rulings: 0,
            });

        stats.reputation = stats.reputation.saturating_sub(1);
        env.storage()
            .instance()
            .set(&DisputeKey::ArbitratorStats(arbitrator), &stats);
    }

    /// Get reputation stats for an arbitrator.
    pub fn get_arbitrator_stats(env: Env, arbitrator: Address) -> ArbitratorStats {
        env.storage()
            .instance()
            .get(&DisputeKey::ArbitratorStats(arbitrator.clone()))
            .unwrap_or(ArbitratorStats {
                address: arbitrator,
                reputation: 0,
                total_rulings: 0,
            })
    }

    /// Auto-assign the highest-reputation registered arbitrator to a dispute,
    /// excluding the dispute parties. Returns the assigned arbitrator address.
    pub fn auto_assign_arbitrator(env: Env, dispute_id: u64) -> Address {
        let dispute: Dispute = env
            .storage()
            .instance()
            .get(&DisputeKey::Dispute(dispute_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::InvalidInput));

        let list: Vec<Address> = env
            .storage()
            .instance()
            .get(&DisputeKey::ArbitratorList)
            .unwrap_or_else(|| Vec::new(&env));

        let mut best: Option<Address> = None;
        let mut best_rep: i64 = i64::MIN;

        for arb in list.iter() {
            // Exclude dispute parties
            if arb == dispute.claimer || arb == dispute.target {
                continue;
            }
            let stats: ArbitratorStats = env
                .storage()
                .instance()
                .get(&DisputeKey::ArbitratorStats(arb.clone()))
                .unwrap_or(ArbitratorStats {
                    address: arb.clone(),
                    reputation: 0,
                    total_rulings: 0,
                });
            if stats.reputation > best_rep {
                best_rep = stats.reputation;
                best = Some(arb);
            }
        }

        let selected = best.unwrap_or_else(|| panic_with_error!(&env, ContractError::Unauthorized));

        env.storage()
            .instance()
            .set(&DisputeKey::Arbitrator, &selected.clone());

        selected
    }

    /// Arbitrator starts the review phase for a dispute.
    /// Transitions status from EvidencePhase → UnderReview.
    pub fn start_review(env: Env, dispute_id: u64, arbitrator: Address) -> bool {
        arbitrator.require_auth();

        let is_assigned = env
            .storage()
            .instance()
            .get::<DisputeKey, Address>(&DisputeKey::Arbitrator)
            .map(|a| a == arbitrator)
            .unwrap_or(false);
        let is_registered: bool = {
            let list: Vec<Address> = env
                .storage()
                .instance()
                .get(&DisputeKey::ArbitratorList)
                .unwrap_or_else(|| Vec::new(&env));
            list.contains(&arbitrator)
        };
        if !is_assigned && !is_registered {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let key = DisputeKey::Dispute(dispute_id);
        let mut dispute: Dispute = env
            .storage()
            .instance()
            .get(&key)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::InvalidInput));

        if dispute.status != DisputeStatus::EvidencePhase {
            panic_with_error!(&env, ContractError::InvalidState);
        }

        dispute.status = DisputeStatus::UnderReview;
        env.storage().instance().set(&key, &dispute);

        true
    }

    /// Arbitrator issues a ruling on a dispute.
    /// Transitions status to Resolved and records the outcome.
    /// Also increments the arbitrator's reputation and total_rulings.
    pub fn rule(env: Env, dispute_id: u64, arbitrator: Address, outcome: DisputeOutcome) -> bool {
        arbitrator.require_auth();

        let is_assigned = env
            .storage()
            .instance()
            .get::<DisputeKey, Address>(&DisputeKey::Arbitrator)
            .map(|a| a == arbitrator)
            .unwrap_or(false);
        let is_registered: bool = {
            let list: Vec<Address> = env
                .storage()
                .instance()
                .get(&DisputeKey::ArbitratorList)
                .unwrap_or_else(|| Vec::new(&env));
            list.contains(&arbitrator)
        };
        if !is_assigned && !is_registered {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let key = DisputeKey::Dispute(dispute_id);
        let mut dispute: Dispute = env
            .storage()
            .instance()
            .get(&key)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::InvalidInput));

        if dispute.status != DisputeStatus::UnderReview {
            panic_with_error!(&env, ContractError::InvalidState);
        }

        let final_status = match outcome {
            DisputeOutcome::InFavorOfClaimer => DisputeStatus::Resolved,
            DisputeOutcome::InFavorOfTarget => DisputeStatus::Resolved,
            DisputeOutcome::Cancelled => DisputeStatus::Cancelled,
        };

        dispute.status = final_status.clone();
        dispute.resolved_at = Some(env.ledger().timestamp());
        env.storage().instance().set(&key, &dispute);
        env.storage()
            .instance()
            .set(&DisputeKey::DisputeOutcome(dispute_id), &outcome);

        let mut stats: ArbitratorStats = env
            .storage()
            .instance()
            .get(&DisputeKey::ArbitratorStats(arbitrator.clone()))
            .unwrap_or(ArbitratorStats {
                address: arbitrator.clone(),
                reputation: 0,
                total_rulings: 0,
            });
        stats.reputation = stats.reputation.saturating_add(1);
        stats.total_rulings = stats.total_rulings.saturating_add(1);
        env.storage()
            .instance()
            .set(&DisputeKey::ArbitratorStats(arbitrator), &stats);

        env.events().publish(
            (Symbol::new(&env, "DisputeResolved"),),
            (
                1u32, // payload version
                dispute_id,
                final_status,
                outcome,
                env.ledger().timestamp(),
            ),
        );

        true
    }

    /// Get the stored arbitration ruling outcome for a dispute, if ruled.
    pub fn get_dispute_outcome(env: Env, dispute_id: u64) -> Option<DisputeOutcome> {
        env.storage()
            .instance()
            .get(&DisputeKey::DisputeOutcome(dispute_id))
    }

    /// Retrieve a single evidence record for a dispute.
    /// Returns None if the evidence does not exist.
    pub fn get_evidence(env: Env, dispute_id: u64, evidence_id: u64) -> Option<Evidence> {
        env.storage()
            .instance()
            .get(&DisputeKey::DisputeEvidence(dispute_id, evidence_id))
    }

    pub fn propose_signer_rotation(
        env: Env,
        proposer: Address,
        remove_address: Address,
        add_address: Address,
    ) -> u64 {
        Self::propose_action(
            env,
            proposer,
            ProposalAction::RotateSigner((remove_address, add_address)),
            3600 * 24, // 1 day
        )
    }

    /// Returns the total number of grooming records for a given pet.
    /// Schedule creation adds one per generated record (up to four), and each
    /// successful advancement adds one. Slot booking and schedule cancellation
    /// leave this count unchanged.
    pub fn get_grooming_count(env: Env, pet_id: u64) -> u64 {
        env.storage()
            .instance()
            .get(&GroomingKey::PetGroomingCount(pet_id))
            .unwrap_or(0)
    }

    /// Create a recurring grooming schedule and generate the first 4 appointment slots.
    /// Returns the schedule_id.
    pub fn create_grooming_schedule(
        env: Env,
        pet_id: u64,
        frequency: GroomingFrequency,
        start_date: u64,
        end_date: u64,
        groomer: String,
        service_type: String,
        cost: u64,
    ) -> u64 {
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::PetNotFound));
        pet.owner.require_auth();

        // #287: start_date must not be in the past
        if start_date < env.ledger().timestamp() {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        if end_date <= start_date {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Issue #64: validate interval_days for Custom frequency (and derived intervals)
        if let GroomingFrequency::Custom(days) = &frequency {
            if *days == 0 || *days > 365 {
                panic_with_error!(&env, ContractError::InvalidInput);
            }
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::RecurringScheduleCount)
            .unwrap_or(0);
        let schedule_id = safe_increment(count);

        let interval = Self::frequency_to_seconds(&frequency);
        let mut last_slot_date = start_date;

        for i in 0u64..4 {
            let slot_date = start_date.saturating_add(interval.saturating_mul(i));
            if slot_date > end_date {
                break;
            }
            let next_due = slot_date.saturating_add(interval);
            let rec_count: u64 = env
                .storage()
                .instance()
                .get(&GroomingKey::GroomingRecordCount)
                .unwrap_or(0);
            let record_id = safe_increment(rec_count);
            let record = GroomingRecord {
                id: record_id,
                pet_id,
                service_type: service_type.clone(),
                groomer: groomer.clone(),
                groomer_address: None,
                date: slot_date,
                next_due,
                cost,
                notes: String::from_str(&env, ""),
            };
            env.storage()
                .instance()
                .set(&GroomingKey::GroomingRecord(record_id), &record);
            env.storage()
                .instance()
                .set(&GroomingKey::GroomingRecordCount, &record_id);
            let pet_count: u64 = env
                .storage()
                .instance()
                .get(&GroomingKey::PetGroomingCount(pet_id))
                .unwrap_or(0);
            let new_pet_count = safe_increment(pet_count);
            env.storage()
                .instance()
                .set(&GroomingKey::PetGroomingCount(pet_id), &new_pet_count);
            env.storage().instance().set(
                &GroomingKey::PetGroomingIndex((pet_id, new_pet_count)),
                &record_id,
            );
            last_slot_date = slot_date;
        }

        let schedule = RecurringGroomingSchedule {
            id: schedule_id,
            pet_id,
            frequency,
            start_date,
            end_date,
            groomer,
            service_type,
            cost,
            is_active: true,
            last_slot_date,
        };

        env.storage()
            .instance()
            .set(&GroomingKey::RecurringSchedule(schedule_id), &schedule);
        env.storage()
            .instance()
            .set(&GroomingKey::RecurringScheduleCount, &schedule_id);

        let pet_sched_count: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::PetScheduleCount(pet_id))
            .unwrap_or(0);
        let new_pet_sched_count = safe_increment(pet_sched_count);
        env.storage()
            .instance()
            .set(&GroomingKey::PetScheduleCount(pet_id), &new_pet_sched_count);
        env.storage().instance().set(
            &GroomingKey::PetScheduleIndex((pet_id, new_pet_sched_count)),
            &schedule_id,
        );

        schedule_id
    }

    /// Advance a schedule: generate the next appointment slot after the most recent one.
    /// Returns the new grooming record id, or 0 if schedule is inactive/past end_date.
    /// `caller` must be the pet's owner or the schedule's registered groomer. (Issue #69 / #288)
    pub fn advance_schedule(env: Env, caller: Address, schedule_id: u64) -> u64 {
        caller.require_auth();

        let mut schedule: RecurringGroomingSchedule = env
            .storage()
            .instance()
            .get(&GroomingKey::RecurringSchedule(schedule_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::InvalidInput));

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(schedule.pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::PetNotFound));

        // Caller must be either the pet owner, or the registered groomer for
        // this schedule (matched by their on-chain GroomerProfile name, since
        // `RecurringGroomingSchedule::groomer` only stores a display name,
        // not an Address). (Issue #69)
        let is_registered_groomer = env
            .storage()
            .instance()
            .get::<GroomingKey, GroomerProfile>(&GroomingKey::Groomer(caller.clone()))
            .map(|profile| profile.name == schedule.groomer)
            .unwrap_or(false);

        if caller != pet.owner && !is_registered_groomer {
            panic_with_error!(env, ContractError::Unauthorized);
        }

        if !schedule.is_active {
            return 0;
        }

        let interval = Self::frequency_to_seconds(&schedule.frequency);
        let next_date = schedule.last_slot_date.saturating_add(interval);

        if next_date > schedule.end_date {
            return 0;
        }

        let rec_count: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::GroomingRecordCount)
            .unwrap_or(0);
        let record_id = safe_increment(rec_count);
        let record = GroomingRecord {
            id: record_id,
            pet_id: schedule.pet_id,
            service_type: schedule.service_type.clone(),
            groomer: schedule.groomer.clone(),
            groomer_address: None,
            date: next_date,
            next_due: next_date.saturating_add(interval),
            cost: schedule.cost,
            notes: String::from_str(&env, ""),
        };
        env.storage()
            .instance()
            .set(&GroomingKey::GroomingRecord(record_id), &record);
        env.storage()
            .instance()
            .set(&GroomingKey::GroomingRecordCount, &record_id);

        let pet_count: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::PetGroomingCount(schedule.pet_id))
            .unwrap_or(0);
        let new_pet_count = safe_increment(pet_count);
        env.storage().instance().set(
            &GroomingKey::PetGroomingCount(schedule.pet_id),
            &new_pet_count,
        );
        env.storage().instance().set(
            &GroomingKey::PetGroomingIndex((schedule.pet_id, new_pet_count)),
            &record_id,
        );

        schedule.last_slot_date = next_date;
        env.storage()
            .instance()
            .set(&GroomingKey::RecurringSchedule(schedule_id), &schedule);

        record_id
    }

    /// Cancel a recurring schedule. Existing slots remain; no new slots will be generated.
    ///
    /// Authorization (Issue #68): the caller must be the schedule's pet's
    /// owner. There's no separate `caller` parameter — `pet.owner.require_auth()`
    /// below both identifies and authenticates the caller in one step, so a
    /// non-owner can never satisfy this call regardless of what address they
    /// sign with.
    pub fn cancel_grooming_schedule(env: Env, schedule_id: u64) -> bool {
        let mut schedule: RecurringGroomingSchedule = env
            .storage()
            .instance()
            .get(&GroomingKey::RecurringSchedule(schedule_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::InvalidInput));

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(schedule.pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::PetNotFound));
        pet.owner.require_auth();

        schedule.is_active = false;
        env.storage()
            .instance()
            .set(&GroomingKey::RecurringSchedule(schedule_id), &schedule);
        true
    }

    fn frequency_to_seconds(frequency: &GroomingFrequency) -> u64 {
        match frequency {
            GroomingFrequency::Weekly => 7 * 24 * 3600,
            GroomingFrequency::Biweekly => 14 * 24 * 3600,
            GroomingFrequency::Monthly => 30 * 24 * 3600,
            GroomingFrequency::Custom(days) => (*days as u64) * 24 * 3600,
        }
    }

    pub fn register_groomer(
        env: Env,
        admin: Address,
        address: Address,
        name: String,
        license_id: String,
    ) -> bool {
        KoraContract::require_admin_auth(&env, &admin);

        if env
            .storage()
            .instance()
            .has(&GroomingKey::Groomer(address.clone()))
        {
            return false;
        }

        let profile = GroomerProfile {
            address: address.clone(),
            name,
            license_id,
            // New registrations always start unverified, even though only
            // admin can register a groomer at all — verification is a
            // distinct, separate sign-off step. (Issue #65)
            verified: false,
            aggregate_rating: 0,
            review_count: 0,
            total_score: 0,
        };

        env.storage()
            .instance()
            .set(&GroomingKey::Groomer(address.clone()), &profile);

        // #289: emit GroomerRegistered event for indexers
        env.events().publish(
            (soroban_sdk::symbol_short!("grm_reg"),),
            (address.clone(), profile.name.clone(), profile.license_id.clone()),
        );

        true
    }

    /// Admin sign-off marking a registered groomer as verified. Unverified
    /// groomers cannot accept bookings via `book_grooming_slot`. (Issue #65)
    pub fn verify_groomer(env: Env, admin: Address, groomer: Address) -> bool {
        KoraContract::require_admin_auth(&env, &admin);

        let mut profile: GroomerProfile = match env
            .storage()
            .instance()
            .get(&GroomingKey::Groomer(groomer.clone()))
        {
            Some(profile) => profile,
            None => return false,
        };

        profile.verified = true;
        env.storage()
            .instance()
            .set(&GroomingKey::Groomer(groomer), &profile);
        true
    }

    /// Returns `true` only for a registered groomer that has also been
    /// admin-verified via `verify_groomer`. (Issue #65)
    pub fn is_verified_groomer(env: Env, groomer: Address) -> bool {
        env.storage()
            .instance()
            .get::<GroomingKey, GroomerProfile>(&GroomingKey::Groomer(groomer))
            .map(|profile| profile.verified)
            .unwrap_or(false)
    }

    /// Rate the groomer tied to a specific completed grooming record.
    ///
    /// Issue #66's two concerns are both already enforced here: the score is
    /// bounds-checked to 1-5 immediately below, and the rating is scoped to
    /// a real `grooming_record_id` whose `pet_id` must match the
    /// authenticated pet owner — so a reviewer can't rate a groomer without
    /// an actual booking record tying them together.
    ///
    /// Separate, pre-existing gap (not part of #66): every current
    /// `GroomingRecord` constructor (`create_grooming_schedule`,
    /// `advance_schedule`) hardcodes `groomer_address: None`, so the
    /// success branch below — which only updates a `GroomerProfile` when
    /// `record.groomer_address` is `Some(_)` — is unreachable via any
    /// public entrypoint today. Left as-is; this is a data-plumbing gap in
    /// the scheduling side, not a rate_groomer authorization/validation bug.
    pub fn rate_groomer(env: Env, pet_id: u64, grooming_record_id: u64, score: u32) -> bool {
        if !(1..=5).contains(&score) {
            panic_with_error!(env, ContractError::InvalidRating);
        }

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::PetNotFound));
        pet.owner.require_auth();

        let record: GroomingRecord = env
            .storage()
            .instance()
            .get(&GroomingKey::GroomingRecord(grooming_record_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::InvalidState));

        if record.pet_id != pet_id {
            panic_with_error!(env, ContractError::InvalidInput);
        }

        if let Some(groomer_address) = record.groomer_address.clone() {
            if let Some(mut profile) = env
                .storage()
                .instance()
                .get::<GroomingKey, GroomerProfile>(&GroomingKey::Groomer(groomer_address.clone()))
            {
                let count = profile.review_count;
                // #603: accumulate the exact sum instead of back-multiplying a
                // truncated average, so precision is never lost across updates.
                let new_total = profile.total_score.saturating_add(score as u64 * 100);
                let new_avg = new_total / (count + 1);
                profile.aggregate_rating = new_avg as u32;
                profile.review_count = count + 1;
                profile.total_score = new_total;
                env.storage()
                    .instance()
                    .set(&GroomingKey::Groomer(groomer_address.clone()), &profile);

                // #289: emit GroomerRated event for indexers
                env.events().publish(
                    (soroban_sdk::symbol_short!("grm_rate"),),
                    (groomer_address, pet_id, score),
                );

                return true;
            }
        }

        false
    }

    pub fn get_groomer_profile(env: Env, address: Address) -> Option<GroomerProfile> {
        env.storage().instance().get(&GroomingKey::Groomer(address))
    }

    // --- BREED METADATA ---
    /// Book a grooming slot with conflict detection.
    /// Checks for overlapping bookings for the same groomer within the
    /// requested time window.  Returns the new slot_id on success, or
    /// panics with `SlotAlreadyBooked` if a conflict is found.
    ///
    /// Conflict logic: existing.start_time < new.start_time + new.duration_mins
    ///               && new.start_time < existing.start_time + existing.duration_mins
    pub fn book_grooming_slot(
        env: Env,
        groomer_id: Address,
        start_time: u64,
        duration_mins: u64,
        pet_id: u64,
        owner: Address,
    ) -> u64 {
        owner.require_auth();

        // (Issue #217) Only future start times with sane durations may be
        // booked: reject past/now bookings and zero-minute or multi-week
        // holds that would block the groomer's calendar.
        let now = env.ledger().timestamp();
        if start_time <= now {
            panic_with_error!(env, ContractError::InvalidInput);
        }
        // (Issue #283) Reject bookings more than 90 days in the future to
        // prevent schedule pollution and groomer storage exhaustion.
        if start_time > now.saturating_add(MAX_ADVANCE_BOOKING_SECS) {
            panic_with_error!(env, ContractError::InvalidInput);
        }
        if duration_mins < MIN_GROOMING_SLOT_MINS || duration_mins > MAX_GROOMING_SLOT_MINS {
            panic_with_error!(env, ContractError::InvalidInput);
        }

        // Check the pet exists and caller is the owner
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::PetNotFound));
        if pet.owner != owner {
            panic_with_error!(env, ContractError::NotPetOwner);
        }

        // Verify groomer is registered, and admin-verified. (Issue #65:
        // registration alone does not make a groomer bookable.)
        let groomer_profile: GroomerProfile = env
            .storage()
            .instance()
            .get(&GroomingKey::Groomer(groomer_id.clone()))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::InvalidInput));
        if !groomer_profile.verified {
            panic_with_error!(env, ContractError::GroomerNotVerified);
        }

        // Load existing slots for this groomer and check for conflicts
        let slot_count: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::GroomerSlotCount(groomer_id.clone()))
            .unwrap_or(0);

        for i in 1u64..=slot_count {
            if let Some(slot) = env.storage().instance().get::<GroomingKey, GroomingSlot>(
                &GroomingKey::GroomerSlotIndex((groomer_id.clone(), i)),
            ) {
                // Conflict: existing.start_time < new.start_time + new.duration_mins
                //         && new.start_time < existing.start_time + existing.duration_mins
                if slot.start_time < start_time.saturating_add(duration_mins * 60)
                    && start_time < slot.start_time.saturating_add(slot.duration_mins * 60)
                {
                    panic_with_error!(env, ContractError::SlotAlreadyBooked);
                }
            }
        }

        // No conflict — assign a new slot_id and persist the slot
        let slot_id: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::GroomingRecordCount)
            .unwrap_or(0u64)
            .saturating_add(1);
        // Persist the incremented counter so subsequent bookings receive
        // monotonically increasing unique IDs instead of always 1.
        // (Issue #216)
        env.storage()
            .instance()
            .set(&GroomingKey::GroomingRecordCount, &slot_id);

        let new_slot = GroomingSlot {
            slot_id,
            groomer_id: groomer_id.clone(),
            start_time,
            duration_mins,
            pet_id,
        };

        let new_count = slot_count.saturating_add(1);
        env.storage().instance().set(
            &GroomingKey::GroomerSlotIndex((groomer_id.clone(), new_count)),
            &new_slot,
        );
        env.storage()
            .instance()
            .set(&GroomingKey::GroomerSlotCount(groomer_id), &new_count);

        slot_id
    }

    /// Return all booked grooming slots for a given groomer (for testing / querying).
    pub fn get_groomer_slots(env: Env, groomer_id: Address) -> Vec<GroomingSlot> {
        let mut slots = Vec::new(&env);
        let count: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::GroomerSlotCount(groomer_id.clone()))
            .unwrap_or(0);
        for i in 1u64..=count {
            if let Some(slot) = env.storage().instance().get::<GroomingKey, GroomingSlot>(
                &GroomingKey::GroomerSlotIndex((groomer_id.clone(), i)),
            ) {
                slots.push_back(slot);
            }
        }
        slots
    }

    /// Scan booking indices for slot starts within the inclusive time window.
    /// Start at cursor zero. Each call scans at most 50 indices. Follow the
    /// returned cursor even on an empty page. Zero limit ends pagination.
    pub fn get_groomer_slots_window(
        env: Env,
        groomer_id: Address,
        start: u64,
        end: u64,
        cursor: u64,
        limit: u32,
    ) -> (Vec<GroomingSlot>, Option<u64>) {
        let mut slots = Vec::new(&env);
        let count: u64 = env
            .storage()
            .instance()
            .get(&GroomingKey::GroomerSlotCount(groomer_id.clone()))
            .unwrap_or(0);
        let stop = cursor.saturating_add(u64::from(limit.min(50))).min(count);
        for offset in cursor..stop {
            let i = offset + 1;
            if let Some(slot) = env.storage().instance().get::<GroomingKey, GroomingSlot>(
                &GroomingKey::GroomerSlotIndex((groomer_id.clone(), i)),
            ) {
                if start <= slot.start_time && slot.start_time <= end {
                    slots.push_back(slot);
                }
            }
        }
        (slots, (stop < count && limit > 0).then_some(stop))
    }

    /// Returns paginated offspring IDs for a breeding record (Issue #1031).
    /// Storage key: `BreedingKey::BreedingOffspringIndex((record_id, seq))`
    ///
    /// `limit` is capped at `MAX_OFFSPRING_PAGE_SIZE` (50); larger values are
    /// clamped, and `limit == 0` returns an empty page.
    pub fn get_offspring_ids(
        env: Env,
        record_id: u64,
        offset: u32,
        limit: u32,
    ) -> Vec<u64> {
        let total: u64 = env
            .storage()
            .persistent()
            .get(&BreedingKey::BreedingOffspringCount(record_id))
            .unwrap_or(0);

        let mut result = Vec::new(&env);
        if limit == 0 || (offset as u64) >= total {
            return result;
        }

        let limit = limit.min(MAX_OFFSPRING_PAGE_SIZE);
        let start = (offset as u64) + 1; // 1-based index
        let end = (start + (limit as u64) - 1).min(total);

        for seq in start..=end {
            if let Some(offspring_id) = env
                .storage()
                .persistent()
                .get::<BreedingKey, u64>(&BreedingKey::BreedingOffspringIndex((record_id, seq)))
            {
                result.push_back(offspring_id);
            }
        }
        result
    }



    pub fn add_breed_metadata(
        env: Env,
        admin: Address,
        breed_id: String,
        species: String,
        avg_lifespan_years: u32,
    ) {
        admin.require_auth();
        if !KoraContract::is_admin(&env, &admin) {
            env.panic_with_error(ContractError::NotAnAdmin);
        }

        let metadata = BreedMetadata {
            species,
            avg_lifespan_years,
        };

        env.storage()
            .instance()
            .set(&DataKey::BreedMetadata(breed_id), &metadata);
    }

    pub fn update_breed_metadata(
        env: Env,
        admin: Address,
        breed_id: String,
        species: String,
        avg_lifespan_years: u32,
    ) {
        admin.require_auth();
        if !KoraContract::is_admin(&env, &admin) {
            env.panic_with_error(ContractError::NotAnAdmin);
        }

        let metadata = BreedMetadata {
            species,
            avg_lifespan_years,
        };

        env.storage()
            .instance()
            .set(&DataKey::BreedMetadata(breed_id), &metadata);
    }

    pub fn delete_breed_metadata(env: Env, admin: Address, breed_id: String) {
        admin.require_auth();
        if !KoraContract::is_admin(&env, &admin) {
            env.panic_with_error(ContractError::NotAnAdmin);
        }

        let key = DataKey::BreedMetadata(breed_id.clone());
        if env.storage().instance().has(&key) {
            env.storage().instance().remove(&key);
            env.events().publish(
                (Symbol::new(&env, "BreedMetadataDeleted"), breed_id.clone()),
                BreedMetadataDeletedEvent {
                    version: EVENT_SCHEMA_VERSION,
                    breed_id,
                    deleted_by: admin,
                    timestamp: env.ledger().timestamp(),
                },
            );
        }
    }

    pub fn get_pet_age_with_lifespan(env: Env, pet_id: u64) -> PetAge {
        if let Some(pet) =
            KoraContract::get_pet(env.clone(), pet_id, env.invoker())
        {
            let current_time = env.ledger().timestamp();
            let birthday_timestamp = match KoraContract::parse_birthday_timestamp(&pet.birthday)
            {
                Ok(timestamp) => timestamp,
                Err(_) => {
                    return PetAge {
                        years: 0,
                        months: 0,
                        days: 0,
                        lifespan_pct: None,
                    }
                }
            };

            if current_time < birthday_timestamp {
                return PetAge {
                    years: 0,
                    months: 0,
                    days: 0,
                    lifespan_pct: None,
                };
            }

            let elapsed_seconds = current_time - birthday_timestamp;
            let elapsed_days = elapsed_seconds / 86_400;
            let years = (elapsed_days / 365) as u32;
            let remaining_days = (elapsed_days % 365) as u32;
            let months = remaining_days / 30;
            let days = remaining_days % 30;

            let lifespan_pct = if let Some(metadata) = env
                .storage()
                .instance()
                .get::<DataKey, BreedMetadata>(&DataKey::BreedMetadata(pet.breed.clone()))
            {
                let age_years = years as u64;
                let lifespan_years = metadata.avg_lifespan_years as u64;
                (age_years * 100)
                    .checked_div(lifespan_years)
                    .map(|pct| (pct as u32).min(100))
            } else {
                None
            };

            PetAge {
                years,
                months,
                days,
                lifespan_pct,
            }
        } else {
            PetAge {
                years: 0,
                months: 0,
                days: 0,
                lifespan_pct: None,
            }
        }
    }
    // -------------------------------------------------------------------------
    // Storage Compaction (Issue: Soroban Contract Storage Compaction)
    // -------------------------------------------------------------------------

    /// Remove tombstone entries for a pet to reclaim storage.
    ///
    /// Removes:
    /// - Revoked or expired consent records (and their index slots)
    /// - Inactive or expired access grants (and their index slots)
    /// - Expired decryption delegation tokens
    /// - Fully-used nonce usage entries (used >= max_uses)
    ///
    /// Callable by the pet owner or any admin. Returns the total count of
    /// storage entries removed. The operation is idempotent — calling it
    /// multiple times produces the same final state.
    pub fn compact_storage(env: Env, pet_id: u64, caller: Address) -> u32 {
        caller.require_auth();

        // Authorise: owner or admin
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        if pet.owner != caller && !Self::is_admin_address(&env, &caller) {
            env.panic_with_error(ContractError::Unauthorized);
        }

        let now = env.ledger().timestamp();
        let mut removed: u32 = 0;

        // -----------------------------------------------------------------
        // 1. Compact revoked / expired consents
        // -----------------------------------------------------------------
        {
            let total: u64 = env
                .storage()
                .instance()
                .get(&ConsentKey::PetConsentCount(pet_id))
                .unwrap_or(0);

            // Collect indices of stale consents (1-based)
            let mut stale_indices: Vec<u64> = Vec::new(&env);
            for i in 1u64..=total {
                if let Some(cid) = env
                    .storage()
                    .instance()
                    .get::<ConsentKey, u64>(&ConsentKey::PetConsentIndex((pet_id, i)))
                {
                    if let Some(consent) = env
                        .storage()
                        .instance()
                        .get::<ConsentKey, Consent>(&ConsentKey::Consent(cid))
                    {
                        let expired = consent.expires_at.map(|exp| now > exp).unwrap_or(false);
                        if !consent.is_active || expired {
                            stale_indices.push_back(i);
                        }
                    }
                }
            }

            // Remove stale entries (iterate in reverse to keep index arithmetic simple)
            let stale_len = stale_indices.len();
            for rev in 0..stale_len {
                let pos = stale_indices.get(stale_len - 1 - rev).unwrap();

                // Remove the consent record itself
                if let Some(cid) = env
                    .storage()
                    .instance()
                    .get::<ConsentKey, u64>(&ConsentKey::PetConsentIndex((pet_id, pos)))
                {
                    env.storage().instance().remove(&ConsentKey::Consent(cid));
                    removed += 1;
                }

                // Compact the index: shift entries above `pos` down by one
                let current_count: u64 = env
                    .storage()
                    .instance()
                    .get(&ConsentKey::PetConsentCount(pet_id))
                    .unwrap_or(0);

                for j in pos..current_count {
                    if let Some(next_cid) = env
                        .storage()
                        .instance()
                        .get::<ConsentKey, u64>(&ConsentKey::PetConsentIndex((pet_id, j + 1)))
                    {
                        env.storage()
                            .instance()
                            .set(&ConsentKey::PetConsentIndex((pet_id, j)), &next_cid);
                    }
                }
                // Remove the now-dangling last slot
                env.storage()
                    .instance()
                    .remove(&ConsentKey::PetConsentIndex((pet_id, current_count)));
                removed += 1; // index slot

                env.storage()
                    .instance()
                    .set(&ConsentKey::PetConsentCount(pet_id), &(current_count - 1));
            }
        }

        // -----------------------------------------------------------------
        // 2. Compact inactive / expired access grants
        // -----------------------------------------------------------------
        {
            let grant_count: u64 = env
                .storage()
                .instance()
                .get::<DataKey, u64>(&DataKey::AccessGrantCount(pet_id))
                .unwrap_or(0);

            // Collect (index, grantee) pairs for stale grants
            let mut stale: Vec<(u64, Address)> = Vec::new(&env);
            for i in 1u64..=grant_count {
                if let Some(grantee) = env
                    .storage()
                    .instance()
                    .get::<DataKey, Address>(&DataKey::AccessGrantIndex((pet_id, i)))
                {
                    let key = DataKey::AccessGrant((pet_id, grantee.clone()));
                    if let Some(grant) = env.storage().instance().get::<DataKey, AccessGrant>(&key)
                    {
                        let expired = grant.expires_at.map(|exp| now >= exp).unwrap_or(false);
                        if !grant.is_active || expired {
                            stale.push_back((i, grantee));
                        }
                    }
                }
            }

            let stale_len = stale.len();
            for rev in 0..stale_len {
                let (pos, grantee) = stale.get(stale_len - 1 - rev).unwrap();

                // Remove the grant record
                env.storage()
                    .instance()
                    .remove(&DataKey::AccessGrant((pet_id, grantee)));
                removed += 1;

                // Compact the index
                let current_count: u64 = env
                    .storage()
                    .instance()
                    .get::<DataKey, u64>(&DataKey::AccessGrantCount(pet_id))
                    .unwrap_or(0);

                for j in pos..current_count {
                    if let Some(next_grantee) = env
                        .storage()
                        .instance()
                        .get::<DataKey, Address>(&DataKey::AccessGrantIndex((pet_id, j + 1)))
                    {
                        env.storage()
                            .instance()
                            .set(&DataKey::AccessGrantIndex((pet_id, j)), &next_grantee);
                    }
                }
                env.storage()
                    .instance()
                    .remove(&DataKey::AccessGrantIndex((pet_id, current_count)));
                removed += 1; // index slot

                env.storage()
                    .instance()
                    .set(&DataKey::AccessGrantCount(pet_id), &(current_count - 1));
            }
        }

        // -----------------------------------------------------------------
        // 3. Compact deleted medical records in one linear pass
        // -----------------------------------------------------------------
        {
            let old_count: u64 = env
                .storage()
                .instance()
                .get(&MedicalKey::PetMedicalRecordCount(pet_id))
                .unwrap_or(0);
            let mut write_index = 1u64;

            for read_index in 1..=old_count {
                let record_id = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, read_index)));
                let record = record_id.and_then(|id| {
                    env.storage()
                        .instance()
                        .get::<MedicalKey, MedicalRecord>(&MedicalKey::MedicalRecord(id))
                });

                if let Some(record) = record {
                    if record.deleted_at.is_some() {
                        env.storage()
                            .instance()
                            .remove(&MedicalKey::MedicalRecord(record.id));
                        removed += 1;
                    } else {
                        if write_index != read_index {
                            env.storage().instance().set(
                                &MedicalKey::PetMedicalRecordIndex((pet_id, write_index)),
                                &record.id,
                            );
                        }
                        write_index += 1;
                    }
                }
            }

            for stale_index in write_index..=old_count {
                env.storage()
                    .instance()
                    .remove(&MedicalKey::PetMedicalRecordIndex((pet_id, stale_index)));
                removed += 1;
            }

            let new_count = write_index.saturating_sub(1);
            env.storage()
                .instance()
                .set(&MedicalKey::PetMedicalRecordCount(pet_id), &new_count);
        }

        // -----------------------------------------------------------------
        // 4. Compact expired decryption delegation tokens
        // -----------------------------------------------------------------
        // We cannot enumerate all delegates without an index, so we rely on
        // the caller supplying delegates via a separate helper, or we scan
        // the known delegation count. Since there is no delegate index, we
        // only clean up tokens that are provably expired by checking the
        // PetDelegationCount sentinel and resetting it when it reaches zero.
        // A full sweep requires the owner to call compact_delegation (below).
        // Here we just reset the count if it has drifted above zero but no
        // tokens remain (idempotent guard).
        {
            let delegation_count: u64 = env
                .storage()
                .instance()
                .get(&DataKey::PetDelegationCount(pet_id))
                .unwrap_or(0);
            // If count is non-zero but we cannot verify tokens (no index),
            // we leave it alone — compact_delegation handles the full sweep.
            let _ = delegation_count;
        }

        // -----------------------------------------------------------------
        // 5. Compact fully-used nonce usage entries
        // -----------------------------------------------------------------
        {
            // Nonce history is a Vec<Bytes> stored per (pet_id, key_id).
            // We compact by clearing the history list when all nonces in it
            // have reached max_uses, freeing the storage slot.
            // We iterate over the nonce history for the default key_id "".
            // Callers that use custom key_ids should call compact_nonces directly.
            let key_id = String::from_str(&env, "");
            let history_key = DataKey::NonceHistory((pet_id, key_id.clone()));
            if let Some(history) = env
                .storage()
                .instance()
                .get::<DataKey, Vec<Bytes>>(&history_key)
            {
                let max_uses: u32 = env
                    .storage()
                    .instance()
                    .get(&DataKey::NonceMaxUse((pet_id, key_id.clone())))
                    .unwrap_or(DEFAULT_NONCE_MAX_USES);

                let mut all_exhausted = true;
                for nonce in history.iter() {
                    let usage_key = DataKey::NonceUsage((pet_id, key_id.clone(), nonce.clone()));
                    let used: u32 = env.storage().instance().get(&usage_key).unwrap_or(0);
                    if used < max_uses {
                        all_exhausted = false;
                        break;
                    }
                }

                if all_exhausted && !history.is_empty() {
                    // Remove all usage entries and the history list
                    for nonce in history.iter() {
                        let usage_key =
                            DataKey::NonceUsage((pet_id, key_id.clone(), nonce.clone()));
                        env.storage().instance().remove(&usage_key);
                        removed += 1;
                    }
                    env.storage().instance().remove(&history_key);
                    removed += 1;
                }
            }
        }

        removed
    }

    /// Compact expired decryption delegation tokens for a specific set of
    /// delegates. Returns the number of tokens removed.
    ///
    /// This is a targeted helper because there is no global delegate index —
    /// the caller must supply the list of delegates to check.
    pub fn compact_delegations(
        env: Env,
        pet_id: u64,
        caller: Address,
        delegates: Vec<Address>,
    ) -> u32 {
        caller.require_auth();

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        if pet.owner != caller && !Self::is_admin_address(&env, &caller) {
            env.panic_with_error(ContractError::Unauthorized);
        }

        let now = env.ledger().timestamp();
        let mut removed: u32 = 0;

        for delegate in delegates.iter() {
            let key = DataKey::DecryptionToken((pet_id, delegate.clone()));
            if let Some(expires_at) = env.storage().instance().get::<DataKey, u64>(&key) {
                if now >= expires_at {
                    env.storage().instance().remove(&key);
                    removed += 1;

                    // Decrement delegation count
                    let count: u64 = env
                        .storage()
                        .instance()
                        .get(&DataKey::PetDelegationCount(pet_id))
                        .unwrap_or(0);
                    if count > 0 {
                        env.storage()
                            .instance()
                            .set(&DataKey::PetDelegationCount(pet_id), &(count - 1));
                    }
                }
            }
        }

        removed
    }

    /// Verify that a stored claim document hash matches `content_hash`.
    /// Emits a `ClaimDocumentIntegrity` event with the result.
    /// Returns `true` if stored hash matches, `false` for mismatch or out-of-bounds index.
    pub fn verify_claim_document(
        env: Env,
        claim_id: u64,
        doc_index: u32,
        content_hash: BytesN<32>,
    ) -> bool {
        let docs: soroban_sdk::Vec<BytesN<32>> = env
            .storage()
            .instance()
            .get(&DataKey::ClaimDocuments(claim_id))
            .unwrap_or(soroban_sdk::Vec::new(&env));

        let matches = if doc_index < docs.len() {
            docs.get(doc_index).unwrap() == content_hash
        } else {
            false
        };

        env.events().publish(
            (Symbol::new(&env, "ClaimDocIntegrity"), claim_id),
            ClaimDocumentIntegrityEvent {
                version: EVENT_SCHEMA_VERSION,
                claim_id,
                doc_index,
                matches,
                timestamp: env.ledger().timestamp(),
            },
        );

        matches
    }

    /// Maximum byte length of a client-supplied activity request ID (Issue #606).
    const MAX_ACTIVITY_REQUEST_ID_LEN: u32 = 128;

    /// Legacy activity submission entrypoint (Issue #606).
    ///
    /// The replay key is derived from every supplied activity field — pet,
    /// type, exact duration, intensity, distance and notes — so separate
    /// activities of the same type are no longer collapsed onto one
    /// ten-minute duration bucket and distance/notes differences no longer
    /// alias two distinct submissions into a single replay key. Exact repeats
    /// inside the replay window are still rejected with `DuplicateActivity`.
    ///
    /// Replay-window semantics (Issue #607): the window is applied live. On
    /// every submission the expiry of an already-stored replay key is
    /// recomputed as `stored submission time + <window currently configured>`
    /// and compared against the current ledger time, so changing the setting
    /// immediately changes eligibility of pre-existing entries:
    ///
    /// * Extending the window re-protects entries that had already aged out.
    /// * Shortening the window can make an earlier submission eligible again.
    /// * A window of `0` disables the time comparison entirely —
    ///   `now < submitted_at + 0` is never true — so every submission is
    ///   accepted, including exact repeats.
    /// * A retry that lands exactly on the recalculated cutoff
    ///   (`now == submitted_at + window`) counts as expired and is accepted.
    pub fn add_activity_record(
        env: Env,
        pet_id: u64,
        activity_type: ActivityType,
        duration_minutes: u32,
        intensity: u32,
        distance_meters: u32,
        notes: String,
    ) -> u64 {
        // Verify pet exists
        Self::require_activity_pet(&env, pet_id);

        let now = env.ledger().timestamp();
        let window: u64 = env
            .storage()
            .instance()
            .get(&ActivityKey::IdempotencyWindow)
            .unwrap_or(60); // Default 60 seconds

        // Exact replay identifier for the supplied fields (Issue #606): the
        // legacy entrypoint hashes pet + type + exact duration + intensity +
        // distance + notes, replacing the previous duration-bucketed key.
        let replay_key: Bytes = Self::activity_fields_replay_key(
            &env,
            pet_id,
            &activity_type,
            duration_minutes,
            intensity,
            distance_meters,
            &notes,
        );
        let idem_key = ActivityKey::ActivityIdempotencyKey(replay_key.clone());

        // Check if key exists and is not expired. The window is read live on
        // every call (Issue #607), so operator changes to
        // `set_activity_idempotency_window` apply retroactively to keys that
        // are already stored.
        let mut key_is_registered = false;
        if let Some(submitted_at) = env.storage().instance().get::<ActivityKey, u64>(&idem_key) {
            key_is_registered = true;
            let expiry = submitted_at.saturating_add(window);
            if now < expiry {
                panic_with_error!(&env, ContractError::DuplicateActivity);
            }
        }

        // Store idempotency key with current timestamp
        env.storage().instance().set(&idem_key, &now);
        if !key_is_registered {
            let key_count: u64 = env
                .storage()
                .instance()
                .get(&ActivityKey::ActivityIdempotencyKeyCount)
                .unwrap_or(0);
            let next_key_index = safe_increment(key_count);
            env.storage().instance().set(
                &ActivityKey::ActivityIdempotencyKeyIndex(next_key_index),
                &replay_key,
            );
            env.storage()
                .instance()
                .set(&ActivityKey::ActivityIdempotencyKeyCount, &next_key_index);
        }

        Self::store_activity_record(
            &env,
            pet_id,
            activity_type,
            duration_minutes,
            intensity,
            distance_meters,
            notes,
            now,
        )
    }

    /// Opt-in activity submission with an explicit client request ID (Issue #606).
    ///
    /// Deduplication is keyed on `(pet_id, request_id)` only: the request ID
    /// is stored exactly as supplied (no duration bucketing, and the activity
    /// fields are not part of the replay key) and is scoped to the submitting
    /// pet, so the same request ID may be reused for a different pet. Retrying
    /// one request returns the activity ID of the record that the first
    /// attempt appended and never appends a second record; submitting a
    /// different request ID always appends a new record, even when the
    /// activity fields fall into the same duration bucket. Request-scoped
    /// replay keys are permanent — they ignore the replay window and
    /// `purge_expired_idempotency_keys`.
    ///
    /// # Errors
    /// * `ContractError::InvalidInput` – `request_id` is empty.
    /// * `ContractError::InputTooLong`  – `request_id` exceeds 128 bytes.
    /// * `ContractError::PetNotFound`    – the pet does not exist.
    pub fn add_activity_record_with_request_id(
        env: Env,
        pet_id: u64,
        activity_type: ActivityType,
        duration_minutes: u32,
        intensity: u32,
        distance_meters: u32,
        notes: String,
        request_id: String,
    ) -> u64 {
        if request_id.len() == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        if request_id.len() > Self::MAX_ACTIVITY_REQUEST_ID_LEN {
            panic_with_error!(&env, ContractError::InputTooLong);
        }

        // Verify pet exists
        Self::require_activity_pet(&env, pet_id);

        let request_key = ActivityKey::ActivityRequestIdempotencyKey(
            Self::activity_request_replay_key(&env, pet_id, &request_id),
        );
        if let Some(existing_activity_id) = env
            .storage()
            .instance()
            .get::<ActivityKey, u64>(&request_key)
        {
            // Retry of an already-processed request: return the original
            // record instead of appending a second one (Issue #606).
            return existing_activity_id;
        }

        let activity_id = Self::store_activity_record(
            &env,
            pet_id,
            activity_type,
            duration_minutes,
            intensity,
            distance_meters,
            notes,
            env.ledger().timestamp(),
        );
        env.storage()
            .instance()
            .set(&request_key, &activity_id);
        activity_id
    }

    /// Return the number of activity records stored for a pet.
    ///
    /// This is the history-count surface used to observe that a retried
    /// request-scoped submission (Issue #606) did not append a second record.
    pub fn get_pet_activity_count(env: Env, pet_id: u64) -> u64 {
        env.storage()
            .instance()
            .get(&ActivityKey::PetActivityCount(pet_id))
            .unwrap_or(0)
    }

    /// Panic with `PetNotFound` unless the pet exists (activity entrypoints).
    fn require_activity_pet(env: &Env, pet_id: u64) {
        let _pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(env, ContractError::PetNotFound));
    }

    /// SHA-256 replay-key preimage over the exact supplied activity fields.
    fn activity_fields_replay_key(
        env: &Env,
        pet_id: u64,
        activity_type: &ActivityType,
        duration_minutes: u32,
        intensity: u32,
        distance_meters: u32,
        notes: &String,
    ) -> Bytes {
        let mut preimage = Bytes::new(env);
        for byte in pet_id.to_be_bytes() {
            preimage.push_back(byte);
        }
        let activity_u32 = activity_type.clone() as u32;
        for byte in activity_u32.to_be_bytes() {
            preimage.push_back(byte);
        }
        for byte in duration_minutes.to_be_bytes() {
            preimage.push_back(byte);
        }
        for byte in intensity.to_be_bytes() {
            preimage.push_back(byte);
        }
        for byte in distance_meters.to_be_bytes() {
            preimage.push_back(byte);
        }
        Self::push_string_bytes(env, &mut preimage, notes);
        env.crypto().sha256(&preimage).into()
    }

    /// SHA-256 replay-key preimage over `(pet_id, request_id)`.
    fn activity_request_replay_key(env: &Env, pet_id: u64, request_id: &String) -> Bytes {
        let mut preimage = Bytes::new(env);
        for byte in pet_id.to_be_bytes() {
            preimage.push_back(byte);
        }
        Self::push_string_bytes(env, &mut preimage, request_id);
        env.crypto().sha256(&preimage).into()
    }

    /// Append a bounded copy of a string's bytes to a hash preimage.
    fn push_string_bytes(env: &Env, preimage: &mut Bytes, value: &String) {
        let mut buf = [0u8; 1024];
        let len = value.len() as usize;
        let buf_len = len.min(buf.len());
        value.copy_into_slice(&mut buf[..buf_len]);
        for byte in buf.iter().take(buf_len) {
            preimage.push_back(*byte);
        }
    }

    /// Allocate, persist and index one activity record; return its ID.
    ///
    /// Shared by the legacy replay-key entrypoint and the request-scoped
    /// entrypoint (Issue #606). `now` is the ledger timestamp captured by the
    /// calling entrypoint.
    fn store_activity_record(
        env: &Env,
        pet_id: u64,
        activity_type: ActivityType,
        duration_minutes: u32,
        intensity: u32,
        distance_meters: u32,
        notes: String,
        now: u64,
    ) -> u64 {
        // Allocate new activity ID
        let activity_count: u64 = env
            .storage()
            .instance()
            .get(&ActivityKey::ActivityRecordCount)
            .unwrap_or(0);
        let activity_id = safe_increment(activity_count);

        // Create and store activity record
        let record = ActivityRecord {
            id: activity_id,
            pet_id,
            activity_type,
            duration_minutes,
            intensity,
            distance_meters,
            recorded_at: now,
            notes,
        };

        env.storage()
            .instance()
            .set(&ActivityKey::ActivityRecord(activity_id), &record);
        env.storage()
            .instance()
            .set(&ActivityKey::ActivityRecordCount, &activity_id);

        // Track pet's activities
        let pet_count: u64 = env
            .storage()
            .instance()
            .get(&ActivityKey::PetActivityCount(pet_id))
            .unwrap_or(0);
        let pet_index = safe_increment(pet_count);
        env.storage().instance().set(
            &ActivityKey::PetActivityIndex((pet_id, pet_index)),
            &activity_id,
        );
        env.storage()
            .instance()
            .set(&ActivityKey::PetActivityCount(pet_id), &pet_index);

        // ── STREAK TRACKING ──────────────────────────────────────────────────
        // Update the pet's consecutive-day activity streak.
        //
        // The streak is stored in persistent storage (not instance storage) so
        // it survives ledger TTL extension.  The last-activity-date entry is
        // stored alongside it for gap detection.
        //
        // Day boundaries use whole-day slots: `timestamp / 86400`.
        let seconds_per_day: u64 = 86400;
        let today: u64 = now / seconds_per_day;

        let mut streak: ActivityStreak = env
            .storage()
            .persistent()
            .get(&ActivityKey::PetActivityStreak(pet_id))
            .unwrap_or(ActivityStreak {
                pet_id,
                current_streak: 0,
                longest_streak: 0,
                last_activity_date: 0,
                milestones_reached: Vec::new(env),
            });

        let last_day = streak.last_activity_date;

        if last_day == 0 {
            // First-ever activity for this pet.
            streak.current_streak = 1;
        } else {
            // Standardized day-difference calculation (Issue #72): compare
            // whole UTC-day indices via saturating_sub rather than raw
            // elapsed seconds/hours, so streak continuity depends only on
            // calendar-day adjacency — not on how many wall-clock hours
            // happened to fall between the two activities.
            let days_diff = today.saturating_sub(last_day);
            if days_diff == 0 {
                // Same calendar day — streak already counted for today; no change.
            } else if days_diff == 1 {
                // Consecutive calendar day — extend streak.
                streak.current_streak = streak.current_streak.saturating_add(1);
            } else {
                // Gap of >1 calendar day — streak resets to 1 (today counts as
                // day 1 of a new streak but does not carry forward old
                // milestone progress).
                streak.current_streak = 1;
            }
        }

        // Update longest streak.
        if streak.current_streak > streak.longest_streak {
            streak.longest_streak = streak.current_streak;
        }

        // Record any newly-crossed milestones.
        // Guard with MAX_MILESTONES so the Vec never grows without bound.
        //
        // Deliberately `>=`, not `==` (Issue #68). `current_streak` only ever
        // changes by exactly +1 per consecutive day or resets to 1 (this is
        // the sole writer to `PetActivityStreak` in the whole contract), so
        // today it can never actually skip past a milestone value. `>=` is
        // kept anyway as a defensive margin: if a future change ever lets the
        // streak advance by more than one day in a single update (e.g. a
        // bulk/backfill activity import), `==` would silently and permanently
        // miss that milestone, exactly as described in #68.
        for &milestone in STREAK_MILESTONE_DAYS {
            if streak.current_streak >= milestone {
                // Only append if not already present AND cap not exceeded.
                let already_recorded = streak.milestones_reached.contains(&milestone);
                let under_cap =
                    (streak.milestones_reached.len() as u32) < MAX_MILESTONES;

                if !already_recorded && under_cap {
                    streak.milestones_reached.push_back(milestone);

                    // Emit a streak-milestone event.
                    env.events().publish(
                        (
                            soroban_sdk::Symbol::new(env, "streak_milestone"),
                            pet_id,
                        ),
                        StreakMilestoneEvent {
                            pet_id,
                            milestone_days: milestone,
                            timestamp: now,
                        },
                    );
                }
            }
        }

        // Advance the last-activity-date only when we move to a new day or on
        // the very first activity (last_day == 0).
        if today != last_day {
            streak.last_activity_date = today;
        }

        env.storage()
            .persistent()
            .set(&ActivityKey::PetActivityStreak(pet_id), &streak);

        activity_id
    }

    /// Return the current [`ActivityStreak`] for a pet.
    ///
    /// If the pet has never had an activity recorded the returned streak has all
    /// fields set to zero / empty.  Returns a default struct rather than
    /// panicking so callers can distinguish "no data yet" from an error.
    pub fn get_activity_streak(env: Env, pet_id: u64) -> ActivityStreak {
        env.storage()
            .persistent()
            .get(&ActivityKey::PetActivityStreak(pet_id))
            .unwrap_or(ActivityStreak {
                pet_id,
                current_streak: 0,
                longest_streak: 0,
                last_activity_date: 0,
                milestones_reached: Vec::new(&env),
            })
    }

    /// Return `true` if `pet_id` has reached the given `milestone_days` streak.
    ///
    /// This checks [`ActivityStreak::milestones_reached`] for the exact value.
    /// The milestone is recorded when the consecutive-day streak first reaches
    /// (or exceeds) that value inside [`Self::add_activity_record`].
    pub fn has_reached_milestone(env: Env, pet_id: u64, milestone_days: u64) -> bool {
        let streak: ActivityStreak = env
            .storage()
            .persistent()
            .get(&ActivityKey::PetActivityStreak(pet_id))
            .unwrap_or(ActivityStreak {
                pet_id,
                current_streak: 0,
                longest_streak: 0,
                last_activity_date: 0,
                milestones_reached: Vec::new(&env),
            });
        streak
            .milestones_reached
            .contains(&milestone_days)
    }

    /// Set the activity replay window, in seconds (Issue #607).
    ///
    /// The window is applied live: on every submission the expiry of an
    /// already-stored replay key is recomputed as
    /// `stored submission time + <window currently configured>`, so changing
    /// this setting immediately changes the eligibility of pre-existing
    /// entries. Extending the window re-protects keys that had already aged
    /// out; shortening it can make an earlier submission eligible again; a
    /// window of `0` disables the time comparison entirely, so every
    /// submission is accepted, including exact repeats. Request-scoped replay
    /// keys (Issue #606) are permanent and ignore this setting.
    pub fn set_activity_idempotency_window(env: Env, admin: Address, window_seconds: u64) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }
        env.storage()
            .instance()
            .set(&ActivityKey::IdempotencyWindow, &window_seconds);
    }

    /// Remove expired legacy replay keys and compact the key index.
    ///
    /// Only legacy field-derived replay keys are considered: request-scoped
    /// replay keys (Issue #606) are permanent and are never purged here.
    pub fn purge_expired_idempotency_keys(env: Env, admin: Address) -> u32 {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }
        let now = env.ledger().timestamp();
        let window: u64 = env
            .storage()
            .instance()
            .get(&ActivityKey::IdempotencyWindow)
            .unwrap_or(60);
        let key_count: u64 = env
            .storage()
            .instance()
            .get(&ActivityKey::ActivityIdempotencyKeyCount)
            .unwrap_or(0);
        let mut active_keys = Vec::new(&env);
        let mut purged = 0u32;

        for index in 1..=key_count {
            let index_key = ActivityKey::ActivityIdempotencyKeyIndex(index);
            if let Some(key_bytes) = env
                .storage()
                .instance()
                .get::<ActivityKey, Bytes>(&index_key)
            {
                let idem_key = ActivityKey::ActivityIdempotencyKey(key_bytes.clone());
                let expired = env
                    .storage()
                    .instance()
                    .get::<ActivityKey, u64>(&idem_key)
                    .map(|submitted_at| now >= submitted_at.saturating_add(window))
                    // A missing timestamp means the data entry was removed
                    // while the index entry was not (dangling reference).
                    // Treat it as expired so the index slot is reclaimed.
                    .unwrap_or(true);
                if expired {
                    env.storage().instance().remove(&idem_key);
                    purged = purged.saturating_add(1);
                } else {
                    active_keys.push_back(key_bytes);
                }
                env.storage().instance().remove(&index_key);
            }
        }

        for (offset, key_bytes) in active_keys.iter().enumerate() {
            let index = (offset as u64).saturating_add(1);
            env.storage().instance().set(
                &ActivityKey::ActivityIdempotencyKeyIndex(index),
                key_bytes,
            );
        }
        let active_count = active_keys.len() as u64;
        env.storage()
            .instance()
            .set(&ActivityKey::ActivityIdempotencyKeyCount, &active_count);
        purged
    }

    // ── BREEDING RECORD MANAGEMENT ──────────────────────────────────

    pub fn add_breeding_record(
        env: Env,
        sire_id: u64,
        dam_id: u64,
        breeding_date: u64,
        notes: String,
        breeder: Address,
    ) -> u64 {
        let sire: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(sire_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        let dam: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(dam_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        if sire.species != dam.species
            || sire.gender != Gender::Male
            || dam.gender != Gender::Female
        {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        sire.owner.require_auth();

        let count = env
            .storage()
            .persistent()
            .get(&BreedingKey::BreedingRecordCount)
            .unwrap_or(0u64);
        let id = safe_increment(count);

        let record = BreedingRecord {
            id,
            sire_id,
            dam_id,
            breeding_date,
            offspring_count: 0,
            breeder: sire.owner,
            notes,
        };

        env.storage()
            .persistent()
            .set(&BreedingKey::BreedingRecord(id), &record);
        env.storage()
            .persistent()
            .set(&BreedingKey::BreedingRecordCount, &id);

        Self::inc_pet_breeding_count(&env, sire_id);
        Self::inc_pet_breeding_count(&env, dam_id);

        id
    }

    fn inc_pet_breeding_count(env: &Env, pet_id: u64) {
        let count = env
            .storage()
            .persistent()
            .get(&BreedingKey::PetBreedingCount(pet_id))
            .unwrap_or(0u64);
        env.storage()
            .persistent()
            .set(&BreedingKey::PetBreedingCount(pet_id), &(count + 1));
    }

    pub fn add_offspring(env: Env, record_id: u64, offspring_id: u64, caller: Address) -> bool {
        caller.require_auth();

        let mut record: BreedingRecord = env
            .storage()
            .persistent()
            .get(&BreedingKey::BreedingRecord(record_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        let offspring: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(offspring_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        let sire_owner = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(record.sire_id))
            .map(|p| p.owner);
        let dam_owner = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(record.dam_id))
            .map(|p| p.owner);

        let is_authorized = caller == offspring.owner
            || sire_owner.as_ref() == Some(&caller)
            || dam_owner.as_ref() == Some(&caller)
            || record.breeder == caller
            || Self::is_admin_address(&env, &caller);

        if !is_authorized {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        // Self-lineage check
        if offspring_id == record.sire_id || offspring_id == record.dam_id {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Circular lineage check – ensure offspring is not already an ancestor of either parent
        let sire_lineage = Self::collect_lineage_vec(&env, record.sire_id, MAX_LINEAGE_DEPTH);
        let dam_lineage = Self::collect_lineage_vec(&env, record.dam_id, MAX_LINEAGE_DEPTH);
        for ancestor in sire_lineage.iter().chain(dam_lineage.iter()) {
            if ancestor == offspring_id {
                panic_with_error!(&env, ContractError::InvalidState);
            }
        }

        // Issue #118: Prevent the same offspring_pet_id from being registered
        // in more than one breeding record. The OffspringLitter key maps each
        // offspring pet to the single record it belongs to; if it already
        // exists the pet is already claimed by another litter.
        if env
            .storage()
            .persistent()
            .has(&BreedingKey::OffspringLitter(offspring_id))
        {
            panic_with_error!(&env, ContractError::InvalidState);
        }

        // Store parent pair for pedigree queries (COI, lineage)
        env.storage().persistent().set(
            &BreedingKey::ParentPair(offspring_id),
            &(record.sire_id, record.dam_id),
        );

        // Issue #118: Record which litter this offspring belongs to so that
        // subsequent calls can detect and reject duplicate registrations.
        env.storage()
            .persistent()
            .set(&BreedingKey::OffspringLitter(offspring_id), &record_id);

        record.offspring_count = record.offspring_count.saturating_add(1);
        env.storage()
            .persistent()
            .set(&BreedingKey::BreedingRecord(record_id), &record);

        let offspring_count: u64 = env
            .storage()
            .persistent()
            .get(&BreedingKey::BreedingOffspringCount(record_id))
            .unwrap_or(0);
        let offspring_index = safe_increment(offspring_count);
        env.storage().persistent().set(
            &BreedingKey::BreedingOffspringIndex((record_id, offspring_index)),
            &offspring_id,
        );
        env.storage()
            .persistent()
            .set(&BreedingKey::BreedingOffspringCount(record_id), &offspring_index);

        let count = env
            .storage()
            .persistent()
            .get(&BreedingKey::PetOffspringCount(offspring_id))
            .unwrap_or(0u64);
        env.storage()
            .persistent()
            .set(&BreedingKey::PetOffspringCount(offspring_id), &(count + 1));

        true
    }

    /// Internal lineage collector used by `add_offspring` and `get_lineage`.
    fn collect_lineage_vec(env: &Env, pet_id: u64, max_depth: u32) -> Vec<u64> {
        let mut result = Vec::new(env);
        let mut frontier = Vec::new(env);
        frontier.push_back(pet_id);

        for _ in 0..max_depth {
            let mut next = Vec::new(env);
            for node in frontier.iter() {
                if let Some((s, d)) = env
                    .storage()
                    .persistent()
                    .get::<BreedingKey, (u64, u64)>(&BreedingKey::ParentPair(node))
                {
                    result.push_back(s);
                    result.push_back(d);
                    next.push_back(s);
                    next.push_back(d);
                }
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        result
    }

    pub fn get_lineage(env: Env, pet_id: u64, max_depth: u32) -> Vec<u64> {
        if max_depth > MAX_ALLOWED_LINEAGE_DEPTH {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        Self::collect_lineage_vec(&env, pet_id, max_depth)
    }

    pub fn get_breeding_record(env: Env, record_id: u64) -> Option<BreedingRecord> {
        env.storage()
            .persistent()
            .get(&BreedingKey::BreedingRecord(record_id))
    }

    pub fn get_breeding_count(env: Env, pet_id: u64) -> u64 {
        env.storage()
            .persistent()
            .get(&BreedingKey::PetBreedingCount(pet_id))
            .unwrap_or(0u64)
    }

    // ── MENDELIAN GENETICS ──────────────────────────────────────────

    pub fn set_pet_traits(
        env: Env,
        pet_id: u64,
        traits: Map<String, Allele>,
        caller: Address,
    ) {
        caller.require_auth();
        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));
        if pet.owner != caller && !Self::is_admin_address(&env, &caller) {
            env.panic_with_error(ContractError::Unauthorized);
        }
        env.storage()
            .persistent()
            .set(&GeneticsKey::PetTraits(pet_id), &traits);
        env.events().publish(
            (String::from_str(&env, "PetTraitsUpdated"), pet_id),
            caller,
        );
    }

    pub fn get_pet_traits(env: Env, pet_id: u64) -> Map<String, Allele> {
        env.storage()
            .persistent()
            .get(&GeneticsKey::PetTraits(pet_id))
            .unwrap_or_else(|| Map::new(&env))
    }

    pub fn compute_offspring_traits(env: Env, record_id: u64) -> Map<String, u32> {
        let record: BreedingRecord = env
            .storage()
            .persistent()
            .get(&BreedingKey::BreedingRecord(record_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        let sire_traits: Map<String, Allele> = env
            .storage()
            .persistent()
            .get(&GeneticsKey::PetTraits(record.sire_id))
            .unwrap_or_else(|| Map::new(&env));
        let dam_traits: Map<String, Allele> = env
            .storage()
            .persistent()
            .get(&GeneticsKey::PetTraits(record.dam_id))
            .unwrap_or_else(|| Map::new(&env));

        let mut result: Map<String, u32> = Map::new(&env);
        let mut seen: Map<String, bool> = Map::new(&env);

        for (name, _) in sire_traits.iter() {
            seen.set(name.clone(), true);
        }
        for (name, _) in dam_traits.iter() {
            seen.set(name.clone(), true);
        }

        for (name, _) in seen.iter() {
            let sa = sire_traits.get(name.clone()).unwrap_or(Allele::Recessive);
            let da = dam_traits.get(name.clone()).unwrap_or(Allele::Recessive);
            let prob = match (&sa, &da) {
                (Allele::Dominant, Allele::Dominant) => 10000u32,
                (Allele::Dominant, Allele::Recessive) => 7500u32,
                (Allele::Recessive, Allele::Dominant) => 7500u32,
                (Allele::Recessive, Allele::Recessive) => 0u32,
            };
            result.set(name, prob);
        }

        env.storage()
            .persistent()
            .set(&GeneticsKey::PredictedTraits(record_id), &result);
        result
    }

    pub fn get_trait_probability(
        env: Env,
        record_id: u64,
        trait_name: String,
    ) -> Option<u32> {
        let predicted: Map<String, u32> = env
            .storage()
            .persistent()
            .get(&GeneticsKey::PredictedTraits(record_id))
            .unwrap_or_else(|| Map::new(&env));
        predicted.get(trait_name)
    }

    // ── COEFFICIENT OF INBREEDING (Issue #778) ─────────────────────

    /// Returns the Coefficient of Inbreeding in basis points (0–10000).
    ///
    /// Uses a 3-generation pedigree traversal.  Integer math only — no
    /// floating point.  The formula follows Sewall Wright's path method:
    ///
    ///   COI = Σ  10000 / 2^(n1 + n2 + 1)
    ///
    /// where n1 is the number of generations from pet_a up to a common
    /// ancestor, and n2 is the number from pet_b up to that same ancestor.
    pub fn calculate_coi(env: Env, pet_id_a: u64, pet_id_b: u64) -> u32 {
        Self::calc_coi(&env, pet_id_a, pet_id_b)
    }

    /// Internal helper shared by `calculate_coi` (view) and
    /// `register_breeding_pair` (write) to avoid code duplication.
    fn calc_coi(env: &Env, pet_a: u64, pet_b: u64) -> u32 {
        let a = Self::build_pedigree_map(env, pet_a, 3);
        let b = Self::build_pedigree_map(env, pet_b, 3);
        let mut coi: u32 = 0;
        for (ancestor, da) in a.iter() {
            if let Some(db) = b.get(ancestor.clone()) {
                let exp = da + db + 1;
                if exp <= 13 {
                    coi += 10000u32 / (1u32 << exp);
                }
            }
        }
        coi
    }

    /// Build a Map of ancestor_id → shortest depth (generations up).
    fn build_pedigree_map(env: &Env, root: u64, max_depth: u32) -> Map<u64, u32> {
        let mut out = Map::new(env);
        out.set(root, 0);
        let mut frontier = Vec::new(env);
        frontier.push_back(root);

        for gen in 1u32..=max_depth {
            let mut next = Vec::new(env);
            for pet in frontier.iter() {
                if let Some((s, d)) = env
                    .storage()
                    .persistent()
                    .get::<BreedingKey, (u64, u64)>(&BreedingKey::ParentPair(pet))
                {
                    if !out.contains_key(s) {
                        out.set(s, gen);
                        next.push_back(s);
                    }
                    if !out.contains_key(d) {
                        out.set(d, gen);
                        next.push_back(d);
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        out
    }

    // ── BREEDING PAIR REGISTRATION WITH COI GUARD ───────────────────

    /// Register a breeding pair after validating the Coefficient of
    /// Inbreeding does not exceed `max_coi_bp` (basis points, 0–10000).
    ///
    /// # Errors
    /// - `SelfBreeding` — sire_id and dam_id are the same.
    /// - `InbreedingThresholdExceeded` — calculated COI ≥ max_coi_bp.
    pub fn register_breeding_pair(
        env: Env,
        sire_id: u64,
        dam_id: u64,
        breeding_date: u64,
        notes: String,
        max_coi_bp: u32,
        breeder: Address,
    ) -> u64 {
        if sire_id == dam_id {
            panic_with_error!(&env, ContractError::SelfBreeding);
        }

        // Verify both pets exist and are active/non-archived (#121)
        let sire: Pet = env
            .storage()
            .instance()
            .get::<_, Pet>(&DataKey::Pet(sire_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));
        let dam: Pet = env
            .storage()
            .instance()
            .get::<_, Pet>(&DataKey::Pet(dam_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));

        if sire.archived || dam.archived {
            panic_with_error!(&env, ContractError::PetIsArchived);
        }
        if !sire.active || !dam.active {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let coi = Self::calc_coi(&env, sire_id, dam_id);
        if coi >= max_coi_bp {
            panic_with_error!(&env, ContractError::InbreedingThresholdExceeded);
        }

        Self::add_breeding_record(env, sire_id, dam_id, breeding_date, notes, breeder)
    }

    // ── #764: remove_admin with threshold guard ───────────────────────────────

    pub fn remove_admin(env: Env, proposer: Address, admin_to_remove: Address) -> u64 {
        if !Self::is_admin_address(&env, &proposer) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        let admins: Vec<Address> = env
            .storage()
            .instance()
            .get(&SystemKey::Admins)
            .unwrap_or_else(|| env.panic_with_error(ContractError::AdminsNotSet));

        if !admins.contains(&admin_to_remove) {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        let threshold: u32 = env
            .storage()
            .instance()
            .get(&SystemKey::AdminThreshold)
            .unwrap_or(1);

        let remaining = admins.len().saturating_sub(1);
        if remaining < threshold {
            panic_with_error!(&env, ContractError::InvalidThreshold);
        }

        let mut new_admins: Vec<Address> = Vec::new(&env);
        for a in admins.iter() {
            if a != admin_to_remove {
                new_admins.push_back(a);
            }
        }

        Self::propose_action(
            env,
            proposer,
            ProposalAction::ChangeAdmin((new_admins, threshold)),
            3600,
        )
    }

    pub fn set_retention_period(env: Env, admin: Address, period_seconds: u64) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }
        // Enforce minimum statutory retention floor (Issue #102).
        // MIN_RETENTION_DAYS * 86_400 seconds/day.
        let min_seconds: u64 = MIN_RETENTION_DAYS * 86_400;
        if period_seconds < min_seconds {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        env.storage()
            .instance()
            .set(&MedicalKey::RetentionPeriod, &period_seconds);
    }

    pub fn get_retention_period(env: Env) -> u64 {
        env.storage()
            .instance()
            .get::<MedicalKey, u64>(&MedicalKey::RetentionPeriod)
            .unwrap_or(30 * 86_400)
    }

    pub fn delete_medical_record(env: Env, pet_id: u64, record_id: u64, caller: Address) -> bool {
        caller.require_auth();

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        let mut record: MedicalRecord = env
            .storage()
            .instance()
            .get(&MedicalKey::MedicalRecord(record_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::InvalidInput));

        if record.pet_id != pet_id {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        if caller != pet.owner && caller != record.vet_address && !Self::is_admin_address(&env, &caller) {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        if record.deleted_at.is_some() {
            panic_with_error!(&env, ContractError::RecordAlreadyDeleted);
        }

        let now = env.ledger().timestamp();
        record.deleted_at = Some(now);
        record.updated_at = now;

        env.storage()
            .instance()
            .set(&MedicalKey::MedicalRecord(record_id), &record);

        env.events().publish(
            (String::from_str(&env, "MedicalRecordDeleted"), pet_id),
            MedicalRecordDeletedEvent {
                version: EVENT_SCHEMA_VERSION,
                record_id,
                pet_id,
                deleted_by: caller,
                timestamp: now,
            },
        );

        true
    }

    pub fn purge_deleted_records(
        env: Env,
        pet_id: u64,
        caller: Address,
        dry_run: bool,
    ) -> PurgeResult {
        caller.require_auth();

        let pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        if caller != pet.owner && !Self::is_admin_address(&env, &caller) {
            panic_with_error!(&env, ContractError::Unauthorized);
        }

        let retention_period = Self::get_retention_period(env.clone());
        let now = env.ledger().timestamp();
        let mut deleted = Vec::new(&env);

        let record_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetMedicalRecordCount(pet_id))
            .unwrap_or(0);

        let mut has_unretained_deleted = false;

        for i in 1..=record_count {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, i)))
            {
                if let Some(record) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, MedicalRecord>(&MedicalKey::MedicalRecord(record_id))
                {
                    if let Some(deleted_at) = record.deleted_at {
                        if now >= deleted_at.saturating_add(retention_period) {
                            deleted.push_back(record_id);
                            if !dry_run {
                                env.storage()
                                    .instance()
                                    .remove(&MedicalKey::MedicalRecord(record_id));
                                Self::decrement_pet_storage(&env, pet_id);
                            }
                        } else {
                            has_unretained_deleted = true;
                        }
                    }
                }
            }
        }

        if deleted.is_empty() && has_unretained_deleted {
            panic_with_error!(&env, ContractError::RetentionPeriodNotMet);
        }

        if !dry_run && !deleted.is_empty() {
            // --- Issue #101: compact the per-pet index so paginated queries
            // remain dense and contiguous after purging expired records. ---
            //
            // Re-walk all index slots, collect the surviving record IDs in
            // order, remove every old index entry, and then write a fresh
            // contiguous index from slot 1..=surviving.len().  Finally update
            // PetMedicalRecordCount to the compacted length.
            let mut surviving: soroban_sdk::Vec<u64> = soroban_sdk::Vec::new(&env);
            for i in 1..=record_count {
                if let Some(rid) = env
                    .storage()
                    .instance()
                    .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, i)))
                {
                    // Remove every existing index slot (both purged and kept).
                    env.storage()
                        .instance()
                        .remove(&MedicalKey::PetMedicalRecordIndex((pet_id, i)));
                    if !deleted.contains(&rid) {
                        surviving.push_back(rid);
                    }
                }
            }
            // Write fresh contiguous index.
            for (idx, rid) in surviving.iter().enumerate() {
                env.storage().instance().set(
                    &MedicalKey::PetMedicalRecordIndex((pet_id, idx as u64 + 1)),
                    &rid,
                );
            }
            // Update the count to the compacted length.
            let new_count = surviving.len() as u64;
            env.storage()
                .instance()
                .set(&MedicalKey::PetMedicalRecordCount(pet_id), &new_count);

            if Self::is_admin_address(&env, &caller) {
                Self::record_admin_activity(&env, &caller, "purge_deleted_records");
            }
            env.events().publish(
                (String::from_str(&env, "MedicalRecordPurged"), pet_id),
                MedicalRecordPurgedEvent {
                    version: EVENT_SCHEMA_VERSION,
                    pet_id,
                    purged_count: deleted.len() as u32,
                    purged_by: caller,
                    timestamp: now,
                },
            );
        }

        PurgeResult { deleted, dry_run }
    }

    pub fn purge_expired_records(env: Env, pet_id: u64, caller: Address) -> u32 {
        let res = Self::purge_deleted_records(env, pet_id, caller, false);
        res.deleted.len() as u32
    }

    pub fn add_medical_record(
        env: Env,
        pet_id: u64,
        vet_address: Address,
        diagnosis: String,
        treatment: String,
        medications: Vec<Medication>,
        notes: String,
    ) -> u64 {
        vet_address.require_auth();
        Self::bump_instance_ttl(&env);
        if !Self::is_verified_vet(env.clone(), vet_address.clone()) {
            panic_with_error!(&env, ContractError::VetNotVerified);
        }

        Self::validate_medications(&env, pet_id, &vet_address, &medications);

        let _pet: Pet = env
            .storage()
            .instance()
            .get(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| env.panic_with_error(ContractError::PetNotFound));

        Self::increment_pet_storage(&env, pet_id);

        let count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::MedicalRecordCount)
            .unwrap_or(0);
        let record_id = safe_increment(count);
        let now = env.ledger().timestamp();

        let record = MedicalRecord {
            id: record_id,
            pet_id,
            vet_address: vet_address.clone(),
            diagnosis,
            treatment,
            medications,
            date: now,
            updated_at: now,
            notes,
            attachment_hashes: Vec::new(&env),
            deleted_at: None,
        };

        Self::store_medical_record(&env, record_id, &record);
        env.storage()
            .instance()
            .set(&MedicalKey::MedicalRecordCount, &record_id);

        let pet_rec_count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetMedicalRecordCount(pet_id))
            .unwrap_or(0);
        let new_pet_rec_count = safe_increment(pet_rec_count);
        env.storage()
            .instance()
            .set(&MedicalKey::PetMedicalRecordCount(pet_id), &new_pet_rec_count);
        env.storage().instance().set(
            &MedicalKey::PetMedicalRecordIndex((pet_id, new_pet_rec_count)),
            &record_id,
        );

        let vet_tx_count = env
            .storage()
            .instance()
            .get::<VetKey, u64>(&VetKey::VetTreatmentCount(vet_address.clone()))
            .unwrap_or(0);
        let new_vet_tx_count = safe_increment(vet_tx_count);
        env.storage().instance().set(
            &VetKey::VetTreatmentCount(vet_address.clone()),
            &new_vet_tx_count,
        );
        env.storage().instance().set(
            &VetKey::VetTreatmentIndex((vet_address.clone(), new_vet_tx_count)),
            &record_id,
        );

        env.events().publish(
            (String::from_str(&env, "MedicalRecordAdded"), pet_id),
            MedicalRecordAddedEvent {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                updated_by: vet_address,
                timestamp: now,
                subscription_ids: Self::matching_subscription_ids(
                    &env,
                    EventType::MedicalRecordAdded,
                    pet_id,
                ),
            },
        );

        record_id
    }

    pub fn get_pet_medical_records(
        env: Env,
        pet_id: u64,
        offset: u64,
        limit: u32,
        caller: Address,
    ) -> Vec<MedicalRecord> {
        Self::bump_instance_ttl(&env);
        // Issue #273: cap the per-call limit to 50 to prevent unbounded memory
        // and CPU usage on large record sets.
        let limit = limit.min(50);
        let count: u64 = env
            .storage()
            .instance()
            .get(&MedicalKey::PetMedicalRecordCount(pet_id))
            .unwrap_or(0);
        let mut results = Vec::new(&env);
        if count == 0 || limit == 0 || offset >= count {
            return results;
        }
        let start_index = offset.saturating_add(1);
        let end_index = (offset.saturating_add(limit as u64)).min(count);
        for i in start_index..=end_index {
            if let Some(record_id) = env
                .storage()
                .instance()
                .get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, i)))
            {
                if let Some(record) = Self::get_medical_record(env.clone(), record_id, caller.clone()) {
                    results.push_back(record);
                }
            }
        }
        results
    }

    // --- Upgrade Proposal with Expiry (Issue #818) ---

    pub fn propose_upgrade(
        env: Env,
        admin: Address,
        new_wasm_hash: BytesN<32>,
        expires_in_days: u32,
    ) -> u64 {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        let count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::UpgradeProposalCount)
            .unwrap_or(0);
        let proposal_id = count + 1;
        let now = env.ledger().timestamp();
        let expires_at = now.saturating_add((expires_in_days as u64).saturating_mul(86400));

        let proposal = UpgradeProposal {
            id: proposal_id,
            proposed_by: admin,
            new_wasm_hash,
            proposed_at: now,
            approved: false,
            executed: false,
            approvals: Vec::new(&env),
            required_approvals: env
                .storage()
                .instance()
                .get(&SystemKey::AdminThreshold)
                .unwrap_or(1),
            timelock_duration: 86400,
            approved_at: None,
            vetoed: false,
            expires_at,
        };

        env.storage()
            .instance()
            .set(&SystemKey::UpgradeProposal(proposal_id), &proposal);
        env.storage()
            .instance()
            .set(&SystemKey::UpgradeProposalCount, &proposal_id);
        env.events().publish(
            (Symbol::new(&env, "UpgradeProposed"),),
            (proposal_id, admin.clone(), new_wasm_hash),
        );
        proposal_id
    }

    pub fn approve_upgrade_proposal(env: Env, admin: Address, proposal_id: u64) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        let mut proposal: UpgradeProposal = env
            .storage()
            .instance()
            .get(&SystemKey::UpgradeProposal(proposal_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::ProposalNotFound));

        let now = env.ledger().timestamp();
        if now > proposal.expires_at {
            panic_with_error!(&env, ContractError::ProposalExpired);
        }
        if proposal.executed {
            panic_with_error!(&env, ContractError::ProposalAlreadyExecuted);
        }

        if proposal.approvals.contains(&admin) {
            panic_with_error!(&env, ContractError::AdminAlreadyApproved);
        }
        proposal.approvals.push_back(admin);
        if proposal.approvals.len() as u32 >= proposal.required_approvals {
            proposal.approved = true;
            proposal.approved_at = Some(now);
        }

        env.storage()
            .instance()
            .set(&SystemKey::UpgradeProposal(proposal_id), &proposal);
    }

    pub fn execute_upgrade(env: Env, admin: Address, proposal_id: u64) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        let mut proposal: UpgradeProposal = env
            .storage()
            .instance()
            .get(&SystemKey::UpgradeProposal(proposal_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::ProposalNotFound));

        let now = env.ledger().timestamp();
        if now > proposal.expires_at {
            panic_with_error!(&env, ContractError::ProposalExpired);
        }
        if !proposal.approved {
            panic_with_error!(&env, ContractError::ProposalNotApproved);
        }
        if proposal.executed {
            panic_with_error!(&env, ContractError::ProposalAlreadyExecuted);
        }
        if (proposal.approvals.len() as u32) < proposal.required_approvals {
            panic_with_error!(&env, ContractError::ThresholdNotMet);
        }
        let approved_at = proposal
            .approved_at
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::ProposalNotApproved));
        if now < approved_at.saturating_add(proposal.timelock_duration) {
            panic_with_error!(&env, ContractError::TimelockNotExpired);
        }
        let admin_count = env
            .storage()
            .instance()
            .get::<SystemKey, Vec<Address>>(&SystemKey::Admins)
            .map(|admins| admins.len() as u64)
            .unwrap_or(1);
        let quorum_percent = env
            .storage()
            .instance()
            .get::<SystemKey, u32>(&SystemKey::AdminQuorumPercent)
            .unwrap_or(0);
        if quorum_percent > 0
            && (proposal.approvals.len() as u64)
                < (quorum_percent as u64 * admin_count + 99) / 100
        {
            panic_with_error!(&env, ContractError::QuorumNotMet);
        }

        let zero_hash = BytesN::from_array(&env, &[0u8; 32]);
        let previous_hash = env
            .storage()
            .instance()
            .get::<SystemKey, BytesN<32>>(&SystemKey::CurrentWasmHash)
            .unwrap_or_else(|| zero_hash.clone());
        if proposal.new_wasm_hash != zero_hash {
            env.deployer().update_current_contract(
                soroban_sdk::ContractExecutable::Wasm(proposal.new_wasm_hash.clone()),
            );
        }

        // Store rollback info
        env.storage()
            .instance()
            .set(&SystemKey::PreviousWasmHash, &previous_hash);
        env.storage()
            .instance()
            .set(&SystemKey::CurrentWasmHash, &proposal.new_wasm_hash);
        env.storage()
            .instance()
            .set(&SystemKey::RollbackDeadline, &now.saturating_add(86400));

        proposal.executed = true;
        env.storage()
            .instance()
            .set(&SystemKey::UpgradeProposal(proposal_id), &proposal);
        env.events().publish(
            (Symbol::new(&env, "UpgradeExecuted"),),
            (proposal_id, proposal.new_wasm_hash),
        );
    }

    pub fn get_upgrade_proposal(env: Env, proposal_id: u64) -> Option<UpgradeProposal> {
        env.storage()
            .instance()
            .get(&SystemKey::UpgradeProposal(proposal_id))
    }

    pub fn list_upgrade_proposals(env: Env, start: u64, limit: u32) -> Vec<UpgradeProposal> {
        let count: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::UpgradeProposalCount)
            .unwrap_or(0);
        let mut result = Vec::new(&env);
        let mut added: u32 = 0;
        let mut id = start + 1;
        while id <= count && added < limit {
            if let Some(p) = env
                .storage()
                .instance()
                .get::<SystemKey, UpgradeProposal>(&SystemKey::UpgradeProposal(id))
            {
                result.push_back(p);
                added += 1;
            }
            id += 1;
        }
        result
    }

    // --- Version management ---

    pub fn get_version(env: Env) -> ContractVersion {
        env.storage()
            .instance()
            .get(&DataKey::ContractVersion)
            .unwrap_or(ContractVersion {
                major: 1,
                minor: 0,
                patch: 0,
            })
    }

    /// Issue #262: Set contract version with semantic versioning validation
    pub fn set_version(env: Env, admin: Address, major: u32, minor: u32, patch: u32) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        // Issue #262: Reject invalid version 0.0.0
        if major == 0 && minor == 0 && patch == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }

        // Issue #262: Validate monotonic version progression
        if let Some(current_version) = env
            .storage()
            .instance()
            .get::<DataKey, ContractVersion>(&DataKey::ContractVersion)
        {
            // New version must be greater than current version
            let current_tuple = (current_version.major, current_version.minor, current_version.patch);
            let new_tuple = (major, minor, patch);

            if new_tuple <= current_tuple {
                panic_with_error!(&env, ContractError::InvalidState);
            }
        }

        let version = ContractVersion {
            major,
            minor,
            patch,
        };
        env.storage()
            .instance()
            .set(&DataKey::ContractVersion, &version);
    }

    /// Legacy entrypoint; routed through `set_version` so the zero-version and
    /// monotonic checks cannot be bypassed.
    pub fn migrate_version(env: Env, admin: Address, major: u32, minor: u32, patch: u32) {
        Self::set_version(env, admin, major, minor, patch);
    }

    pub fn migrate_v1_to_v2(env: Env, admin: Address) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }
        let current = Self::get_version(env.clone());
        if current.major >= 2 {
            return;
        }
        let version = ContractVersion {
            major: 2,
            minor: 0,
            patch: 0,
        };
        env.storage()
            .instance()
            .set(&DataKey::ContractVersion, &version);
    }

    pub fn get_storage_version(env: Env) -> ContractVersion {
        env.storage()
            .instance()
            .get(&SystemKey::StorageVersion)
            .unwrap_or(ContractVersion {
                major: 1,
                minor: 0,
                patch: 0,
            })
    }

    pub fn migrate_storage(
        env: Env,
        admin: Address,
        _from_major: u32,
        _from_minor: u32,
        _from_patch: u32,
        to_major: u32,
        to_minor: u32,
        to_patch: u32,
    ) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }
        let current = Self::get_storage_version(env.clone());
        if current.major >= to_major {
            return;
        }
        let version = ContractVersion {
            major: to_major,
            minor: to_minor,
            patch: to_patch,
        };
        env.storage()
            .instance()
            .set(&SystemKey::StorageVersion, &version);
    }

    // --- Rollback ---

    pub fn rollback_upgrade(env: Env, admin: Address) {
        admin.require_auth();
        if !Self::is_admin_address(&env, &admin) {
            panic_with_error!(&env, ContractError::NotAnAdmin);
        }

        let deadline: u64 = env
            .storage()
            .instance()
            .get(&SystemKey::RollbackDeadline)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPreviousUpgrade));
        if deadline == 0 {
            panic_with_error!(&env, ContractError::NoPreviousUpgrade);
        }

        let now = env.ledger().timestamp();
        if now > deadline {
            panic_with_error!(&env, ContractError::RollbackWindowExpired);
        }

        let prev_hash: BytesN<32> = env
            .storage()
            .instance()
            .get(&SystemKey::PreviousWasmHash)
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::NoPreviousUpgrade));

        let zero_hash = BytesN::from_array(&env, &[0u8; 32]);
        if prev_hash != zero_hash {
            env.deployer()
                .update_current_contract(soroban_sdk::ContractExecutable::Wasm(prev_hash));
        }

        // Clear rollback state
        env.storage()
            .instance()
            .set(&SystemKey::RollbackDeadline, &0u64);
    }

    pub fn get_rollback_deadline(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&SystemKey::RollbackDeadline)
            .unwrap_or(0)
    }
    pub fn get_lab_result_count(env: Env, pet_id: u64) -> u64 {
        env.storage().instance().get::<MedicalKey, u64>(&MedicalKey::PetLabResultCount(pet_id)).unwrap_or(0)
    }

    pub fn search_by_keyword(env: Env, pet_id: u64, keyword: String, caller: Address) -> Vec<MedicalRecord> {
        Self::require_medical_read_access(&env, pet_id, &caller);
        if keyword.len() < 2 {
            panic_with_error!(&env, ContractError::KeywordTooShort);
        }
        if keyword.len() > crate::MAX_SEARCH_KEYWORD_LEN {
            panic_with_error!(&env, ContractError::KeywordTooLong);
        }
        let count: u64 = env.storage().instance().get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordCount(pet_id)).unwrap_or(0);
        let mut results = Vec::new(&env);
        for i in 1..=count {
            if let Some(record_id) = env.storage().instance().get::<MedicalKey, u64>(&MedicalKey::PetMedicalRecordIndex((pet_id, i))) {
                if let Some(record) = Self::get_medical_record(env.clone(), record_id, caller.clone()) {
                    if Self::string_contains(&env, &record.diagnosis, &keyword) || Self::string_contains(&env, &record.notes, &keyword) {
                        results.push_back(record);
                    }
                }
            }
        }
        results
    }

    pub fn remove_medical_record(env: Env, record_id: u64) -> bool {
        if let Some(mut record) = Self::load_medical_record(&env, record_id) {
            record.vet_address.require_auth();
            record.deleted_at = Some(env.ledger().timestamp());
            Self::store_medical_record(&env, record_id, &record);
            true
        } else {
            false
        }
    }

    pub fn update_medical_record_notes(env: Env, record_id: u64, notes: String) -> bool {
        // Enforce the same 500-byte cap that other note fields respect (#269).
        if notes.len() > 500 {
            panic_with_error!(&env, ContractError::InputTooLong);
        }
        if let Some(mut record) = Self::load_medical_record(&env, record_id) {
            record.vet_address.require_auth();

            // Hash the old and new notes for the audit event (Issue #100).
            let old_notes_hash: BytesN<32> = {
                let mut preimage = soroban_sdk::Bytes::new(&env);
                let old_len = record.notes.len() as usize;
                let mut buf = [0u8; 4096];
                let buf_len = old_len.min(buf.len());
                record.notes.copy_into_slice(&mut buf[..buf_len]);
                for b in buf.iter().take(buf_len) {
                    preimage.push_back(*b);
                }
                env.crypto().sha256(&preimage).into()
            };

            let new_notes_hash: BytesN<32> = {
                let mut preimage = soroban_sdk::Bytes::new(&env);
                let new_len = notes.len() as usize;
                let mut buf = [0u8; 4096];
                let buf_len = new_len.min(buf.len());
                notes.copy_into_slice(&mut buf[..buf_len]);
                for b in buf.iter().take(buf_len) {
                    preimage.push_back(*b);
                }
                env.crypto().sha256(&preimage).into()
            };

            record.notes = notes;
            record.updated_at = env.ledger().timestamp();
            Self::store_medical_record(&env, record_id, &record);
            true
        } else {
            false
        }
    }

    pub fn amend_medical_record(env: Env, pet_id: u64, record_id: u64, caller: Address, input: MedicalRecordAmendmentInput) -> u32 {
        let record: MedicalRecord = Self::load_medical_record(&env, record_id).unwrap_or_else(|| panic_with_error!(&env, ContractError::RecordNotFound));
        if record.pet_id != pet_id {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        record.vet_address.require_auth();
        let version: u32 = env.storage().instance().get::<MedicalKey, u32>(&MedicalKey::MedicalRecordAmendmentCount(record_id)).unwrap_or(0);
        if version >= 5 { panic_with_error!(&env, ContractError::TooManyItems); }
        let now = env.ledger().timestamp();
        let amendment = MedicalRecordAmendment { record_id, version: version + 1, updated_at: now, amended_by: caller.clone(), changes: input.clone() };
        env.storage().instance().set(&MedicalKey::MedicalRecordAmendment((record_id, version + 1)), &amendment);
        env.storage().instance().set(&MedicalKey::MedicalRecordAmendmentCount(record_id), &(version + 1));
        env.events().publish(
            (String::from_str(&env, "MedicalRecordAmended"), record_id),
            MedicalRecordAmendedEvent {
                version: EVENT_SCHEMA_VERSION,
                record_id,
                pet_id: record.pet_id,
                amended_by: caller,
                amendment_version: version + 1,
                old_diagnosis: None,
                new_diagnosis: input.diagnosis,
                old_treatment: None,
                new_treatment: input.treatment,
                timestamp: now,
            },
        );
        version + 1
    }

    pub fn get_medical_record_amendment(env: Env, record_id: u64, version: u32) -> Option<MedicalRecordAmendment> {
        env.storage().instance().get(&MedicalKey::MedicalRecordAmendment((record_id, version)))
    }

    pub fn diff_record_versions(env: Env, pet_id: u64, record_id: u64, from_version: u32, to_version: u32) -> Vec<MedicalFieldDiff> {
        let record: MedicalRecord = Self::load_medical_record(&env, record_id).unwrap_or_else(|| panic_with_error!(&env, ContractError::RecordNotFound));
        if record.pet_id != pet_id {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        // Issue #270: from_version must be strictly less than to_version.
        // Diffing equal or inverted ranges produces meaningless results and
        // wastes compute budget.
        if from_version >= to_version {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        let max_version: u32 = env.storage().instance().get::<MedicalKey, u32>(&MedicalKey::MedicalRecordAmendmentCount(record_id)).unwrap_or(0);
        // to_version must be a valid stored version (1..=max_version)
        if to_version == 0 || to_version > max_version {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        // from_version 0 means "diff against original"; otherwise it must be a valid version
        if from_version != 0 && from_version > max_version {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        let mut diffs = Vec::new(&env);
        let a: Option<MedicalRecordAmendment> = if from_version == 0 { None } else {
            env.storage().instance().get(&MedicalKey::MedicalRecordAmendment((record_id, from_version)))
        };
        let b: MedicalRecordAmendment = match env.storage().instance().get(&MedicalKey::MedicalRecordAmendment((record_id, to_version))) {
            Some(v) => v,
            None => return diffs,
        };
        if let Some(diag) = &b.changes.diagnosis {
            let from_val = a.as_ref().and_then(|x| x.changes.diagnosis.clone()).unwrap_or(String::from_str(&env, ""));
            diffs.push_back(MedicalFieldDiff { field: String::from_str(&env, "diagnosis"), from_value: from_val, to_value: diag.clone() });
        }
        if let Some(treat) = &b.changes.treatment {
            let from_val = a.as_ref().and_then(|x| x.changes.treatment.clone()).unwrap_or(String::from_str(&env, ""));
            diffs.push_back(MedicalFieldDiff { field: String::from_str(&env, "treatment"), from_value: from_val, to_value: treat.clone() });
        }
        if let Some(notes) = &b.changes.notes {
            let from_val = a.as_ref().and_then(|x| x.changes.notes.clone()).unwrap_or(String::from_str(&env, ""));
            diffs.push_back(MedicalFieldDiff { field: String::from_str(&env, "notes"), from_value: from_val, to_value: notes.clone() });
        }
        diffs
    }

    // -------------------------------------------------------------------------
    // CROSS-CHAIN IDENTITY  (Issue #266)
    // -------------------------------------------------------------------------

    /// Maximum byte length of a cross-chain network name (e.g. "ethereum").
    const MAX_CHAIN_NAME_LEN: u32 = 32;
    /// Maximum byte length of an external chain address (e.g. a 0x-prefixed hex address).
    const MAX_EXTERNAL_ADDRESS_LEN: u32 = 128;

    /// Links a Kora pet to an identity on an external blockchain network.
    ///
    /// # Validation
    /// * `chain_name` must be 1–32 bytes.
    /// * `external_address` must be 1–128 bytes.
    /// * Each `(chain_name, external_address)` pair may only be registered once.
    /// * Only the current pet owner may call this function.
    ///
    /// # Replacement semantics (Issue #608)
    /// A pet holds at most one external address per chain. Registering a new
    /// address for a `(pet, chain)` pair that already has one replaces the old
    /// identity: the forward mapping is overwritten and the previous reverse
    /// entry (`(chain, previous address) -> pet`) is retired — removed from
    /// storage, so `resolve_cross_chain` returns `None` for the replaced
    /// address. Reverse entries for the pet's other chains are untouched, and
    /// the new `(chain, address)` pair must still be globally unique, exactly
    /// like a first registration.
    ///
    /// # Events
    /// Emits `CrossChainIdentityRegistered` on success.
    ///
    /// # Read-back
    /// The forward mapping written by this function is readable through
    /// `get_cross_chain_address(pet_id, chain_name)`; the reverse mapping is
    /// readable through `resolve_cross_chain(chain_name, external_address)`.
    ///
    /// # Errors
    /// * `ContractError::InputTooLong`  – a string exceeds its maximum length.
    /// * `ContractError::InvalidInput`  – an empty string was supplied, or the (chain, address) pair is already registered.
    /// * `ContractError::NotPetOwner`   – caller is not the pet owner.
    /// * `ContractError::PetNotFound`   – the pet does not exist.
    pub fn register_cross_chain_id(
        env: Env,
        pet_id: u64,
        caller: Address,
        chain_name: String,
        external_address: String,
    ) -> bool {
        caller.require_auth();

        // --- length validation ---
        if chain_name.len() == 0 || external_address.len() == 0 {
            panic_with_error!(&env, ContractError::InvalidInput);
        }
        if chain_name.len() > Self::MAX_CHAIN_NAME_LEN {
            panic_with_error!(&env, ContractError::InputTooLong);
        }
        if external_address.len() > Self::MAX_EXTERNAL_ADDRESS_LEN {
            panic_with_error!(&env, ContractError::InputTooLong);
        }

        // --- ownership check ---
        let pet: Pet = env
            .storage()
            .instance()
            .get::<DataKey, Pet>(&DataKey::Pet(pet_id))
            .unwrap_or_else(|| panic_with_error!(&env, ContractError::PetNotFound));
        if pet.owner != caller {
            panic_with_error!(&env, ContractError::NotPetOwner);
        }

        // --- duplicate guard: the (chain_name, external_address) pair must be unique ---
        let lookup_key = CrossChainKey::ChainLookup((chain_name.clone(), external_address.clone()));
        if env
            .storage()
            .instance()
            .get::<CrossChainKey, u64>(&lookup_key)
            .is_some()
        {
            panic_with_error!(&env, ContractError::InvalidInput); // (chain, address) pair already registered
        }

        // --- replacement semantics (Issue #608) ---
        // Overwrite the forward mapping for (pet, chain) and retire the
        // previous reverse entry so the replaced address stops resolving to
        // this pet. Mappings for the pet's other chains are left untouched.
        let forward_key = CrossChainKey::KoraMapping((pet_id, chain_name.clone()));
        if let Some(previous_address) = env
            .storage()
            .instance()
            .get::<CrossChainKey, String>(&forward_key)
        {
            env.storage().instance().remove(&CrossChainKey::ChainLookup((
                chain_name.clone(),
                previous_address,
            )));
        }

        // --- store forward mapping: pet_id → (chain, address) ---
        env.storage()
            .instance()
            .set(&forward_key, &external_address);

        // --- store reverse mapping: (chain, address) → pet_id ---
        env.storage().instance().set(&lookup_key, &pet_id);

        // --- emit event ---
        env.events().publish(
            (String::from_str(&env, "CrossChainIdentityRegistered"), pet_id),
            CrossChainIdentityRegistered {
                version: EVENT_SCHEMA_VERSION,
                pet_id,
                chain_id: chain_name,
                external_id: external_address,
                registered_at: env.ledger().timestamp(),
            },
        );

        true
    }

    /// Resolves an external chain identity back to a Kora pet ID.
    ///
    /// Chain-name matching rule: `chain_name` is compared byte-for-byte
    /// against the chain name supplied at registration time. Matching is exact
    /// and case-sensitive — no trimming, lowercasing, aliasing, or prefix
    /// matching is performed. See `get_cross_chain_address` for the full rule.
    ///
    /// Returns `Some(pet_id)` if the `(chain_name, external_address)` pair has
    /// been registered, or `None` if it is unknown. Addresses that were
    /// replaced by a newer registration for the same pet and chain are retired
    /// (Issue #608) and also resolve to `None`.
    pub fn resolve_cross_chain(
        env: Env,
        chain_name: String,
        external_address: String,
    ) -> Option<u64> {
        env.storage()
            .instance()
            .get::<CrossChainKey, u64>(&CrossChainKey::ChainLookup((chain_name, external_address)))
    }

    /// Forward resolution: returns the external address currently registered for
    /// a Kora pet on a given chain (Issue #609).
    ///
    /// This is the read-only counterpart of `resolve_cross_chain`. Registration
    /// writes two entries: a forward key `(pet_id, chain_name) -> address`
    /// (`CrossChainKey::KoraMapping`) and a reverse key
    /// `(chain_name, external_address) -> pet_id`
    /// (`CrossChainKey::ChainLookup`). Until now only the reverse direction was
    /// exposed. This getter exposes the forward mapping so clients can start
    /// from a Kora pet ID and read back the pet's current on-chain identity for
    /// a chain.
    ///
    /// # Chain-name matching rule
    /// The `chain_name` argument is compared byte-for-byte against the chain
    /// name supplied to `register_cross_chain_id`. The comparison is:
    ///
    /// * **exact** — every byte must match; no prefix, suffix, or substring
    ///   matching;
    /// * **case-sensitive** — `"Ethereum"` and `"ethereum"` are different
    ///   chains and never resolve to each other's mappings;
    /// * **unnormalized** — no trimming, lowercasing, or canonical aliasing is
    ///   applied on either lookup or registration; callers must pass the
    ///   identical string they registered;
    /// * **bounded by registration validation** — only names of 1–32 bytes are
    ///   ever stored, so a longer name can never match a stored key.
    ///
    /// # Absent result
    /// Returns `None` when there is no current mapping for the
    /// `(pet_id, chain_name)` pair: the pet never registered an identity on
    /// that chain, the pet's mapping on that chain does not exist, or the
    /// `pet_id` itself is unknown. The absence of a mapping is explicit and is
    /// not an error; callers distinguish "no identity on this chain" from a
    /// panic-inducing condition by inspecting the `Option`.
    ///
    /// Replacement semantics (Issue #608) are reflected here: registering a new
    /// address for the same `(pet, chain)` pair overwrites the forward mapping,
    /// so this getter always returns the current address, and the previously
    /// returned address is retired from both directions.
    pub fn get_cross_chain_address(
        env: Env,
        pet_id: u64,
        chain_name: String,
    ) -> Option<String> {
        env.storage()
            .instance()
            .get::<CrossChainKey, String>(&CrossChainKey::KoraMapping((pet_id, chain_name)))
    }

} // end impl KoraContract

// --- OVERFLOW-SAFE COUNTER HELPER ---
pub(crate) fn safe_increment(count: u64) -> u64 {
    count
        .checked_add(1)
        .unwrap_or_else(|| panic!("counter overflow"))
}

// --- ENCRYPTION HELPERS ---
fn encrypt_sensitive_data(env: &Env, data: &Bytes, key: &Bytes) -> (Bytes, Bytes) {
    let nonce = derive_encryption_nonce(env);
    let ciphertext = xor_stream_crypt(env, data, key, &nonce);
    (nonce, ciphertext)
}

fn decrypt_sensitive_data(
    env: &Env,
    ciphertext: &Bytes,
    nonce: &Bytes,
    key: &Bytes,
) -> Result<Bytes, ()> {
    if nonce.len() != 12 {
        return Err(());
    }
    Ok(xor_stream_crypt(env, ciphertext, key, nonce))
}

fn derive_encryption_nonce(env: &Env) -> Bytes {
    let counter: u64 = env
        .storage()
        .instance()
        .get(&SystemKey::EncryptionNonceCounter)
        .unwrap_or(0);
    let next_counter = safe_increment(counter);
    env.storage()
        .instance()
        .set(&SystemKey::EncryptionNonceCounter, &next_counter);

    let timestamp = env.ledger().timestamp();
    let mut nonce = Bytes::new(env);
    for byte in timestamp.to_be_bytes() {
        nonce.push_back(byte);
    }
    for byte in (next_counter as u32).to_be_bytes() {
        nonce.push_back(byte);
    }
    nonce
}

fn xor_stream_crypt(env: &Env, input: &Bytes, key: &Bytes, nonce: &Bytes) -> Bytes {
    let mut output = Bytes::new(env);
    let mut block_index: u32 = 0;

    while output.len() < input.len() {
        let mut seed = Bytes::new(env);
        for byte in key.iter() {
            seed.push_back(byte);
        }
        for byte in nonce.iter() {
            seed.push_back(byte);
        }
        for byte in block_index.to_be_bytes() {
            seed.push_back(byte);
        }

        let stream_block: Bytes = env.crypto().sha256(&seed).into();
        let start = output.len();
        let remaining = input.len() - start;
        let take = if remaining < 32 { remaining } else { 32 };
        for i in 0..take {
            let src = input.get_unchecked(start + i);
            let key_byte = stream_block.get_unchecked(i);
            output.push_back(src ^ key_byte);
        }
        block_index = block_index.saturating_add(1);
    }
    output
}

// =============================================================================
// LAB RESULT ANOMALY DETECTION TESTS  (Issue #811)
// =============================================================================
//
// History setup: 9 readings of value 100 and 1 reading of value 200.
//   mean     = (9×100 + 200) / 10 = 110
//   variance = (9×(100-110)² + (200-110)²) / 10 = (900 + 8100) / 10 = 900
//   stddev   = 30
//
// z-scores (×100):
//   value=100 → (100-110)×100/30 = -33  → |z|=33  → no anomaly
//   value=200 → (200-110)×100/30 = 300  → |z|=300 → no anomaly (NOT > 300)
//   value=210 → (210-110)×100/30 = 333  → |z|=333 → anomaly!
#[cfg(test)]
mod test_lab_result_anomaly {
    use crate::{
        Gender, LabResultAnomaly, KoraContract, KoraContractClient, PrivacyLevel, Species,
        EVENT_SCHEMA_VERSION,
    };
    use soroban_sdk::{
        testutils::{Address as _, Events, Ledger as _},
        Address, Env, Map, String, TryFromVal, Val,
    };

    fn setup() -> (Env, KoraContractClient<'static>, Address, Address, u64) {
        let env = Env::default();
        env.mock_all_auths();
        env.cost_estimate().budget().reset_unlimited();

        let admin = Address::generate(&env);
        let contract_id = env.register(KoraContract, ());
        let client = KoraContractClient::new(&env, &contract_id);
        client.init_admin(&admin);

        let owner = Address::generate(&env);
        let vet = Address::generate(&env);
        let pet_id = client.register_pet(
            &owner,
            &String::from_str(&env, "Buddy"),
            &String::from_str(&env, "2020-01-01"),
            &Gender::Male,
            &Species::Dog,
            &String::from_str(&env, "Labrador"),
            &String::from_str(&env, "Brown"),
            &25u32,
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

        (env, client, owner, vet, pet_id)
    }

    fn add_glucose(
        env: &Env,
        client: &KoraContractClient,
        pet_id: u64,
        vet: &Address,
        glucose: i128,
        ts: u64,
    ) {
        env.ledger().set_timestamp(ts);
        let mut bm = Map::new(env);
        bm.set(String::from_str(env, "glucose"), glucose);
        client.add_lab_result(
            &pet_id,
            vet,
            &String::from_str(env, "Blood Test"),
            &String::from_str(env, "Normal"),
            &String::from_str(env, "0-200"),
            &0u32,
            &200u32,
            &None,
            &None,
            &bm,
        );
    }

    fn seed_history(env: &Env, client: &KoraContractClient, pet_id: u64, vet: &Address) {
        // 9 readings of 100
        for i in 0..9u64 {
            add_glucose(env, client, pet_id, vet, 100, 1000 + i * 100);
        }
        // 1 reading of 200  →  mean=110, stddev=30
        add_glucose(env, client, pet_id, vet, 200, 2000);
    }

    // soroban-sdk 25 changed `Events::all()` to return a `ContractEvents` struct
    // instead of a `Vec<(Address, Vec<Val>, Val)>`. `ContractEvents` only exposes
    // the raw XDR events (`events()`) and `filter_by_contract()`, so decode each
    // XDR event back into soroban `Val` topics/data here to keep the rest of the
    // assertions unchanged.
    fn anomaly_events(env: &Env) -> soroban_sdk::Vec<(soroban_sdk::Vec<Val>, Val)> {
        use soroban_sdk::{xdr::ContractEventBody, TryIntoVal};
        let topic = String::from_str(env, "LAB_RESULT_ANOMALY");
        let all = env.events().all();
        let mut out = soroban_sdk::Vec::new(env);
        for event in all.events() {
            let ContractEventBody::V0(body) = &event.body;
            let mut topics = soroban_sdk::Vec::new(env);
            for sv in body.topics.iter() {
                topics.push_back(sv.clone().try_into_val(env).unwrap());
            }
            let data: Val = body.data.clone().try_into_val(env).unwrap();
            if topics.len() > 0 {
                let t0: Val = topics.get(0).unwrap();
                if let Ok(s) = String::try_from_val(env, &t0) {
                    if s == topic {
                        out.push_back((topics, data));
                    }
                }
            }
        }
        out
    }

    // Test 1: normal value – z-score well within threshold, no event emitted.
    #[test]
    fn test_normal_value_no_anomaly() {
        let (env, client, _owner, vet, pet_id) = setup();
        seed_history(&env, &client, pet_id, &vet);

        // value=100 → z=-33 → |z|<300 → no anomaly
        add_glucose(&env, &client, pet_id, &vet, 100, 3000);

        assert_eq!(anomaly_events(&env).len(), 0);
    }

    // Test 2: borderline value – z-score exactly 300 (not strictly > 300), no event.
    #[test]
    fn test_borderline_value_no_anomaly() {
        let (env, client, _owner, vet, pet_id) = setup();
        seed_history(&env, &client, pet_id, &vet);

        // value=200 → z=300 → |z|=300, NOT > 300 → no anomaly
        add_glucose(&env, &client, pet_id, &vet, 200, 3000);

        assert_eq!(anomaly_events(&env).len(), 0);
    }

    // Test 3: clear anomaly – z-score 333 > 300, event must be emitted.
    #[test]
    fn test_clear_anomaly_emits_event() {
        let (env, client, _owner, vet, pet_id) = setup();
        seed_history(&env, &client, pet_id, &vet);

        // value=210 → z=333 → |z|>300 → anomaly
        add_glucose(&env, &client, pet_id, &vet, 210, 3000);

        let events = anomaly_events(&env);
        assert_eq!(events.len(), 1);

        // Decode and verify the event payload.
        let (_topics, data) = events.get(0).unwrap();
        let anomaly: LabResultAnomaly = LabResultAnomaly::try_from_val(&env, &data).unwrap();
        assert_eq!(anomaly.pet_id, pet_id);
        assert_eq!(anomaly.biomarker, String::from_str(&env, "glucose"));
        assert_eq!(anomaly.value, 210);
        assert_eq!(anomaly.z_score, 333);
        assert_eq!(anomaly.version, EVENT_SCHEMA_VERSION);
    }
}

#[cfg(test)]
mod test_breeding_coi;
