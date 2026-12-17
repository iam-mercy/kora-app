// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

import {Pausable} from "@openzeppelin/contracts/utils/Pausable.sol";

/// @title  KoraRegistry
/// @notice Central registry for vets, pets, and medical records on the Kora App platform.
/// @dev    Inherits OpenZeppelin Pausable for emergency-stop functionality.
contract KoraRegistry is Pausable {
    // -------------------------------------------------------------------------
    // Constants — string length limits (issue #919)
    // -------------------------------------------------------------------------

    /// @notice Maximum byte length for short string fields (name, species, breed, birthday).
    uint256 public constant MAX_SHORT_LEN = 64;

    /// @notice Maximum byte length for long string fields (diagnosis, treatment, notes).
    uint256 public constant MAX_LONG_LEN  = 1000;

    /// @notice Maximum number of records scanned/returned in date-range query when limit is omitted.
    uint256 public constant MAX_QUERY_LIMIT = 100;

    /// @notice Maximum page size for paginated record-type queries (issue #227).
    uint256 public constant MAX_PAGE_SIZE = 50;

    /// @notice Maximum page size for owner, medical record, and veterinarian lists.
    uint256 public constant MAX_PAGE_LIMIT = 100;

    // -------------------------------------------------------------------------
    // State
    // -------------------------------------------------------------------------

    /// @notice Address of the contract administrator.
    address public admin;

    /// @notice Category of a medical record.
    enum RecordType { Checkup, Vaccination, Surgery, LabResult, Other }

    /// @notice Registered veterinarian.
    /// @param vetAddress     On-chain address of the vet.
    /// @param licenseNumber  Vet's professional licence number (original casing).
    /// @param specialization Vet's area of specialization.
    /// @param isVerified     True when the admin has verified the vet.
    /// @param isRevoked      True when the admin has revoked the vet's access.
    struct Vet {
        address vetAddress;
        string  licenseNumber;
        string  specialization;
        bool    isVerified;
        bool    isRevoked;
    }

    /// @notice Registered pet.
    /// @param petId   Unique identifier assigned at registration.
    /// @param owner   Current owner's address.
    /// @param name    Pet's name.
    /// @param species Species (e.g. "Dog", "Cat").
    /// @param breed   Breed descriptor.
    /// @param birthday Date of birth string (client convention: YYYY-MM-DD; on-chain enforces <= MAX_SHORT_LEN bytes only).
    /// @param active  False when the pet has been deactivated.
    /// @param pendingOwner Proposed recipient awaiting acceptance.
    struct Pet {
        uint256 petId;
        address owner;
        string  name;
        string  species;
        string  breed;
        string  birthday;
        bool    active;
        address pendingOwner;
    }

    /// @notice A single medical record entry for a pet.
    /// @param recordId   Unique record identifier.
    /// @param petId      Pet this record belongs to.
    /// @param vet        Address of the vet who created the record.
    /// @param recordType Category of the record.
    /// @param diagnosis  Diagnosis text.
    /// @param treatment  Treatment text.
    /// @param notes      Additional notes (may be empty).
    /// @param timestamp  Block timestamp at time of creation.
    struct MedicalRecord {
        uint256 recordId;
        uint256 petId;
        address vet;
        RecordType recordType;
        string  diagnosis;
        string  treatment;
        string  notes;
        uint256 timestamp;
    }

    uint256 private _petCounter;
    uint256 private _recordCounter;
    uint256 private _vetCount;

    mapping(address => Vet)      public vets;
    mapping(uint256 => Pet)      public pets;
    mapping(uint256 => MedicalRecord[]) private _petRecords;
    mapping(address => uint256[]) private _ownerPets;
    mapping(uint256 => uint256) private _recordPet;   // recordId => petId
    mapping(uint256 => uint256) private _recordIndex; // recordId => index in _petRecords[petId]
    mapping(bytes32 => address)  private _licenseToVet;

    // Ordered list of all ever-registered vet addresses (issue #926)
    address[] private _vetAddresses;

    // -------------------------------------------------------------------------
    // Events
    // -------------------------------------------------------------------------

    /// @notice Emitted when a new vet registers.
    /// @param vet           Address of the registering vet.
    /// @param licenseNumber Licence number supplied at registration.
    event VetRegistered(address indexed vet, string licenseNumber);

    /// @notice Emitted when a vet updates their specialization.
    /// @param vet            Address of the vet.
    /// @param specialization New specialization string.
    event VetSpecializationUpdated(address indexed vet, string specialization);

    /// @notice Emitted when the admin verifies a vet.
    /// @param vet Address of the verified vet.
    event VetVerified(address indexed vet);

    /// @notice Emitted when the admin revokes a vet.
    /// @param vet Address of the revoked vet.
    event VetRevoked(address indexed vet);

    /// @notice Emitted when a new pet is registered.
    /// @param petId ID assigned to the new pet.
    /// @param owner Address of the registering owner.
    event PetRegistered(uint256 indexed petId, address indexed owner);

    /// @notice Emitted when a pet is deactivated.
    /// @param petId ID of the deactivated pet.
    event PetDeactivated(uint256 indexed petId);

    /// @notice Emitted when a previously deactivated pet is reactivated.
    /// @param petId ID of the reactivated pet.
    event PetReactivated(uint256 indexed petId);

    /// @notice Emitted when a medical record is added for a pet.
    /// @param petId    ID of the pet.
    /// @param recordId ID assigned to the new record.
    /// @param vet      Address of the vet who added the record.
    event MedicalRecordAdded(uint256 indexed petId, uint256 indexed recordId, address indexed vet);
    /// @notice Emitted when a medical record is corrected.
    /// @dev    The original field values are preserved in the event log for full auditability.
    /// @param recordId         ID of the corrected record.
    /// @param petId            Pet the record belongs to.
    /// @param correctedBy      Address that performed the correction.
    /// @param originalDiagnosis Previous diagnosis text.
    /// @param originalTreatment Previous treatment text.
    /// @param originalNotes     Previous notes text.
    /// @param newDiagnosis      Updated diagnosis text.
    /// @param newTreatment      Updated treatment text.
    /// @param newNotes          Updated notes text.
    event MedicalRecordCorrected(
        uint256 indexed recordId,
        uint256 indexed petId,
        address indexed correctedBy,
        string  originalDiagnosis,
        string  originalTreatment,
        string  originalNotes,
        string  newDiagnosis,
        string  newTreatment,
        string  newNotes
    );

    /// @notice Emitted when the admin role is transferred.
    /// @param previousAdmin The outgoing admin address.
    /// @param newAdmin      The incoming admin address.
    event AdminTransferred(address indexed previousAdmin, address indexed newAdmin);
    event AdminTransferProposed(address indexed currentAdmin, address indexed pendingAdmin);

    event PetTransferInitiated(uint256 indexed petId, address indexed from, address indexed to);
    event PetTransferAccepted(uint256 indexed petId, address indexed from, address indexed to);
    event PetTransferCancelled(uint256 indexed petId, address indexed owner, address indexed pendingOwner);

    address public pendingAdmin;
    // solhint-disable-next-line func-visibility
    constructor() {
        admin = msg.sender;
    }

    // -------------------------------------------------------------------------
    // Modifiers
    // -------------------------------------------------------------------------

    modifier onlyAdmin() {
        require(msg.sender == admin, "KoraRegistry: caller is not admin");
        _;
    }

    modifier onlyPetOwner(uint256 petId) {
        require(pets[petId].owner == msg.sender, "KoraRegistry: caller is not pet owner");
        _;
    }

    // -------------------------------------------------------------------------
    // Admin
    // -------------------------------------------------------------------------

    /// @notice Propose a new admin address.
    function proposeAdmin(address newAdmin) external onlyAdmin {
        require(newAdmin != address(0), "KoraRegistry: zero address");
        pendingAdmin = newAdmin;
        emit AdminTransferProposed(admin, newAdmin);
    }

    /// @notice Accept the pending admin role.
    function acceptAdmin() external {
        require(msg.sender == pendingAdmin, "KoraRegistry: caller is not pending admin");
        address previous = admin;
        admin = pendingAdmin;
        pendingAdmin = address(0);
        emit AdminTransferred(previous, admin);
    }

    /// @notice Pause the contract.
    function pause() external onlyAdmin {
        _pause();
    }

    /// @notice Unpause the contract.
    function unpause() external onlyAdmin {
        _unpause();
    }

    // -------------------------------------------------------------------------
    // Vets
    // -------------------------------------------------------------------------

    /// @notice Register a new veterinarian.
    function registerVet(string calldata licenseNumber, string calldata specialization) external whenNotPaused {
        require(bytes(licenseNumber).length > 0, "KoraRegistry: empty license");
        require(bytes(licenseNumber).length <= MAX_SHORT_LEN, "KoraRegistry: license too long");
        require(bytes(specialization).length <= MAX_SHORT_LEN, "KoraRegistry: specialization too long");
        require(vets[msg.sender].vetAddress == address(0), "KoraRegistry: vet already registered");
        bytes32 key = keccak256(bytes(licenseNumber));
        require(_licenseToVet[key] == address(0), "KoraRegistry: license already used");

        vets[msg.sender] = Vet({
            vetAddress: msg.sender,
            licenseNumber: licenseNumber,
            specialization: specialization,
            isVerified: false,
            isRevoked: false
        });
        _licenseToVet[key] = msg.sender;
        _vetAddresses.push(msg.sender);
        _vetCount++;
        emit VetRegistered(msg.sender, licenseNumber);
    }

    /// @notice Update the caller's specialization.
    function updateSpecialization(string calldata specialization) external whenNotPaused {
        require(vets[msg.sender].vetAddress != address(0), "KoraRegistry: vet not registered");
        require(bytes(specialization).length <= MAX_SHORT_LEN, "KoraRegistry: specialization too long");
        vets[msg.sender].specialization = specialization;
        emit VetSpecializationUpdated(msg.sender, specialization);
    }

    /// @notice Verify a veterinarian.
    function verifyVet(address vet) external onlyAdmin {
        require(vets[vet].vetAddress != address(0), "KoraRegistry: vet not registered");
        vets[vet].isVerified = true;
        emit VetVerified(vet);
    }

    /// @notice Revoke a veterinarian.
    function revokeVet(address vet) external onlyAdmin {
        require(vets[vet].vetAddress != address(0), "KoraRegistry: vet not registered");
        vets[vet].isRevoked = true;
        emit VetRevoked(vet);
    }

    /// @notice Total number of registered vets.
    function vetCount() external view returns (uint256) {
        return _vetCount;
    }

    /// @notice Paginated list of vet addresses.
    function getVets(uint256 offset, uint256 limit) external view returns (address[] memory) {
        require(limit <= MAX_PAGE_LIMIT, "KoraRegistry: limit too high");
        uint256 total = _vetAddresses.length;
        if (offset >= total) return new address[](0);
        uint256 end = offset + limit;
        if (end > total) end = total;
        address[] memory result = new address[](end - offset);
        for (uint256 i = offset; i < end; i++) {
            result[i - offset] = _vetAddresses[i];
        }
        return result;
    }

    // -------------------------------------------------------------------------
    // Pets
    // -------------------------------------------------------------------------

    /// @notice Register a new pet for the caller.
    /// @dev    On-chain validation only bounds `birthday` to `MAX_SHORT_LEN` (64 bytes) and does not enforce a date format.
    ///         Clients should use `YYYY-MM-DD` (ISO 8601 calendar date) by convention.
    function registerPet(
        string calldata name,
        string calldata species,
        string calldata breed,
        string calldata birthday
    ) external whenNotPaused returns (uint256) {
        require(bytes(name).length > 0, "KoraRegistry: empty name");
        require(bytes(name).length <= MAX_SHORT_LEN, "KoraRegistry: name too long");
        require(bytes(species).length <= MAX_SHORT_LEN, "KoraRegistry: species too long");
        require(bytes(breed).length <= MAX_SHORT_LEN, "KoraRegistry: breed too long");
        require(bytes(birthday).length <= MAX_SHORT_LEN, "KoraRegistry: birthday too long");

        uint256 petId = ++_petCounter;
        pets[petId] = Pet({
            petId: petId,
            owner: msg.sender,
            name: name,
            species: species,
            breed: breed,
            birthday: birthday,
            active: true,
            pendingOwner: address(0)
        });
        _ownerPets[msg.sender].push(petId);
        emit PetRegistered(petId, msg.sender);
        return petId;
    }

    /// @notice Deactivate a pet. Ownership and directory entries are preserved.
    /// @dev    Deactivation is a lifecycle flag only; it must not mutate owner
    ///         membership or pet existence (issue #579).
    function deactivatePet(uint256 petId) external whenNotPaused onlyPetOwner(petId) {
        Pet storage pet = pets[petId];
        require(pet.active, "KoraRegistry: pet already inactive");
        pet.active = false;
        emit PetDeactivated(petId);
    }

    /// @notice Reactivate a previously deactivated pet. Ownership and directory entries are preserved.
    /// @dev    Reactivation is a lifecycle flag only; it must not mutate owner
    ///         membership or pet existence (issue #579).
    function reactivatePet(uint256 petId) external whenNotPaused onlyPetOwner(petId) {
        Pet storage pet = pets[petId];
        require(!pet.active, "KoraRegistry: pet already active");
        pet.active = true;
        emit PetReactivated(petId);
    }

    /// @notice Initiate a transfer of pet ownership.
    function initiatePetTransfer(uint256 petId, address newOwner) external whenNotPaused onlyPetOwner(petId) {
        require(newOwner != address(0), "KoraRegistry: zero address");
        require(newOwner != msg.sender, "KoraRegistry: self transfer");
        require(pets[petId].active, "KoraRegistry: pet inactive");
        pets[petId].pendingOwner = newOwner;
        emit PetTransferInitiated(petId, msg.sender, newOwner);
    }

    /// @notice Accept a pending pet transfer.
    function acceptPetTransfer(uint256 petId) external whenNotPaused {
        Pet storage pet = pets[petId];
        require(pet.pendingOwner == msg.sender, "KoraRegistry: caller is not pending owner");
        address previousOwner = pet.owner;
        pet.owner = msg.sender;
        pet.pendingOwner = address(0);

        uint256[] storage oldList = _ownerPets[previousOwner];
        for (uint256 i = 0; i < oldList.length; i++) {
            if (oldList[i] == petId) {
                oldList[i] = oldList[oldList.length - 1];
                oldList.pop();
                break;
            }
        }
        _ownerPets[msg.sender].push(petId);
        emit PetTransferAccepted(petId, previousOwner, msg.sender);
    }

    /// @notice Cancel a pending pet transfer.
    function cancelPetTransfer(uint256 petId) external whenNotPaused onlyPetOwner(petId) {
        require(pets[petId].pendingOwner != address(0), "KoraRegistry: no pending transfer");
        address pending = pets[petId].pendingOwner;
        pets[petId].pendingOwner = address(0);
        emit PetTransferCancelled(petId, msg.sender, pending);
    }

    /// @notice Total number of pets registered.
    function petCount() external view returns (uint256) {
        return _petCounter;
    }

    /// @notice Full list of pet IDs owned by an address.
    function getOwnerPets(address owner) external view returns (uint256[] memory) {
        return _ownerPets[owner];
    }

    /// @notice Paginated list of pet IDs owned by an address.
    function getOwnerPetsPaged(address owner, uint256 offset, uint256 limit) external view returns (uint256[] memory) {
        require(limit <= MAX_PAGE_LIMIT, "KoraRegistry: limit too high");
        uint256[] storage list = _ownerPets[owner];
        uint256 total = list.length;
        if (offset >= total) return new uint256[](0);
        uint256 end = offset + limit;
        if (end > total) end = total;
        uint256[] memory result = new uint256[](end - offset);
        for (uint256 i = offset; i < end; i++) {
            result[i - offset] = list[i];
        }
        return result;
    }

    // -------------------------------------------------------------------------
    // Medical records
    // -------------------------------------------------------------------------

    /// @notice Add a medical record for a pet.
    function addMedicalRecord(
        uint256 petId,
        RecordType recordType,
        string calldata diagnosis,
        string calldata treatment,
        string calldata notes
    ) external whenNotPaused returns (uint256) {
        require(pets[petId].owner != address(0), "KoraRegistry: pet not found");
        require(pets[petId].active, "KoraRegistry: pet inactive");
        Vet storage vet = vets[msg.sender];
        require(vet.vetAddress != address(0) && vet.isVerified && !vet.isRevoked, "KoraRegistry: not an active vet");
        require(bytes(diagnosis).length <= MAX_LONG_LEN, "KoraRegistry: diagnosis too long");
        require(bytes(treatment).length <= MAX_LONG_LEN, "KoraRegistry: treatment too long");
        require(bytes(notes).length <= MAX_LONG_LEN, "KoraRegistry: notes too long");

        uint256 recordId = ++_recordCounter;
        _petRecords[petId].push(MedicalRecord({
            recordId: recordId,
            petId: petId,
            vet: msg.sender,
            recordType: recordType,
            diagnosis: diagnosis,
            treatment: treatment,
            notes: notes,
            timestamp: block.timestamp
        }));
        _recordPet[recordId] = petId;
        _recordIndex[recordId] = _petRecords[petId].length - 1;
        emit MedicalRecordAdded(petId, recordId, msg.sender);
        return recordId;
    }

    /// @notice Correct an existing medical record.
    function correctMedicalRecord(
        uint256 recordId,
        string calldata newDiagnosis,
        string calldata newTreatment,
        string calldata newNotes
    ) external whenNotPaused {
        uint256 petId = _recordPet[recordId];
        require(petId != 0, "KoraRegistry: record not found");
        MedicalRecord storage rec = _petRecords[petId][_recordIndex[recordId]];
        require(rec.vet == msg.sender, "KoraRegistry: caller is not record author");
        require(bytes(newDiagnosis).length <= MAX_LONG_LEN, "KoraRegistry: diagnosis too long");
        require(bytes(newTreatment).length <= MAX_LONG_LEN, "KoraRegistry: treatment too long");
        require(bytes(newNotes).length <= MAX_LONG_LEN, "KoraRegistry: notes too long");

        string memory originalDiagnosis = rec.diagnosis;
        string memory originalTreatment = rec.treatment;
        string memory originalNotes = rec.notes;

        rec.diagnosis = newDiagnosis;
        rec.treatment = newTreatment;
        rec.notes = newNotes;

        emit MedicalRecordCorrected(
            recordId,
            petId,
            msg.sender,
            originalDiagnosis,
            originalTreatment,
            originalNotes,
            newDiagnosis,
            newTreatment,
            newNotes
        );
    }

    /// @notice Total number of medical records for a pet.
    function getPetRecordCount(uint256 petId) external view returns (uint256) {
        return _petRecords[petId].length;
    }

    /// @notice Paginated list of medical records for a pet.
    function getPetRecords(uint256 petId, uint256 offset, uint256 limit) external view returns (MedicalRecord[] memory) {
        require(limit <= MAX_PAGE_LIMIT, "KoraRegistry: limit too high");
        MedicalRecord[] storage list = _petRecords[petId];
        uint256 total = list.length;
        if (offset >= total) return new MedicalRecord[](0);
        uint256 end = offset + limit;
        if (end > total) end = total;
        MedicalRecord[] memory result = new MedicalRecord[](end - offset);
        for (uint256 i = offset; i < end; i++) {
            result[i - offset] = list[i];
        }
        return result;
    }

    /// @notice Paginated list of medical records for a pet filtered by type.
    function getPetRecordsByType(
        uint256 petId,
        RecordType recordType,
        uint256 offset,
        uint256 limit
    ) external view returns (MedicalRecord[] memory) {
        require(limit <= MAX_PAGE_SIZE, "KoraRegistry: limit too high");
        MedicalRecord[] storage list = _petRecords[petId];
        uint256 total = list.length;
        if (offset >= total) return new MedicalRecord[](0);
        uint256 end = offset + limit;
        if (end > total) end = total;
        uint256 count = 0;
        for (uint256 i = offset; i < end; i++) {
            if (list[i].recordType == recordType) count++;
        }
        MedicalRecord[] memory result = new MedicalRecord[](count);
        uint256 j = 0;
        for (uint256 i = offset; i < end; i++) {
            if (list[i].recordType == recordType) {
                result[j++] = list[i];
            }
        }
        return result;
    }

    /// @notice Medical records for a pet within a timestamp range.
    function getPetRecordsByDateRange(
        uint256 petId,
        uint256 fromTimestamp,
        uint256 toTimestamp,
        uint256 limit
    ) external view returns (MedicalRecord[] memory) {
        require(fromTimestamp <= toTimestamp, "KoraRegistry: invalid range");
        if (limit == 0 || limit > MAX_QUERY_LIMIT) limit = MAX_QUERY_LIMIT;
        MedicalRecord[] storage list = _petRecords[petId];
        uint256 total = list.length;
        uint256 count = 0;
        for (uint256 i = 0; i < total && count < limit; i++) {
            if (list[i].timestamp >= fromTimestamp && list[i].timestamp <= toTimestamp) count++;
        }
        MedicalRecord[] memory result = new MedicalRecord[](count);
        uint256 j = 0;
        for (uint256 i = 0; i < total && j < count; i++) {
            if (list[i].timestamp >= fromTimestamp && list[i].timestamp <= toTimestamp) {
                result[j++] = list[i];
            }
        }
        return result;
    }
}
