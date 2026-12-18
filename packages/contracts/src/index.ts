// @cs/contracts – TypeScript side of the versioned contracts (ADR-0004).
//
// The types in ./generated are generated from the Rust domain types (crates/cs-domain) via the
// JSON Schemas in ../schema: `npm run contracts:gen` regenerates both, `npm run contracts:check`
// (part of scripts/check.mjs) fails when they drift from the Rust source of truth.
export type * from "./generated/index.js";
