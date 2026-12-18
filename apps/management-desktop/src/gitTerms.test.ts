// Musicians never see Git terms (stage-reliability rules, ADR-0019): no UI string in any locale
// says git, commit, push, pull, merge, branch, repository/repo, clone or remote. "Host" and
// "server" are fine. Whole words only, case-insensitive.
import { describe, expect, it } from "vitest";
import { LOCALES, MESSAGES, type MessageKey } from "./i18n.js";
import { TOKEN_PERMISSIONS } from "./sharingModel.js";

const GIT_TERMS =
  /\b(git|commits?|committed|push(es|ed)?|pull(s|ed)?|merg(e|es|ed|ing)|branch(es)?|repositor(y|ies)|repos?|clones?|cloned|remotes?)\b/i;

/**
 * Keys allowed to contain a term, each with its justification. Empty: no exception is needed.
 * Add an entry only when a musician-facing word happens to match (never for real Git terms).
 */
const ALLOWED: ReadonlyMap<MessageKey, string> = new Map();

describe("no Git terms in the UI", () => {
  it("the pattern catches the words it should and leaves others alone", () => {
    for (const w of ["Git", "commit", "Push", "pulled", "merge", "branch", "repository", "repo"]) {
      expect(GIT_TERMS.test(w), w).toBe(true);
    }
    for (const w of ["clone", "remote", "remotes", "Repositories"]) {
      expect(GIT_TERMS.test(w), w).toBe(true);
    }
    for (const w of ["host", "server", "digital", "remoto", "pullover", "Branche", "pushy"]) {
      expect(GIT_TERMS.test(w), w).toBe(false);
    }
  });

  it("no locale has a Git term in any string", () => {
    const found: string[] = [];
    for (const l of LOCALES) {
      for (const [key, text] of Object.entries(MESSAGES[l]) as [MessageKey, string][]) {
        if (ALLOWED.has(key)) continue;
        if (GIT_TERMS.test(text)) found.push(`${l} ${key}: ${text}`);
      }
    }
    expect(found).toEqual([]);
  });

  it("the token permission names are shown as code, outside the locale tables", () => {
    // Gitea's scope names ("write:repository") must be typed exactly on the host's token page;
    // they are rendered as fixed <code> constants, never as translated text.
    for (const l of LOCALES) {
      for (const text of Object.values(MESSAGES[l]) as string[]) {
        for (const p of TOKEN_PERMISSIONS) expect(text.includes(p)).toBe(false);
      }
    }
  });
});
