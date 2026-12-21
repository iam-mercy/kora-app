const { expect } = require("chai");
const { ethers, network } = require("hardhat");

describe("KoraRegistry", function () {
  let registry;
  let admin, owner, other, vet;

  const PET = { name: "Rex", species: "Dog", breed: "Labrador", birthday: "2020-01-01" };

  beforeEach(async function () {
    [admin, owner, other, vet] = await ethers.getSigners();
    const Factory = await ethers.getContractFactory("KoraRegistry");
    registry = await Factory.deploy();

    // Register and verify a vet
    await registry.connect(vet).registerVet("LIC-001", "General Practice");
    await registry.connect(admin).verifyVet(vet.address);
  });

  // ---------------------------------------------------------------------------
  // Helpers
  // ---------------------------------------------------------------------------
  async function registerPet(signer = owner) {
    const tx = await registry.connect(signer).registerPet(
      PET.name, PET.species, PET.breed, PET.birthday
    );
    const receipt = await tx.wait();
    const event = receipt.logs.find(
      l => l.fragment && l.fragment.name === "PetRegistered"
    );
    return event.args.petId;
  }

  // ---------------------------------------------------------------------------
  // Issue #922 — medical record type / category
  // ---------------------------------------------------------------------------
  describe("#922 — getPetRecordsByType", function () {
    // RecordType { Checkup, Vaccination, Surgery, LabResult, Other }
    const Vaccination = 1;
    const Surgery = 2;
    let petId;

    beforeEach(async function () {
      petId = await registerPet();
      await registry.connect(vet).addMedicalRecord(petId, Vaccination, "rabies", "shot", "");
      await registry.connect(vet).addMedicalRecord(petId, Surgery, "fracture", "cast", "");
      await registry.connect(vet).addMedicalRecord(petId, Vaccination, "parvo", "shot", "");
    });

    it("stores the record type on the record", async function () {
      const records = await registry.getPetRecords(petId);
      expect(records[0].recordType).to.equal(Vaccination);
      expect(records[1].recordType).to.equal(Surgery);
    });

    it("returns only records matching the requested type", async function () {
      const vaccinations = await registry.getPetRecordsByType(petId, Vaccination);
      expect(vaccinations.length).to.equal(2);
      expect(vaccinations.every(r => Number(r.recordType) === Vaccination)).to.equal(true);

      const surgeries = await registry.getPetRecordsByType(petId, Surgery);
      expect(surgeries.length).to.equal(1);
    });

    it("returns an empty array when no records match the type", async function () {
      const labResults = await registry.getPetRecordsByType(petId, 3); // LabResult
      expect(labResults.length).to.equal(0);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #923 — getPetRecordsByDateRange
  // ---------------------------------------------------------------------------
  describe("#923 — getPetRecordsByDateRange", function () {
    let petId, t0, t1, t2;

    beforeEach(async function () {
      petId = await registerPet();
      const base = (await ethers.provider.getBlock("latest")).timestamp;
      t0 = base + 1000;
      t1 = base + 2000;
      t2 = base + 3000;
      for (const ts of [t0, t1, t2]) {
        await network.provider.send("evm_setNextBlockTimestamp", [ts]);
        await registry.connect(vet).addMedicalRecord(petId, 0, "diag", "treat", "");
      }
    });

    it("returns all record IDs for a full-history range", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, 0, t2);
      expect(ids.length).to.equal(3);
    });

    it("returns only the records inside a partial-overlap range", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t1, t1);
      expect(ids.length).to.equal(1);
      expect(ids[0]).to.equal(2); // second record added
    });

    it("returns an empty array for a range with no records", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t2 + 1000, t2 + 2000);
      expect(ids.length).to.equal(0);
    });

    it("bounds results when limit parameter is provided", async function () {
      const ids = await registry["getPetRecordsByDateRange(uint256,uint256,uint256,uint256)"](petId, 0, t2, 2);
      expect(ids.length).to.equal(2);
      expect(ids[0]).to.equal(1);
      expect(ids[1]).to.equal(2);
    });

    it("returns empty array when limit is 0", async function () {
      const ids = await registry["getPetRecordsByDateRange(uint256,uint256,uint256,uint256)"](petId, 0, t2, 0);
      expect(ids.length).to.equal(0);
    });
  });

  // Issue #924 — core flows & access-control revert paths
  // ---------------------------------------------------------------------------
  describe("#924 — vet management", function () {
    it("registers a vet and emits VetRegistered", async function () {
      await expect(registry.connect(other).registerVet("LIC-XYZ", "General Practice"))
        .to.emit(registry, "VetRegistered")
        .withArgs(other.address, "LIC-XYZ");
      const v = await registry.vets(other.address);
      expect(v.licenseNumber).to.equal("LIC-XYZ");
      expect(v.isVerified).to.equal(false);
    });

    it("reverts registering with an empty license number", async function () {
      await expect(registry.connect(other).registerVet("", "General Practice"))
        .to.be.revertedWith("KoraRegistry: empty licenseNumber");
    });

    it("reverts registering with a license number exceeding 64 characters", async function () {
      await expect(registry.connect(other).registerVet("A".repeat(65), "General Practice"))
        .to.be.revertedWith("KoraRegistry: invalid license length");
    });

    it("reverts registering with a 500-byte license number", async function () {
      await expect(registry.connect(other).registerVet("A".repeat(500), "General Practice"))
        .to.be.revertedWith("KoraRegistry: invalid license length");
    });

    it("reverts registering with a specialization exceeding 128 characters", async function () {
      await expect(registry.connect(other).registerVet("LIC-VALID", "A".repeat(129)))
        .to.be.revertedWith("KoraRegistry: invalid specialization length");
    });

    it("accepts license numbers up to 64 chars and specialization up to 128 chars", async function () {
      const maxLic = "L".repeat(64);
      const maxSpec = "S".repeat(128);
      await expect(registry.connect(other).registerVet(maxLic, maxSpec))
        .to.emit(registry, "VetRegistered")
        .withArgs(other.address, maxLic);
      const v = await registry.vets(other.address);
      expect(v.licenseNumber).to.equal(maxLic);
      expect(v.specialization).to.equal(maxSpec);
    });

    it("admin verifies a vet and emits VetVerified", async function () {
      await registry.connect(other).registerVet("LIC-XYZ", "General Practice");
      await expect(registry.connect(admin).verifyVet(other.address))
        .to.emit(registry, "VetVerified")
        .withArgs(other.address);
      expect((await registry.vets(other.address)).isVerified).to.equal(true);
    });

    it("admin revokes a vet (verified flag cleared)", async function () {
      await registry.connect(admin).revokeVet(vet.address);
      const v = await registry.vets(vet.address);
      expect(v.isVerified).to.equal(false);
      expect(v.isRevoked).to.equal(true);
    });

    it("verifyVet reverts for a revoked vet", async function () {
      await registry.connect(admin).revokeVet(vet.address);
      await expect(registry.connect(admin).verifyVet(vet.address))
        .to.be.revertedWith("KoraRegistry: vet is revoked");
    });

    it("onlyAdmin: non-admin cannot verify", async function () {
      await registry.connect(other).registerVet("LIC-XYZ", "General Practice");
      await expect(registry.connect(other).verifyVet(other.address))
        .to.be.revertedWith("KoraRegistry: not admin");
    });

    it("onlyAdmin: non-admin cannot revoke", async function () {
      await expect(registry.connect(other).revokeVet(vet.address))
        .to.be.revertedWith("KoraRegistry: not admin");
    });
  });

  describe("#924 — pet management", function () {
    it("registers a pet owned by the caller and marked active", async function () {
      const petId = await registerPet();
      const pet = await registry.pets(petId);
      expect(pet.owner).to.equal(owner.address);
      expect(pet.active).to.equal(true);
      expect(await registry.getPetsByOwner(owner.address)).to.deep.equal([petId]);
    });

    it("requires recipient acceptance before transferring a pet", async function () {
      const petId = await registerPet();
      await expect(registry.connect(owner).initiatePetTransfer(petId, other.address))
        .to.emit(registry, "PetTransferInitiated")
        .withArgs(petId, owner.address, other.address);
      expect((await registry.pets(petId)).owner).to.equal(owner.address);
      await expect(registry.connect(other).acceptPetTransfer(petId))
        .to.emit(registry, "PetTransferAccepted")
        .withArgs(petId, owner.address, other.address);
      expect((await registry.pets(petId)).owner).to.equal(other.address);
    });

    it("initiatePetTransfer reverts on the zero address", async function () {
      const petId = await registerPet();
      await expect(registry.connect(owner).initiatePetTransfer(petId, ethers.ZeroAddress))
        .to.be.revertedWith("KoraRegistry: zero address");
    });

    it("onlyPetOwner: non-owner cannot transfer", async function () {
      const petId = await registerPet();
      await expect(registry.connect(other).initiatePetTransfer(petId, admin.address))
        .to.be.revertedWith("KoraRegistry: not pet owner");
    });

    it("allows the owner to cancel a pending transfer", async function () {
      const petId = await registerPet();
      await registry.connect(owner).initiatePetTransfer(petId, other.address);
      await expect(registry.connect(owner).cancelPetTransfer(petId))
        .to.emit(registry, "PetTransferCancelled")
        .withArgs(petId, owner.address, other.address);
      expect((await registry.pets(petId)).pendingOwner).to.equal(ethers.ZeroAddress);
    });

    it("onlyPetOwner: non-owner cannot deactivate", async function () {
      const petId = await registerPet();
      await expect(registry.connect(other).deactivatePet(petId))
        .to.be.revertedWith("KoraRegistry: not pet owner");
    });
  });

  describe("#924 — medical records", function () {
    it("a verified vet adds a record which is stored and emitted", async function () {
      const petId = await registerPet();
      await expect(registry.connect(vet).addMedicalRecord(petId, 0, "flu", "rest", "note"))
        .to.emit(registry, "MedicalRecordAdded")
        .withArgs(petId, 1, vet.address);
      const records = await registry.getPetRecords(petId);
      expect(records.length).to.equal(1);
      expect(records[0].diagnosis).to.equal("flu");
      expect(records[0].vet).to.equal(vet.address);
    });

    it("onlyVerifiedVet: an unregistered address cannot add a record", async function () {
      const petId = await registerPet();
      await expect(registry.connect(other).addMedicalRecord(petId, 0, "flu", "rest", ""))
        .to.be.revertedWith("KoraRegistry: not a verified vet");
    });

    it("onlyVerifiedVet: a registered but unverified vet cannot add a record", async function () {
      const petId = await registerPet();
      await registry.connect(other).registerVet("LIC-UNVERIFIED", "General Practice");
      await expect(registry.connect(other).addMedicalRecord(petId, 0, "flu", "rest", ""))
        .to.be.revertedWith("KoraRegistry: not a verified vet");
    });

    it("reverts adding a record for an inactive pet", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      await expect(registry.connect(vet).addMedicalRecord(petId, 0, "flu", "rest", ""))
        .to.be.revertedWith("KoraRegistry: pet inactive");
    });

    it("reverts adding a record for a non-existent pet", async function () {
      await expect(registry.connect(vet).addMedicalRecord(999999, 0, "flu", "rest", ""))
        .to.be.revertedWith("KoraRegistry: pet does not exist");
    });
  });

  // ---------------------------------------------------------------------------
  // Wave 9 Issue #119 (#124) — Prevent orphan medical records
  // ---------------------------------------------------------------------------
  describe("Wave 9 Issue #119 (#124) — Prevent orphan medical records", function () {
    it("reverts with 'KoraRegistry: pet does not exist' when petId does not exist", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(999999, 0, "routine checkup", "all good", "healthy")
      ).to.be.revertedWith("KoraRegistry: pet does not exist");
    });

    it("reverts when adding record to deactivated pet", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "routine checkup", "all good", "healthy")
      ).to.be.revertedWith("KoraRegistry: pet inactive");
    });

    it("successfully creates and links medical record for existing active pet", async function () {
      const petId = await registerPet();
      const tx = await registry.connect(vet).addMedicalRecord(
        petId, 1, "rabies vaccination", "injected 1ml", "annual booster"
      );
      const receipt = await tx.wait();
      const event = receipt.logs.find(
        l => l.fragment && l.fragment.name === "MedicalRecordAdded"
      );
      expect(event).to.not.be.undefined;
      const recordId = event.args.recordId;

      const records = await registry.getPetRecords(petId);
      expect(records.length).to.equal(1);
      expect(records[0].recordId).to.equal(recordId);
      expect(records[0].petId).to.equal(petId);
      expect(records[0].diagnosis).to.equal("rabies vaccination");
      expect(records[0].vet).to.equal(vet.address);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #916 — VetRevoked event
  // ---------------------------------------------------------------------------
  describe("#916 — emit VetRevoked on revokeVet", function () {
    it("emits VetRevoked with the correct vet address", async function () {
      await expect(registry.connect(admin).revokeVet(vet.address))
        .to.emit(registry, "VetRevoked")
        .withArgs(vet.address);
    });

    it("revoked vet cannot add medical records", async function () {
      const petId = await registerPet();
      await registry.connect(admin).revokeVet(vet.address);
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "flu", "rest", "")
      ).to.be.revertedWith("KoraRegistry: not a verified vet");
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #916 — PetDeactivated event
  // ---------------------------------------------------------------------------
  describe("#916 — emit PetDeactivated on deactivatePet", function () {
    it("emits PetDeactivated with the correct petId", async function () {
      const petId = await registerPet();
      await expect(registry.connect(owner).deactivatePet(petId))
        .to.emit(registry, "PetDeactivated")
        .withArgs(petId);
    });

    it("deactivated pet has active == false", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      const pet = await registry.pets(petId);
      expect(pet.active).to.equal(false);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #917 — reactivatePet
  // ---------------------------------------------------------------------------
  describe("#917 — reactivatePet", function () {
    it("deactivate-then-reactivate restores active state and emits PetReactivated", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      await expect(registry.connect(owner).reactivatePet(petId))
        .to.emit(registry, "PetReactivated")
        .withArgs(petId);
      const pet = await registry.pets(petId);
      expect(pet.active).to.equal(true);
    });

    it("reverts if pet is already active", async function () {
      const petId = await registerPet();
      await expect(registry.connect(owner).reactivatePet(petId))
        .to.be.revertedWith("KoraRegistry: already active");
    });

    it("only pet owner can reactivate", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      await expect(registry.connect(other).reactivatePet(petId))
        .to.be.revertedWith("KoraRegistry: not pet owner");
    });

    it("reverts with 'KoraRegistry: pet does not exist' for a non-existent petId", async function () {
      await expect(registry.connect(owner).reactivatePet(999999))
        .to.be.revertedWith("KoraRegistry: pet does not exist");
    });
  });

  // ---------------------------------------------------------------------------
  // Wave 9 Issue #118 (#123) — Validate pet existence in deactivatePet and reactivatePet
  // ---------------------------------------------------------------------------
  describe("Wave 9 Issue #118 (#123) — Validate pet existence in deactivatePet and reactivatePet", function () {
    it("deactivatePet reverts with 'KoraRegistry: pet does not exist' when petId does not exist", async function () {
      await expect(registry.connect(owner).deactivatePet(999999))
        .to.be.revertedWith("KoraRegistry: pet does not exist");
    });

    it("reactivatePet reverts with 'KoraRegistry: pet does not exist' when petId does not exist", async function () {
      await expect(registry.connect(owner).reactivatePet(999999))
        .to.be.revertedWith("KoraRegistry: pet does not exist");
    });

    it("initiatePetTransfer reverts with 'KoraRegistry: pet does not exist' when petId does not exist", async function () {
      await expect(registry.connect(owner).initiatePetTransfer(999999, other.address))
        .to.be.revertedWith("KoraRegistry: pet does not exist");
    });

    it("cancelPetTransfer reverts with 'KoraRegistry: pet does not exist' when petId does not exist", async function () {
      await expect(registry.connect(owner).cancelPetTransfer(999999))
        .to.be.revertedWith("KoraRegistry: pet does not exist");
    });

    it("existing pets deactivate and reactivate normally", async function () {
      const petId = await registerPet();
      await expect(registry.connect(owner).deactivatePet(petId))
        .to.emit(registry, "PetDeactivated")
        .withArgs(petId);
      expect((await registry.pets(petId)).active).to.equal(false);

      await expect(registry.connect(owner).reactivatePet(petId))
        .to.emit(registry, "PetReactivated")
        .withArgs(petId);
      expect((await registry.pets(petId)).active).to.equal(true);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #918 — getPetsByOwnerPaged
  // ---------------------------------------------------------------------------
  describe("#918 — getPetsByOwnerPaged", function () {
    beforeEach(async function () {
      // Register 5 pets for owner
      for (let i = 0; i < 5; i++) {
        await registry.connect(owner).registerPet(
          `Pet${i}`, "Dog", "Mix", "2021-01-01"
        );
      }
    });

    it("returns correct page in the middle", async function () {
      const page = await registry.getPetsByOwnerPaged(owner.address, 1, 2);
      expect(page.length).to.equal(2);
    });

    it("returns partial last page", async function () {
      const page = await registry.getPetsByOwnerPaged(owner.address, 4, 10);
      expect(page.length).to.equal(1);
    });

    it("returns empty array when offset >= total", async function () {
      const page = await registry.getPetsByOwnerPaged(owner.address, 10, 3);
      expect(page.length).to.equal(0);
    });

    it("returns empty array when limit == 0", async function () {
      const page = await registry.getPetsByOwnerPaged(owner.address, 0, 0);
      expect(page.length).to.equal(0);
    });

    it("returns empty for address with no pets", async function () {
      const page = await registry.getPetsByOwnerPaged(other.address, 0, 10);
      expect(page.length).to.equal(0);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #918 — getPetRecordsPaged
  // ---------------------------------------------------------------------------
  describe("#918 — getPetRecordsPaged", function () {
    let petId;

    beforeEach(async function () {
      petId = await registerPet();
      // Add 5 records
      for (let i = 0; i < 5; i++) {
        await registry.connect(vet).addMedicalRecord(
          petId, 0, `Diag${i}`, `Treat${i}`, ""
        );
      }
    });

    it("returns correct page in the middle", async function () {
      const page = await registry.getPetRecordsPaged(petId, 1, 2);
      expect(page.length).to.equal(2);
    });

    it("returns partial last page", async function () {
      const page = await registry.getPetRecordsPaged(petId, 4, 10);
      expect(page.length).to.equal(1);
    });

    it("returns empty array when offset >= total", async function () {
      const page = await registry.getPetRecordsPaged(petId, 10, 3);
      expect(page.length).to.equal(0);
    });

    it("returns empty array when limit == 0", async function () {
      const page = await registry.getPetRecordsPaged(petId, 0, 0);
      expect(page.length).to.equal(0);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #914 — transferPet removes petId from previous owner's _ownerPets
  // ---------------------------------------------------------------------------
  describe("#914 — transferPet removes stale _ownerPets entry", function () {
    it("pet no longer appears in previous owner's getPetsByOwner after transfer", async function () {
      const petId = await registerPet();

      await registry.connect(owner).initiatePetTransfer(petId, other.address);
      await registry.connect(other).acceptPetTransfer(petId);

      const fromPets = await registry.getPetsByOwner(owner.address);
      expect(fromPets.map(id => id.toString())).to.not.include(petId.toString());

      const toPets = await registry.getPetsByOwner(other.address);
      expect(toPets.map(id => id.toString())).to.include(petId.toString());
    });

    it("multiple transfers leave no stale entries in intermediate owners", async function () {
      const petId = await registerPet();

      await registry.connect(owner).initiatePetTransfer(petId, other.address);
      await registry.connect(other).acceptPetTransfer(petId);
      await registry.connect(other).initiatePetTransfer(petId, admin.address);
      await registry.connect(admin).acceptPetTransfer(petId);

      const ownerPets = await registry.getPetsByOwner(owner.address);
      const otherPets = await registry.getPetsByOwner(other.address);
      const adminPets = await registry.getPetsByOwner(admin.address);

      expect(ownerPets.map(id => id.toString())).to.not.include(petId.toString());
      expect(otherPets.map(id => id.toString())).to.not.include(petId.toString());
      expect(adminPets.map(id => id.toString())).to.include(petId.toString());
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #919 — registerPet input length validation
  // ---------------------------------------------------------------------------
  describe("#919 — registerPet string validation", function () {
    const long65 = "a".repeat(65);

    it("accepts fields at exactly MAX_SHORT_LEN (64)", async function () {
      const s64 = "a".repeat(64);
      await expect(
        registry.connect(owner).registerPet(s64, s64, s64, s64)
      ).to.not.be.reverted;
    });

    it("rejects empty name", async function () {
      await expect(
        registry.connect(owner).registerPet("", "Dog", "Mix", "2020-01-01")
      ).to.be.revertedWith("KoraRegistry: invalid name length");
    });

    it("rejects name over 64 chars", async function () {
      await expect(
        registry.connect(owner).registerPet(long65, "Dog", "Mix", "2020-01-01")
      ).to.be.revertedWith("KoraRegistry: invalid name length");
    });

    it("rejects empty species", async function () {
      await expect(
        registry.connect(owner).registerPet("Rex", "", "Mix", "2020-01-01")
      ).to.be.revertedWith("KoraRegistry: invalid species length");
    });

    it("rejects species over 64 chars", async function () {
      await expect(
        registry.connect(owner).registerPet("Rex", long65, "Mix", "2020-01-01")
      ).to.be.revertedWith("KoraRegistry: invalid species length");
    });

    it("rejects empty breed", async function () {
      await expect(
        registry.connect(owner).registerPet("Rex", "Dog", "", "2020-01-01")
      ).to.be.revertedWith("KoraRegistry: invalid breed length");
    });

    it("rejects breed over 64 chars", async function () {
      await expect(
        registry.connect(owner).registerPet("Rex", "Dog", long65, "2020-01-01")
      ).to.be.revertedWith("KoraRegistry: invalid breed length");
    });

    it("rejects empty birthday", async function () {
      await expect(
        registry.connect(owner).registerPet("Rex", "Dog", "Mix", "")
      ).to.be.revertedWith("KoraRegistry: invalid birthday length");
    });

    it("rejects birthday over 64 chars", async function () {
      await expect(
        registry.connect(owner).registerPet("Rex", "Dog", "Mix", long65)
      ).to.be.revertedWith("KoraRegistry: invalid birthday length");
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #919 — addMedicalRecord input length validation
  // ---------------------------------------------------------------------------
  describe("#919 — addMedicalRecord string validation", function () {
    let petId;
    const long1001 = "a".repeat(1001);
    const ok1000 = "a".repeat(1000);

    beforeEach(async function () {
      petId = await registerPet();
    });

    it("accepts fields at exactly MAX_LONG_LEN (1000)", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, ok1000, ok1000, ok1000)
      ).to.not.be.reverted;
    });

    it("accepts empty notes (notes is optional)", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "flu", "rest", "")
      ).to.not.be.reverted;
    });

    it("rejects empty diagnosis", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "", "rest", "")
      ).to.be.revertedWith("KoraRegistry: invalid diagnosis length");
    });

    it("rejects diagnosis over 1000 chars", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, long1001, "rest", "")
      ).to.be.revertedWith("KoraRegistry: invalid diagnosis length");
    });

    it("rejects empty treatment", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "flu", "", "")
      ).to.be.revertedWith("KoraRegistry: invalid treatment length");
    });

    it("rejects treatment over 1000 chars", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "flu", long1001, "")
      ).to.be.revertedWith("KoraRegistry: invalid treatment length");
    });

    it("rejects notes over 1000 chars", async function () {
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "flu", "rest", long1001)
      ).to.be.revertedWith("KoraRegistry: notes too long");
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #927 — case-insensitive vet license uniqueness
  // ---------------------------------------------------------------------------
  describe("#927 — case-insensitive license uniqueness", function () {
    it("rejects a different-case duplicate of an existing license from another address", async function () {
      await expect(registry.connect(other).registerVet("lic-001", "Surgery"))
        .to.be.revertedWith("KoraRegistry: license already registered");
    });

    it("rejects an exact-case duplicate from another address", async function () {
      await expect(registry.connect(other).registerVet("LIC-001", "Surgery"))
        .to.be.revertedWith("KoraRegistry: license already registered");
    });

    it("preserves the originally-submitted casing on the Vet struct", async function () {
      await registry.connect(other).registerVet("AbC123", "Dermatology");
      const v = await registry.vets(other.address);
      expect(v.licenseNumber).to.equal("AbC123");
    });

    it("allows the same address to re-register with a new license, freeing the old one", async function () {
      await registry.connect(vet).registerVet("LIC-999", "General Practice");
      await registry.connect(other).registerVet("lic-001", "Surgery");
      const v = await registry.vets(other.address);
      expect(v.licenseNumber).to.equal("lic-001");
    });

    it("allows distinct license numbers from different addresses", async function () {
      await expect(registry.connect(other).registerVet("LIC-002", "Surgery"))
        .to.not.be.reverted;
    });
  });

  // Issue — correctMedicalRecord
  // ---------------------------------------------------------------------------
  describe("correctMedicalRecord", function () {
    let petId;
    let recordId;

    beforeEach(async function () {
      petId = await registerPet();
      // vet adds the initial record
      const tx = await registry.connect(vet).addMedicalRecord(
        petId, 0, "Initial diagnosis", "Initial treatment", "Initial notes"
      );
      const receipt = await tx.wait();
      const event = receipt.logs.find(
        l => l.fragment && l.fragment.name === "MedicalRecordAdded"
      );
      recordId = event.args.recordId;
    });

    // --- authorised corrections ---

    it("original vet can correct the record and state is updated", async function () {
      await registry.connect(vet).correctMedicalRecord(
        recordId, "Corrected diagnosis", "Corrected treatment", "Corrected notes"
      );
      const records = await registry.getPetRecords(petId);
      expect(records[0].diagnosis).to.equal("Corrected diagnosis");
      expect(records[0].treatment).to.equal("Corrected treatment");
      expect(records[0].notes).to.equal("Corrected notes");
    });

    it("admin can correct the record", async function () {
      await registry.connect(admin).correctMedicalRecord(
        recordId, "Admin corrected diag", "Admin corrected treat", ""
      );
      const records = await registry.getPetRecords(petId);
      expect(records[0].diagnosis).to.equal("Admin corrected diag");
    });

    it("emits MedicalRecordCorrected preserving original values", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(
          recordId, "New diag", "New treat", "New notes"
        )
      )
        .to.emit(registry, "MedicalRecordCorrected")
        .withArgs(
          recordId,
          petId,
          vet.address,
          "Initial diagnosis",
          "Initial treatment",
          "Initial notes",
          "New diag",
          "New treat",
          "New notes"
        );
    });

    it("admin correction emits MedicalRecordCorrected with admin as correctedBy", async function () {
      await expect(
        registry.connect(admin).correctMedicalRecord(
          recordId, "Admin diag", "Admin treat", ""
        )
      )
        .to.emit(registry, "MedicalRecordCorrected")
        .withArgs(
          recordId,
          petId,
          admin.address,
          "Initial diagnosis",
          "Initial treatment",
          "Initial notes",
          "Admin diag",
          "Admin treat",
          ""
        );
    });

    it("preserves original authorship and creation time on correction by vet", async function () {
      const before = await registry.getPetRecords(petId);
      const originalRecordId = before[0].recordId;
      const originalPetId = before[0].petId;
      const originalVet = before[0].vet;
      const originalRecordType = before[0].recordType;
      const originalTimestamp = before[0].timestamp;

      await registry.connect(vet).correctMedicalRecord(
        recordId, "Corrected diagnosis", "Corrected treatment", "Corrected notes"
      );

      const after = await registry.getPetRecords(petId);
      expect(after[0].recordId).to.equal(originalRecordId);
      expect(after[0].petId).to.equal(originalPetId);
      expect(after[0].vet).to.equal(originalVet);
      expect(after[0].recordType).to.equal(originalRecordType);
      expect(after[0].timestamp).to.equal(originalTimestamp);
    });

    it("preserves original authorship and creation time on correction by admin", async function () {
      const before = await registry.getPetRecords(petId);
      const originalRecordId = before[0].recordId;
      const originalPetId = before[0].petId;
      const originalVet = before[0].vet;
      const originalRecordType = before[0].recordType;
      const originalTimestamp = before[0].timestamp;

      await registry.connect(admin).correctMedicalRecord(
        recordId, "Admin corrected diag", "Admin corrected treat", ""
      );

      const after = await registry.getPetRecords(petId);
      expect(after[0].recordId).to.equal(originalRecordId);
      expect(after[0].petId).to.equal(originalPetId);
      expect(after[0].vet).to.equal(originalVet);
      expect(after[0].recordType).to.equal(originalRecordType);
      expect(after[0].timestamp).to.equal(originalTimestamp);
    });

    it("blocks correction while paused and resumes after unpause", async function () {
      await registry.connect(admin).pause();
      await expect(
        registry.connect(vet).correctMedicalRecord(
          recordId, "Paused diag", "Paused treat", ""
        )
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");

      await registry.connect(admin).unpause();
      await expect(
        registry.connect(vet).correctMedicalRecord(
          recordId, "Unpaused diag", "Unpaused treat", ""
        )
      ).to.not.be.reverted;
    });

    it("allows empty notes in correction (notes is optional)", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(
          recordId, "Diag", "Treat", ""
        )
      ).to.not.be.reverted;
      const records = await registry.getPetRecords(petId);
      expect(records[0].notes).to.equal("");
    });

    it("accepts fields at exactly MAX_LONG_LEN (1000 chars)", async function () {
      const s1000 = "a".repeat(1000);
      await expect(
        registry.connect(vet).correctMedicalRecord(recordId, s1000, s1000, s1000)
      ).to.not.be.reverted;
    });

    // --- unauthorised corrections ---

    it("reverts when called by a different verified vet (not the original)", async function () {
      const [, , , , vet2] = await ethers.getSigners();
      await registry.connect(vet2).registerVet("LIC-002", "Surgery");
      await registry.connect(admin).verifyVet(vet2.address);

      await expect(
        registry.connect(vet2).correctMedicalRecord(
          recordId, "Hack diag", "Hack treat", ""
        )
      ).to.be.revertedWith("KoraRegistry: not authorised to correct record");
    });

    it("reverts when called by the pet owner (not vet or admin)", async function () {
      await expect(
        registry.connect(owner).correctMedicalRecord(
          recordId, "Owner diag", "Owner treat", ""
        )
      ).to.be.revertedWith("KoraRegistry: not authorised to correct record");
    });

    it("reverts when called by an arbitrary address", async function () {
      await expect(
        registry.connect(other).correctMedicalRecord(
          recordId, "Other diag", "Other treat", ""
        )
      ).to.be.revertedWith("KoraRegistry: not authorised to correct record");
    });

    // --- input validation ---

    it("reverts on empty diagnosis", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(recordId, "", "Treat", "")
      ).to.be.revertedWith("KoraRegistry: invalid diagnosis length");
    });

    it("reverts on diagnosis over 1000 chars", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(
          recordId, "a".repeat(1001), "Treat", ""
        )
      ).to.be.revertedWith("KoraRegistry: invalid diagnosis length");
    });

    it("reverts on empty treatment", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(recordId, "Diag", "", "")
      ).to.be.revertedWith("KoraRegistry: invalid treatment length");
    });

    it("reverts on treatment over 1000 chars", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(
          recordId, "Diag", "a".repeat(1001), ""
        )
      ).to.be.revertedWith("KoraRegistry: invalid treatment length");
    });

    it("reverts on notes over 1000 chars", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(
          recordId, "Diag", "Treat", "a".repeat(1001)
        )
      ).to.be.revertedWith("KoraRegistry: notes too long");
    });

    it("reverts when recordId does not exist", async function () {
      await expect(
        registry.connect(vet).correctMedicalRecord(9999, "Diag", "Treat", "")
      ).to.be.revertedWith("KoraRegistry: record does not exist");
    });
  });

  // ---------------------------------------------------------------------------
  // Admin transfer — proposeAdmin / acceptAdmin
  // ---------------------------------------------------------------------------
  describe("transferAdmin", function () {
    it("proposes without changing admin and emits AdminTransferProposed", async function () {
      await expect(registry.connect(admin).proposeAdmin(other.address))
        .to.emit(registry, "AdminTransferProposed")
        .withArgs(admin.address, other.address);
      expect(await registry.admin()).to.equal(admin.address);
      expect(await registry.pendingAdmin()).to.equal(other.address);
    });

    it("accepts the proposal and emits AdminTransferred", async function () {
      await registry.connect(admin).proposeAdmin(other.address);
      await expect(registry.connect(other).acceptAdmin())
        .to.emit(registry, "AdminTransferred")
        .withArgs(admin.address, other.address);
      expect(await registry.admin()).to.equal(other.address);
      expect(await registry.pendingAdmin()).to.equal(ethers.ZeroAddress);
    });

    it("old admin loses onlyAdmin access after transfer", async function () {
      await registry.connect(vet).registerVet("LIC-NEW", "General Practice");
      await registry.connect(admin).proposeAdmin(other.address);
      await registry.connect(other).acceptAdmin();
      // original admin can no longer call verifyVet
      await expect(
        registry.connect(admin).verifyVet(vet.address)
      ).to.be.revertedWith("KoraRegistry: not admin");
    });

    it("new admin can exercise onlyAdmin functions", async function () {
      await registry.connect(vet).registerVet("LIC-NEW", "General Practice");
      await registry.connect(admin).proposeAdmin(other.address);
      await registry.connect(other).acceptAdmin();
      // new admin (other) can now verify vets
      await expect(
        registry.connect(other).verifyVet(vet.address)
      ).to.not.be.reverted;
    });

    it("reverts when a non-admin proposes a transfer", async function () {
      await expect(registry.connect(owner).proposeAdmin(other.address))
        .to.be.revertedWith("KoraRegistry: not admin");
    });

    it("reverts when a non-pending account accepts", async function () {
      await registry.connect(admin).proposeAdmin(other.address);
      await expect(registry.connect(owner).acceptAdmin())
        .to.be.revertedWith("KoraRegistry: not pending admin");
    });

    it("reverts when proposing the zero address", async function () {
      await expect(registry.connect(admin).proposeAdmin(ethers.ZeroAddress))
        .to.be.revertedWith("KoraRegistry: zero address");
    });

    it("overwrites a previous pending proposal", async function () {
      await registry.connect(admin).proposeAdmin(other.address);
      await registry.connect(admin).proposeAdmin(owner.address);
      await expect(registry.connect(other).acceptAdmin())
        .to.be.revertedWith("KoraRegistry: not pending admin");
      await registry.connect(owner).acceptAdmin();
      expect(await registry.admin()).to.equal(owner.address);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #928 — Pausable emergency stop
  // ---------------------------------------------------------------------------
  describe("#928 — Pausable emergency stop", function () {
    it("only admin can pause", async function () {
      await expect(registry.connect(owner).pause())
        .to.be.revertedWith("KoraRegistry: not admin");
    });

    it("only admin can unpause", async function () {
      await registry.connect(admin).pause();
      await expect(registry.connect(owner).unpause())
        .to.be.revertedWith("KoraRegistry: not admin");
    });

    it("admin can pause and paused() reflects state", async function () {
      await registry.connect(admin).pause();
      expect(await registry.paused()).to.equal(true);
    });

    it("blocks registerPet while paused", async function () {
      await registry.connect(admin).pause();
      await expect(
        registry.connect(owner).registerPet(PET.name, PET.species, PET.breed, PET.birthday)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks transferPet while paused", async function () {
      const petId = await registerPet();
      await registry.connect(admin).pause();
      await expect(
        registry.connect(owner).initiatePetTransfer(petId, other.address)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks addMedicalRecord while paused", async function () {
      const petId = await registerPet();
      await registry.connect(admin).pause();
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "flu", "rest", "")
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks registerVet while paused", async function () {
      await registry.connect(admin).pause();
      await expect(
        registry.connect(other).registerVet("LIC-002", "Surgery")
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("resumes normal operation after unpause", async function () {
      await registry.connect(admin).pause();
      await registry.connect(admin).unpause();
      expect(await registry.paused()).to.equal(false);
      await expect(
        registry.connect(owner).registerPet(PET.name, PET.species, PET.breed, PET.birthday)
      ).to.not.be.reverted;
    });

    // ── Issue #234: comprehensive pause coverage for all whenNotPaused mutators

    it("blocks verifyVet while paused", async function () {
      await registry.connect(other).registerVet("LIC-002", "Surgery");
      await registry.connect(admin).pause();
      await expect(
        registry.connect(admin).verifyVet(other.address)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks revokeVet while paused", async function () {
      await registry.connect(admin).pause();
      await expect(
        registry.connect(admin).revokeVet(vet.address)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks deactivatePet while paused", async function () {
      const petId = await registerPet();
      await registry.connect(admin).pause();
      await expect(
        registry.connect(owner).deactivatePet(petId)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks reactivatePet while paused", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      await registry.connect(admin).pause();
      await expect(
        registry.connect(owner).reactivatePet(petId)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks updateSpecialization while paused", async function () {
      await registry.connect(admin).pause();
      await expect(
        registry.connect(vet).updateSpecialization("Cardiology")
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks acceptPetTransfer while paused", async function () {
      const petId = await registerPet();
      await registry.connect(owner).initiatePetTransfer(petId, other.address);
      await registry.connect(admin).pause();
      await expect(
        registry.connect(other).acceptPetTransfer(petId)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("blocks cancelPetTransfer while paused", async function () {
      const petId = await registerPet();
      await registry.connect(owner).initiatePetTransfer(petId, other.address);
      await registry.connect(admin).pause();
      await expect(
        registry.connect(owner).cancelPetTransfer(petId)
      ).to.be.revertedWithCustomError(registry, "EnforcedPause");
    });

    it("verifyVet succeeds after unpause", async function () {
      await registry.connect(other).registerVet("LIC-002", "Surgery");
      await registry.connect(admin).pause();
      await registry.connect(admin).unpause();
      await expect(registry.connect(admin).verifyVet(other.address)).to.not.be.reverted;
      expect((await registry.vets(other.address)).isVerified).to.equal(true);
    });

    it("revokeVet succeeds after unpause", async function () {
      await registry.connect(admin).pause();
      await registry.connect(admin).unpause();
      await expect(registry.connect(admin).revokeVet(vet.address)).to.not.be.reverted;
      expect((await registry.vets(vet.address)).isRevoked).to.equal(true);
    });

    it("deactivatePet succeeds after unpause", async function () {
      const petId = await registerPet();
      await registry.connect(admin).pause();
      await registry.connect(admin).unpause();
      await expect(registry.connect(owner).deactivatePet(petId)).to.not.be.reverted;
      expect((await registry.pets(petId)).active).to.equal(false);
    });

    it("reactivatePet succeeds after unpause", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      await registry.connect(admin).pause();
      await registry.connect(admin).unpause();
      await expect(registry.connect(owner).reactivatePet(petId)).to.not.be.reverted;
      expect((await registry.pets(petId)).active).to.equal(true);
    });

    it("addMedicalRecord succeeds after unpause", async function () {
      const petId = await registerPet();
      await registry.connect(admin).pause();
      await registry.connect(admin).unpause();
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, "flu", "rest", "")
      ).to.not.be.reverted;
    });

    it("transferPet (initiate → accept) succeeds after unpause", async function () {
      const petId = await registerPet();
      await registry.connect(admin).pause();
      await registry.connect(admin).unpause();
      await registry.connect(owner).initiatePetTransfer(petId, other.address);
      await expect(registry.connect(other).acceptPetTransfer(petId)).to.not.be.reverted;
      expect((await registry.pets(petId)).owner).to.equal(other.address);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #929 — getTotalVets / isPetActive
  // ---------------------------------------------------------------------------
  describe("#929 — getTotalVets and isPetActive", function () {
    it("counts the vet registered in beforeEach", async function () {
      expect(await registry.getTotalVets()).to.equal(1);
    });

    it("increments on each new vet registration", async function () {
      await registry.connect(other).registerVet("LIC-002", "Surgery");
      expect(await registry.getTotalVets()).to.equal(2);
    });

    it("does not double-count a vet re-registering with a new license", async function () {
      await registry.connect(vet).registerVet("LIC-001-B", "Dentistry");
      expect(await registry.getTotalVets()).to.equal(1);
    });

    it("returns true for an active pet", async function () {
      const petId = await registerPet();
      expect(await registry.isPetActive(petId)).to.equal(true);
    });

    it("returns false for a deactivated pet", async function () {
      const petId = await registerPet();
      await registry.connect(owner).deactivatePet(petId);
      expect(await registry.isPetActive(petId)).to.equal(false);
    });

    it("returns false for a non-existent petId", async function () {
      expect(await registry.isPetActive(9999)).to.equal(false);
    });
  });

  // ---------------------------------------------------------------------------
  // Wave 9 Issue #121 (#126) — Vet string length validation
  // ---------------------------------------------------------------------------
  describe("Wave 9 Issue #121 (#126) — Vet string length validation", function () {
    it("rejects license numbers exceeding 64 characters", async function () {
      await expect(registry.connect(other).registerVet("A".repeat(65), "General Practice"))
        .to.be.revertedWith("KoraRegistry: invalid license length");
    });

    it("rejects 500-byte license number as specified in testing requirements", async function () {
      await expect(registry.connect(other).registerVet("A".repeat(500), "General Practice"))
        .to.be.revertedWith("KoraRegistry: invalid license length");
    });

    it("rejects specialization exceeding 128 characters in registerVet", async function () {
      await expect(registry.connect(other).registerVet("LIC-SPECIAL", "A".repeat(129)))
        .to.be.revertedWith("KoraRegistry: invalid specialization length");
    });

    it("rejects specialization exceeding 128 characters in updateSpecialization", async function () {
      await expect(registry.connect(vet).updateSpecialization("A".repeat(129)))
        .to.be.revertedWith("KoraRegistry: invalid specialization length");
    });

    it("accepts valid boundary string lengths (64-byte license, 128-byte specialization)", async function () {
      const boundaryLic = "X".repeat(64);
      const boundarySpec = "Y".repeat(128);
      await expect(registry.connect(other).registerVet(boundaryLic, boundarySpec))
        .to.emit(registry, "VetRegistered")
        .withArgs(other.address, boundaryLic);
      const v = await registry.vets(other.address);
      expect(v.licenseNumber).to.equal(boundaryLic);
      expect(v.specialization).to.equal(boundarySpec);
    });
  });

  // ---------------------------------------------------------------------------
  // Issues #223, #224, #225 — Pagination limits
  // ---------------------------------------------------------------------------

  // ---------------------------------------------------------------------------
  // Issue #233 — getPetRecordsByDateRange edge cases
  // ---------------------------------------------------------------------------
  describe("getPetRecordsByDateRange edge cases", function () {
    let petId, t0, t1, t2;

    beforeEach(async function () {
      petId = await registerPet();
      const base = (await ethers.provider.getBlock("latest")).timestamp;
      t0 = base + 1000;
      t1 = base + 2000;
      t2 = base + 3000;
      for (const ts of [t0, t1, t2]) {
        await network.provider.send("evm_setNextBlockTimestamp", [ts]);
        await registry.connect(vet).addMedicalRecord(petId, 0, "diag", "treat", "");
      }
    });

    it("includes a record whose timestamp equals the exact startDate boundary", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t0, t0);
      expect(ids.length).to.equal(1);
    });

    it("includes a record whose timestamp equals the exact endDate boundary", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t2, t2);
      expect(ids.length).to.equal(1);
    });

    it("includes records where startDate == endDate == middle timestamp (single-point range)", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t1, t1);
      expect(ids.length).to.equal(1);
    });

    it("returns empty array when range falls strictly between two records", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t0 + 1, t1 - 1);
      expect(ids.length).to.equal(0);
    });

    it("returns empty array when range is entirely before all records", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, 0, t0 - 1);
      expect(ids.length).to.equal(0);
    });

    it("returns empty array when range is entirely after all records", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t2 + 1, t2 + 9999);
      expect(ids.length).to.equal(0);
    });

    it("returns all three records when range spans [startDate=t0, endDate=t2]", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t0, t2);
      expect(ids.length).to.equal(3);
    });

    it("returns only the two records inside a partial range [t0, t1]", async function () {
      const ids = await registry.getPetRecordsByDateRange(petId, t0, t1);
      expect(ids.length).to.equal(2);
    });

    it("returns correct filtering when multiple records share the same timestamp", async function () {
      // Mine two more records at timestamps that are very close together but adjacent
      const dupTs1 = t2 + 10;
      const dupTs2 = t2 + 11;
      await network.provider.send("evm_setNextBlockTimestamp", [dupTs1]);
      await registry.connect(vet).addMedicalRecord(petId, 0, "dup1", "treat", "");
      await network.provider.send("evm_setNextBlockTimestamp", [dupTs2]);
      await registry.connect(vet).addMedicalRecord(petId, 0, "dup2", "treat", "");

      // Range exactly covering both duplicate records
      const ids = await registry.getPetRecordsByDateRange(petId, dupTs1, dupTs2);
      expect(ids.length).to.equal(2);
    });

    it("returns empty array for a pet that has no records at all", async function () {
      const petId2 = await registerPet(other);
      const ids = await registry.getPetRecordsByDateRange(petId2, 0, t2 + 99999);
      expect(ids.length).to.equal(0);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #455 — failed registrations must not consume pet IDs
  // ---------------------------------------------------------------------------
  describe("#455 — registerPet rejects do not consume IDs", function () {
    it("keeps petIds sequential and owner index clean across a rejected call", async function () {
      const petId1 = await registerPet(owner);
      expect(petId1).to.equal(1n);

      // Invalid registration: empty name must revert without allocating an ID.
      await expect(
        registry.connect(owner).registerPet("", PET.species, PET.breed, PET.birthday)
      ).to.be.revertedWith("KoraRegistry: name required");

      const petId2 = await registerPet(owner);
      expect(petId2).to.equal(2n);

      const ownerPets = await registry.getPetsByOwner(owner.address);
      expect(ownerPets.map(id => id.toString())).to.deep.equal(["1", "2"]);
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #456 — failed record additions must leave all indexes unchanged
  // ---------------------------------------------------------------------------
  describe("#456 — addMedicalRecord rejects do not corrupt indexes", function () {
    it("rejects an oversized diagnosis between two valid writes and keeps indexes consistent", async function () {
      const petId = await registerPet(owner);

      await registry.connect(vet).addMedicalRecord(petId, 0, "diag1", "treat1", "");

      const oversized = "x".repeat(1001); // MAX_LONG_LEN is 1000
      await expect(
        registry.connect(vet).addMedicalRecord(petId, 0, oversized, "treat", "")
      ).to.be.revertedWith("KoraRegistry: diagnosis too long");

      const tx = await registry.connect(vet).addMedicalRecord(petId, 0, "diag2", "treat2", "");
      const receipt = await tx.wait();
      const event = receipt.logs.find(l => l.fragment && l.fragment.name === "MedicalRecordAdded");
      const recordId2 = event.args.recordId;

      // The rejected write must not have consumed a recordId: IDs stay sequential.
      expect(recordId2).to.equal(2n);

      const count = await registry.getMedicalRecordCount(petId);
      expect(count).to.equal(2n);

      const records = await registry.getMedicalRecords(petId);
      expect(records.length).to.equal(2);
      expect(records[0].diagnosis).to.equal("diag1");
      expect(records[1].diagnosis).to.equal("diag2");

      // The correction target mapping for the second record must point at the
      // correct page slot even though a rejected write happened in between.
      await registry.connect(vet).correctMedicalRecord(recordId2, "fixed", "treat2", "");
      const recordsAfter = await registry.getMedicalRecords(petId);
      expect(recordsAfter[1].diagnosis).to.equal("fixed");
      expect(recordsAfter[0].diagnosis).to.equal("diag1");
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #454 — record IDs must remain globally unique across pets
  // ---------------------------------------------------------------------------
  describe("#454 — global recordId uniqueness across pets", function () {
    it("interleaves record creation for two pets and corrects each by its global ID", async function () {
      const petA = await registerPet(owner);
      const petB = await registerPet(other);

      const txA1 = await registry.connect(vet).addMedicalRecord(petA, 0, "A-diag1", "treat", "");
      const idA1 = (await txA1.wait()).logs.find(l => l.fragment?.name === "MedicalRecordAdded").args.recordId;

      const txB1 = await registry.connect(vet).addMedicalRecord(petB, 0, "B-diag1", "treat", "");
      const idB1 = (await txB1.wait()).logs.find(l => l.fragment?.name === "MedicalRecordAdded").args.recordId;

      const txA2 = await registry.connect(vet).addMedicalRecord(petA, 0, "A-diag2", "treat", "");
      const idA2 = (await txA2.wait()).logs.find(l => l.fragment?.name === "MedicalRecordAdded").args.recordId;

      // All four interleaved writes share one global counter, so every recordId
      // across both pets must be distinct even though each pet has its own
      // per-pet array index starting back at 0.
      const ids = [idA1, idB1, idA2].map(id => id.toString());
      expect(new Set(ids).size).to.equal(ids.length);

      // Correcting by the global recordId must only ever touch the record it
      // names, never the other pet's row at the same per-pet index.
      await registry.connect(vet).correctMedicalRecord(idB1, "B-fixed", "treat", "");

      const recordsA = await registry.getMedicalRecords(petA);
      const recordsB = await registry.getMedicalRecords(petB);
      expect(recordsA[0].diagnosis).to.equal("A-diag1");
      expect(recordsA[1].diagnosis).to.equal("A-diag2");
      expect(recordsB[0].diagnosis).to.equal("B-fixed");
    });
  });

  // ---------------------------------------------------------------------------
  // Issue #580 — registerPet birthday format convention vs on-chain acceptance
  // ---------------------------------------------------------------------------
  describe("#580 — registerPet birthday string acceptance", function () {
    it("accepts a documented YYYY-MM-DD calendar date", async function () {
      await expect(
        registry.connect(owner).registerPet("Rex", "Dog", "Labrador", "2020-01-01")
      ).to.not.be.reverted;

      const pet = await registry.pets(1);
      expect(pet.birthday).to.equal("2020-01-01");
    });

    it("accepts a non-calendar-date string within MAX_SHORT_LEN (64 bytes)", async function () {
      const altBirthday = "approx. Spring 2021";
      await expect(
        registry.connect(owner).registerPet("Milo", "Cat", "Tabby", altBirthday)
      ).to.not.be.reverted;

      const pet = await registry.pets(1);
      expect(pet.birthday).to.equal(altBirthday);
    });
  });
});

