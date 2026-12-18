// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/set.schema.json

import type { BandId, SetEntry, SetId } from "./shared.js";

/**
 * A set (record `set/1`).
 */
export interface Set {
  band_id: BandId;
  entries: SetEntry[];
  id: SetId;
  name: string;
}
