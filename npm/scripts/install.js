#!/usr/bin/env node
// Downloads the dot-code release bundle for this platform into bin/native/.
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const pkg = require("../package.json");

const TRIPLES = {
  "linux-x64": "x86_64-unknown-linux-gnu",
  "linux-arm64": "aarch64-unknown-linux-gnu",
  "darwin-x64": "x86_64-apple-darwin",
  "darwin-arm64": "aarch64-apple-darwin",
  "win32-x64": "x86_64-pc-windows-msvc",
};

function triple() {
  const key = process.platform + "-" + process.arch;
  const found = TRIPLES[key];
  if (!found) {
    throw new Error(
      "dot-code: no prebuilt bundle for " + key + '; install with "cargo install dot-code-cli"',
    );
  }
  return found;
}

async function main() {
  if (process.env.DOT_CODE_SKIP_DOWNLOAD) {
    console.log("dot-code: DOT_CODE_SKIP_DOWNLOAD set, skipping binary download");
    return;
  }
  const target = triple();
  const windows = process.platform === "win32";
  const archive = "dot-code-" + target + "." + (windows ? "zip" : "tar.gz");
  const base =
    process.env.DOT_CODE_DOWNLOAD_BASE ||
    "https://github.com/Yuze0101/dot-code/releases/download/v" + pkg.version;
  const url = base + "/" + archive;
  const native = path.join(__dirname, "..", "bin", "native");
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "dot-code-"));
  const file = path.join(tmp, archive);
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error("dot-code: cannot download " + url + " (HTTP " + response.status + ")");
  }
  fs.writeFileSync(file, Buffer.from(await response.arrayBuffer()));
  const unpacked = path.join(tmp, "unpacked");
  fs.mkdirSync(unpacked);
  if (windows) {
    execFileSync("powershell", [
      "-NoProfile",
      "-Command",
      "Expand-Archive -LiteralPath '" + file + "' -DestinationPath '" + unpacked + "' -Force",
    ]);
  } else {
    execFileSync("tar", ["-xzf", file, "-C", unpacked]);
  }
  fs.rmSync(native, { recursive: true, force: true });
  fs.mkdirSync(native, { recursive: true });
  // The archive holds a top-level dot-code/ directory.
  fs.cpSync(path.join(unpacked, "dot-code"), native, { recursive: true });
  fs.rmSync(tmp, { recursive: true, force: true });
  if (!windows) {
    for (const name of fs.readdirSync(native)) {
      const entry = path.join(native, name);
      if (fs.statSync(entry).isFile() && !name.endsWith(".md") && name !== "LICENSE") {
        fs.chmodSync(entry, 0o755);
      }
    }
  }
  console.log("dot-code: installed " + target + " bundle");
}

main().catch((error) => {
  console.error(error.message);
  process.exit(1);
});
