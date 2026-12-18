// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/arrangement.schema.json

import type { ArrangementId, BandId, Bpm, MusicalKey, PageId, SongId } from "./shared.js";

/**
 * An arrangement of a song, e.g. "Standard", "Acoustic" (record `arrangement/1`).
 */
export interface Arrangement {
  band_id: BandId;
  bpm_override?: Bpm | null;
  id: ArrangementId;
  key_override?: MusicalKey | null;
  name: string;
  notes?: string | null;
  /**
   * Page order; page number = index + 1.
   */
  page_ids: PageId[];
  song_id: SongId;
}
