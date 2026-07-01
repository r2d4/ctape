#!/usr/bin/env node
"use strict";

const { spawn } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const executableName = process.platform === "win32" ? "ctape.exe" : "ctape";

function binaryPath() {
  if (process.env.CTAPE_BIN) {
    return process.env.CTAPE_BIN;
  }

  const bundled = path.join(__dirname, executableName);
  if (fs.existsSync(bundled)) {
    return bundled;
  }

  return undefined;
}

const binary = binaryPath();
if (!binary) {
  console.error(
    "ctape: Rust binary not found. Set CTAPE_BIN or run `mise run build` before packing."
  );
  process.exit(127);
}

const child = spawn(binary, process.argv.slice(2), { stdio: "inherit" });

child.on("error", (error) => {
  console.error(`ctape: failed to run ${binary}: ${error.message}`);
  process.exit(127);
});

child.on("exit", (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 1);
});
