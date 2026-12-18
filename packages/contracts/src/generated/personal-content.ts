// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/personal-content.schema.json

import type {
  ArrangementId,
  BandId,
  MemberId,
  PersonalBody,
  PersonalContentId,
  PersonalScope,
} from "./shared.js";

/**
 * A member's personal content for an arrangement (record `personal-content/1`).
 */
export interface PersonalContent {
  arrangement_id: ArrangementId;
  band_id: BandId;
  body: PersonalBody;
  id: PersonalContentId;
  member_id: MemberId;
  scope: PersonalScope;
}
