// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/song.schema.json

import type { ArrangementId, BandId, Bpm, MusicalKey, SongId, TimeSignature } from "./shared.js";

/**
 * A song (contract `domain v0`, record `song/1`).
 */
export interface Song {
  artist?: string | null;
  band_id: BandId;
  bpm?: Bpm | null;
  default_arrangement_id: ArrangementId;
  duration_s?: number | null;
  /**
   * Unknown/extra metadata, kept as is.
   */
  extra: {
    [k: string]: string;
  };
  id: SongId;
  key?: MusicalKey | null;
  notes?: string | null;
  tags: string[];
  time_signature?: TimeSignature | null;
  title: string;
}
