const fs = require("fs");
const path = require("path");

/**
 * Write JSON to a temp file in the same directory, then move/link into place.
 * When `flag === "wx"`, uses an atomic same-directory hard link (`fs.linkSync`)
 * so concurrent writers cannot both succeed. Otherwise uses `fs.renameSync` for
 * atomic replacement. Temp files are always cleaned up in `finally`.
 */
function writeJsonAtomic(filePath, data, { flag } = {}) {
  const json = JSON.stringify(data, null, 2);
  const nonce = Math.random().toString(36).slice(2);
  const tmp = `${filePath}.${process.pid}.${Date.now()}.${nonce}.tmp`;
  try {
    fs.writeFileSync(tmp, json);
    if (flag === "wx") {
      try {
        fs.linkSync(tmp, filePath);
      } catch (error) {
        if (error && error.code === "EEXIST") {
          const existsErr = new Error(`Refusing to overwrite existing file: ${filePath}`);
          existsErr.code = "EEXIST";
          throw existsErr;
        }
        throw error;
      }
    } else {
      fs.renameSync(tmp, filePath);
    }
  } finally {
    try {
      fs.rmSync(tmp, { force: true });
    } catch {}
  }
}

/**
 * Enumerate complete deployment history records for `network` in ascending
 * code-unit lexicographic order (`<safeTs>-<address>.json`).
 *
 * Ignores temporary `.tmp` files and non-`.json` entries. Same-timestamp ties
 * are broken deterministically by the `<address>` suffix.
 */
function listDeployments(deploymentsDir, network) {
  const historyDir = path.join(deploymentsDir, network);
  if (!fs.existsSync(historyDir)) {
    return [];
  }

  return fs
    .readdirSync(historyDir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith(".json"))
    .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
    .map((entry) => {
      const filePath = path.join(historyDir, entry.name);
      return {
        fileName: entry.name,
        filePath,
        record: JSON.parse(fs.readFileSync(filePath, "utf8")),
      };
    });
}

// Writes an immutable per-deployment record under deployments/<network>/ and
// updates the deployments/<network>.json "latest" pointer atomically.
function recordDeployment(deploymentsDir, { address, network, timestamp }) {
  const artifact = { address, network, timestamp };
  const historyDir = path.join(deploymentsDir, network);
  fs.mkdirSync(historyDir, { recursive: true });

  const safeTs = timestamp.replace(/[:.]/g, "-");
  const recordPath = path.join(historyDir, `${safeTs}-${address}.json`);
  writeJsonAtomic(recordPath, artifact, { flag: "wx" });

  const latestPath = path.join(deploymentsDir, `${network}.json`);
  writeJsonAtomic(latestPath, artifact);
  return { recordPath, latestPath };
}

/**
 * Restore `deployments/<network>.json` from the latest complete record in
 * `deployments/<network>/` without requiring any network RPC.
 */
function recoverLatestDeployment(deploymentsDir, network) {
  const records = listDeployments(deploymentsDir, network);
  if (records.length === 0) {
    throw new Error(
      `No deployment history records found for network "${network}" in ${path.join(deploymentsDir, network)}`
    );
  }

  const latest = records[records.length - 1];
  const latestPath = path.join(deploymentsDir, `${network}.json`);
  writeJsonAtomic(latestPath, latest.record);
  return { latestPath, sourcePath: latest.filePath, record: latest.record };
}

module.exports = {
  writeJsonAtomic,
  listDeployments,
  recordDeployment,
  recoverLatestDeployment,
};
