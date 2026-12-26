#!/usr/bin/env node
// Launches the bundled dot-code binary installed by scripts/install.js.
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const exe = process.platform === "win32" ? "dot-code.exe" : "dot-code";
const binary = path.join(__dirname, "native", exe);
if (!fs.existsSync(binary)) {
  console.error(
    "dot-code: native binary missing. Reinstall with: npm install dot-code --force",
  );
  process.exit(1);
}
const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`dot-code: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status === null ? 1 : result.status);
