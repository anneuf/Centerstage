// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/asset.schema.json

import type { AssetHash, AssetMime, BandId } from "./shared.js";

/**
 * Asset metadata (record `asset/1`).
 */
export interface Asset {
  band_id: BandId;
  hash: AssetHash;
  mime: AssetMime;
  /**
   * Original file name for display (no path).
   */
  original_name: string;
  /**
   * Required (≥ 1) for PDFs, absent for everything else.
   */
  pdf_page_count?: number | null;
  size_bytes: number;
}
