const path = require("path");
const { recoverLatestDeployment } = require("./lib/deployment-record");

function main(networkArg) {
  const network = (networkArg || process.env.NETWORK || "").trim();
  if (!network || /[/\\]|\.\./.test(network)) {
    throw new Error("Usage: node scripts/recover-latest.js <network>");
  }

  const deploymentsDir = path.join(__dirname, "..", "deployments");
  const { latestPath, sourcePath } = recoverLatestDeployment(deploymentsDir, network);
  console.log(
    `Recovered ${path.relative(path.join(__dirname, ".."), latestPath)} from ${path.relative(
      path.join(__dirname, ".."),
      sourcePath
    )}`
  );
}

if (require.main === module) {
  try {
    main(process.argv[2]);
  } catch (error) {
    console.error(error.message || error);
    process.exit(1);
  }
}

module.exports = { main };
