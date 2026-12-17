const { expect } = require("chai");
const { spawn } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { ethers, network } = require("hardhat");
const {
  recordDeployment,
  writeJsonAtomic,
  listDeployments,
  recoverLatestDeployment,
} = require("../scripts/lib/deployment-record");
const { validateContractAddress, assertContractDeployed } = require("../scripts/lib/registration");

describe("deployment record", () => {
  let dir;
  beforeEach(() => { dir = fs.mkdtempSync(path.join(os.tmpdir(), "dep-")); });
  afterEach(() => fs.rmSync(dir, { recursive: true, force: true }));

  it("retains both receipts across two deployments and updates latest", () => {
    const a = { address: "0x" + "1".repeat(40), network: "hardhat", timestamp: "2024-01-01T00:00:00.000Z" };
    const b = { address: "0x" + "2".repeat(40), network: "hardhat", timestamp: "2024-01-02T00:00:00.000Z" };
    const r1 = recordDeployment(dir, a);
    const r2 = recordDeployment(dir, b);
    expect(JSON.parse(fs.readFileSync(r1.recordPath)).address).to.equal(a.address);
    expect(JSON.parse(fs.readFileSync(r2.recordPath)).address).to.equal(b.address);
    expect(fs.readdirSync(path.join(dir, "hardhat"))).to.have.length(2);
    expect(JSON.parse(fs.readFileSync(r2.latestPath)).address).to.equal(b.address);
  });

  it("preserves previous artifact when a write fails", () => {
    const file = path.join(dir, "x.json");
    writeJsonAtomic(file, { ok: 1 });
    const circular = {}; circular.self = circular;
    expect(() => writeJsonAtomic(file, circular)).to.throw();
    expect(JSON.parse(fs.readFileSync(file))).to.deep.equal({ ok: 1 });
    expect(fs.readdirSync(dir)).to.deep.equal(["x.json"]);
  });

  it("enumerates history in lexicographic order with same-timestamp ties and ignores temp files (#581)", () => {
    const older = {
      address: "0x" + "f".repeat(40),
      network: "hardhat",
      timestamp: "2024-01-01T00:00:00.000Z",
    };
    const tieB = {
      address: "0x" + "2".repeat(40),
      network: "hardhat",
      timestamp: "2024-01-02T00:00:00.000Z",
    };
    const tieA = {
      address: "0x" + "1".repeat(40),
      network: "hardhat",
      timestamp: "2024-01-02T00:00:00.000Z",
    };

    // Write out of order
    recordDeployment(dir, tieB);
    recordDeployment(dir, older);
    recordDeployment(dir, tieA);

    // Add a stray .tmp file to ensure readers ignore temporary output
    fs.writeFileSync(path.join(dir, "hardhat", "2024-01-03T00-00-00-000Z-0x0.json.123.tmp"), "{");

    const listed = listDeployments(dir, "hardhat");
    expect(listed.map((entry) => entry.record)).to.deep.equal([older, tieA, tieB]);
  });

  it("recovers latest pointer from persisted history after a partial write with no RPC (#582)", () => {
    const first = {
      address: "0x" + "1".repeat(40),
      network: "hardhat",
      timestamp: "2024-01-01T00:00:00.000Z",
    };
    const second = {
      address: "0x" + "2".repeat(40),
      network: "hardhat",
      timestamp: "2024-01-02T00:00:00.000Z",
    };

    const r1 = recordDeployment(dir, first);
    // Simulate failure of only the latest pointer write on the second deployment
    fs.rmSync(r1.latestPath);
    fs.mkdirSync(r1.latestPath);

    expect(() => recordDeployment(dir, second)).to.throw();
    fs.rmdirSync(r1.latestPath);

    // History record for second deployment is intact, latest is absent
    expect(fs.existsSync(r1.latestPath)).to.equal(false);

    const recovered = recoverLatestDeployment(dir, "hardhat");
    expect(recovered.record).to.deep.equal(second);
    expect(JSON.parse(fs.readFileSync(r1.latestPath, "utf8"))).to.deep.equal(second);
  });

  it("allows only one winner and leaves no temp files when two Node processes race on wx (#583)", async () => {
    const target = path.join(dir, "2024-01-01T00-00-00-000Z-0x1111.json");
    const libPath = path.resolve(__dirname, "../scripts/lib/deployment-record.js");

    const spawnWriter = (winnerId) =>
      new Promise((resolve) => {
        const script = [
          `const { writeJsonAtomic } = require(${JSON.stringify(libPath)});`,
          `writeJsonAtomic(${JSON.stringify(target)}, { winner: ${winnerId} }, { flag: "wx" });`,
        ].join("\n");
        const child = spawn(process.execPath, ["-e", script], { stdio: "pipe" });
        let stderr = "";
        child.stderr.on("data", (chunk) => { stderr += chunk.toString(); });
        child.on("close", (code) => resolve({ code, stderr, winnerId }));
      });

    const results = await Promise.all([spawnWriter(1), spawnWriter(2)]);
    const successes = results.filter((r) => r.code === 0);
    const failures = results.filter((r) => r.code !== 0);

    expect(successes).to.have.length(1);
    expect(failures).to.have.length(1);

    const saved = JSON.parse(fs.readFileSync(target, "utf8"));
    expect(saved).to.deep.equal({ winner: successes[0].winnerId });
    expect(fs.readdirSync(dir)).to.deep.equal([path.basename(target)]);
  });
});

describe("registration target validation", () => {
  it("rejects malformed, bad-checksum, and zero addresses", () => {
    expect(() => validateContractAddress("nope")).to.throw(/not a valid address/);
    const good = ethers.getAddress("0x" + "ab".repeat(20));
    const bad = good.slice(0, 3) + good.slice(3).replace(/[a-f]/i, (c) => c === c.toUpperCase() ? c.toLowerCase() : c.toUpperCase());
    expect(() => validateContractAddress(bad)).to.throw(/not a valid address/);
    expect(() => validateContractAddress(ethers.ZeroAddress)).to.throw(/zero address/);
    expect(validateContractAddress(good)).to.equal(good);
  });

  it("rejects an externally owned address before any transaction", async () => {
    const [signer] = await ethers.getSigners();
    const before = await ethers.provider.getTransactionCount(signer.address);
    let err;
    try { await assertContractDeployed(ethers.provider, signer.address, network.name); } catch (e) { err = e; }
    expect(err.message).to.include(signer.address).and.include(network.name);
    expect(await ethers.provider.getTransactionCount(signer.address)).to.equal(before);
  });

  it("accepts a deployed contract", async () => {
    const target = "0x" + "cd".repeat(20);
    await ethers.provider.send("hardhat_setCode", [target, "0x6001600055"]);
    await assertContractDeployed(ethers.provider, target, network.name);
  });
});
