#!/usr/bin/env node
// Fails if the stage server links the Git host client or its network/keyring stack
// (security review M4.8, L5). The stage server builds cs-app without the `host` feature;
// release builds of the stage server must use `cargo build -p cs-stage-server`, because a
// workspace build unifies features across packages.
import { execFileSync } from "node:child_process";

const FORBIDDEN = ["cs-host", "reqwest", "keyring"];

const tree = execFileSync(
  "cargo",
  ["tree", "-q", "--locked", "-p", "cs-stage-server", "-e", "normal", "--prefix", "none"],
  { encoding: "utf8" },
);
const names = new Set(tree.split(/\r?\n/).map((line) => line.split(" ")[0]));
const found = FORBIDDEN.filter((name) => names.has(name));
if (found.length > 0) {
  console.error(
    `cs-stage-server links ${found.join(", ")} – build cs-app without the host feature`,
  );
  process.exit(1);
}
console.log("cs-stage-server links none of", FORBIDDEN.join(", "));
