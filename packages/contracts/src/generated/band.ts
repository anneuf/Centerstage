// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/band.schema.json

import type { BandId, BandSettings } from "./shared.js";

/**
 * A band (record `band/1`; the root of a band-data repository).
 */
export interface Band {
  id: BandId;
  name: string;
  settings: BandSettings;
}
