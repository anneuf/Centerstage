// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/show.schema.json

import type { BandId, ShowDate, ShowId, ShowSetEntry } from "./shared.js";

/**
 * A show (record `show/1`).
 */
export interface Show {
  band_id: BandId;
  date?: ShowDate | null;
  id: ShowId;
  name: string;
  notes?: string | null;
  sets: ShowSetEntry[];
  venue?: string | null;
}
