// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/page.schema.json

import type {
  ArrangementId,
  BandId,
  CanvasSize,
  Layout,
  PageDocument,
  PageId,
  PageStyle,
} from "./shared.js";

/**
 * A page of an arrangement (record `page/1`).
 */
export interface Page {
  arrangement_id: ArrangementId;
  band_id: BandId;
  design: CanvasSize;
  document: PageDocument;
  id: PageId;
  layout: Layout;
  style: PageStyle;
}
