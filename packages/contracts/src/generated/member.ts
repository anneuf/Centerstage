// Generated from the Rust domain types (crates/cs-domain) by scripts/gen-contracts.mjs.
// Do not edit: change the Rust types and run `npm run contracts:gen`.
// Source: packages/contracts/schema/member.schema.json

import type { BandId, HostAccount, MemberId, MemberRole } from "./shared.js";

/**
 * A band member (record `member/1`). Leaving members stay (`active = false`) and keep their
 * content.
 */
export interface BandMember {
  active: boolean;
  band_id: BandId;
  display_name: string;
  /**
   * The member's accounts at Git hosts (ADR-0019 §3.4): which host account is this member.
   * Visible to all band members. **Omitted when empty** and read as empty when missing, so
   * records written before M4.4 keep their bytes (an additive field under `cs-repo v1`).
   */
  host_accounts?: HostAccount[];
  id: MemberId;
  /**
   * Free text, e.g. "Bass", "Vocals".
   */
  instruments: string[];
  role: MemberRole;
}
