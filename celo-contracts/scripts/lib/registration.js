const { ethers } = require("ethers");

// Validates syntax + checksum (mixed-case must be a valid EIP-55 checksum)
// and rejects the zero address. Throws before any RPC use.
function validateContractAddress(value) {
  if (!value || !String(value).trim()) {
    throw new Error("Set CONTRACT_ADDRESS to the deployed KoraRegistry address");
  }
  const input = String(value).trim();
  let address;
  try {
    address = ethers.getAddress(input);
  } catch {
    throw new Error(`CONTRACT_ADDRESS is not a valid address or has a bad checksum: ${input}`);
  }
  if (address === ethers.ZeroAddress) {
    throw new Error("CONTRACT_ADDRESS must not be the zero address");
  }
  return address;
}

// Ensures the target has deployed contract code on the connected network.
async function assertContractDeployed(provider, address, networkName) {
  const code = await provider.getCode(address);
  if (!code || code === "0x") {
    throw new Error(`No contract code found at ${address} on network "${networkName}"`);
  }
}

// Finds the registry's PetRegistered event in a receipt, skipping unrelated
// local logs (decoded non-registration events and undecodable logs).
function findPetRegisteredEvent(receipt, registryInterface, registryAddress) {
  if (!receipt || !Array.isArray(receipt.logs)) {
    return null;
  }
  const target = registryAddress ? ethers.getAddress(registryAddress) : null;
  for (const log of receipt.logs) {
    if (target && log.address && ethers.getAddress(log.address) !== target) {
      continue;
    }
    let parsed;
    try {
      parsed = registryInterface.parseLog(log);
    } catch {
      // Undecodable log (e.g. unrelated event or malformed data) — skip it.
      continue;
    }
    if (parsed && parsed.name === "PetRegistered") {
      return parsed;
    }
  }
  return null;
}

// Builds the machine-readable success payload for automation. The pet ID is
// taken from the confirmed PetRegistered receipt event so callers never have
// to scrape descriptive console lines.
function buildRegistrationResult(receipt, event) {
  if (!receipt) {
    throw new Error("Cannot build registration result without a transaction receipt");
  }
  if (!event) {
    throw new Error("Cannot build registration result without a PetRegistered event");
  }
  const petId = event.args && event.args.petId !== undefined ? event.args.petId : event.args && event.args[0];
  if (petId === undefined || petId === null) {
    throw new Error("PetRegistered event is missing the petId argument");
  }
  return {
    petId: petId.toString(),
    transactionHash: receipt.hash || receipt.transactionHash || null,
    blockNumber: receipt.blockNumber !== undefined ? receipt.blockNumber : null,
  };
}

module.exports = {
  validateContractAddress,
  assertContractDeployed,
  findPetRegisteredEvent,
  buildRegistrationResult,
};
