// Member views (M3.9b, ADR-0007 M3.9a amendment): pure helpers for the members screen, the
// "Edit for" choice, the member-mode page list, the PDF assignment dialog, content without a
// page and the teleprompter's personal layer. No IPC, no DOM.
//
// Resolution as on stage (cs-snapshot `PersonalLayer::resolve`): the member's item for the page,
// else their item for the whole song, else the band's page; several on one level (a kept sync
// conflict) → the lowest ID. A personal body is drawn in the frame (design size + style) of the
// band page it is shown on (M3.9a-2); only its layout and document come from the body.
import type { Chord, Line, Page, PageDocument, PersonalBody, PersonalContent } from "@cs/contracts";
import type { SnapshotBody } from "@cs/stage-view";
import { t, type Locale, type MessageKey } from "./i18n.js";
import type {
  MemberInput,
  MemberRole,
  MemberSummary,
  PdfAssignment,
  PersonalItem,
  PersonalKind,
  StagePageView,
  Usage,
} from "./ipc.js";

// ---------------------------------------------------------------------------------------------
// Members

export const ROLES: readonly MemberRole[] = ["member", "editor", "admin"];

/** The member form as typed (instruments as one comma-separated text). */
export interface MemberForm {
  displayName: string;
  instruments: string;
  role: MemberRole;
  active: boolean;
}

export function emptyMemberForm(): MemberForm {
  return { displayName: "", instruments: "", role: "member", active: true };
}

export function memberForm(m: MemberSummary): MemberForm {
  return {
    displayName: m.displayName,
    instruments: m.instruments.join(", "),
    role: m.role,
    active: m.active,
  };
}

/** The form as the backend input: instruments split at commas, trimmed, blanks dropped. */
export function memberInput(f: MemberForm): MemberInput {
  return {
    displayName: f.displayName,
    instruments: f.instruments
      .split(",")
      .map((s) => s.trim())
      .filter((s) => s !== ""),
    role: f.role,
    active: f.active,
  };
}

/** The same member with `active` changed ("Left the band" / "Back in the band"). */
export function withActive(m: MemberSummary, active: boolean): MemberInput {
  return { ...memberInput(memberForm(m)), active };
}

/** Members in the band first, then those who left (each by the backend's name order). */
export function membersInOrder(list: readonly MemberSummary[]): MemberSummary[] {
  return [...list.filter((m) => m.active), ...list.filter((m) => !m.active)];
}

export function roleText(locale: Locale, role: MemberRole): string {
  return t(locale, `members.role.${role}`);
}

/** "Guitar, Vocals · Admin". */
export function memberFacts(locale: Locale, m: MemberSummary): string {
  const instruments =
    m.instruments.length > 0 ? m.instruments.join(", ") : t(locale, "members.noInstruments");
  return `${instruments} · ${roleText(locale, m.role)}`;
}

/** The member's own content in a few words ("3 own versions, 1 without a page"). */
export function memberContentText(locale: Locale, m: MemberSummary): string {
  const parts = [t(locale, "members.contents", { n: m.personalContents })];
  if (m.unreferenced > 0) parts.push(t(locale, "members.unreferenced", { n: m.unreferenced }));
  if (m.drafts > 0) parts.push(t(locale, "members.drafts", { n: m.drafts }));
  return parts.join(" · ");
}

/** What deleting the member takes along (the confirmation). */
export function memberDeleteLines(locale: Locale, u: Usage): string[] {
  return [t(locale, "members.delete.contents", { n: u.personalContents })];
}

/** Why the delete is refused (`[]`: it is not). */
export function memberDeleteBlockers(locale: Locale, u: Usage): string[] {
  const lines: string[] = [];
  if ((u.personalDrafts ?? 0) > 0)
    lines.push(t(locale, "members.delete.blockedDrafts", { n: u.personalDrafts ?? 0 }));
  if (u.deviceAccount === true) lines.push(t(locale, "members.delete.blockedAccount"));
  return lines;
}

/** One entry of the "Edit for" / "as" choice. */
export interface MemberOption {
  /** `""`: the band (shared pages). */
  value: string;
  label: string;
}

/** "Band (shared)", then the members (those who left last, marked). */
export function memberOptions(
  locale: Locale,
  members: readonly MemberSummary[],
  band: MessageKey = "editFor.band",
): MemberOption[] {
  return [
    { value: "", label: t(locale, band) },
    ...membersInOrder(members).map((m) => ({
      value: m.id,
      label: m.active ? m.displayName : t(locale, "editFor.left", { name: m.displayName }),
    })),
  ];
}

// ---------------------------------------------------------------------------------------------
// Member-mode page list

export function sourceText(locale: Locale, source: StagePageView["source"]): string {
  return t(locale, `memberPages.source.${source}`);
}

export function kindText(locale: Locale, kind: PersonalKind): string {
  return t(locale, `memberPages.kind.${kind}`);
}

/** Marks of a stage page in member mode (fit, draft, new page without own version). */
export function stagePageMarks(locale: Locale, p: StagePageView): { kind: string; text: string }[] {
  const marks: { kind: string; text: string }[] = [];
  marks.push(
    p.fits
      ? { kind: "fits", text: t(locale, "pages.mark.fits") }
      : { kind: "doesNotFit", text: t(locale, "memberPages.mark.doesNotFit") },
  );
  if (p.hasDraft) marks.push({ kind: "draft", text: t(locale, "pages.mark.draft") });
  if (p.newWithoutPersonal)
    marks.push({ kind: "newWithout", text: t(locale, "memberPages.mark.newWithout") });
  return marks;
}

/** "Page 3 of “Standard” (“Song”)", "Whole song: “Standard” (“Song”)", "Without a page: …". */
export function itemText(locale: Locale, i: PersonalItem): string {
  const song = i.songTitle ?? "";
  const arrangement = i.arrangementName ?? "";
  if (i.scope === "song") return t(locale, "personal.item.song", { song, arrangement });
  if (i.unreferenced || i.pageNumber === null)
    return t(locale, "personal.item.noPage", { song, arrangement });
  return t(locale, "personal.item.page", { song, arrangement, page: i.pageNumber });
}

/** The body the editors produce: lyrics → rich text, canvas → canvas (ADR-0007 bodies). */
export function editorBody(layout: Page["layout"], doc: PageDocument): PersonalBody {
  return layout === "canvas"
    ? { type: "canvas", content: doc }
    : { type: "richtext", content: doc };
}

/** An empty lyrics document (a song-wide version of an arrangement without pages). */
export function emptyLyrics(): PageDocument {
  return { schema: "cs.page/1", blocks: [{ type: "lyrics", lines: [] }] } as PageDocument;
}

/** The body for a copy of a band page's document. */
export function copyBody(page: Page): PersonalBody {
  return editorBody(page.layout, page.document);
}

// ---------------------------------------------------------------------------------------------
// PDF assignment

/**
 * PDF page numbers typed as "1, 3-5": numbers and ranges, in the order typed (`null`: not
 * understood, empty, or a number outside 1–`count`).
 */
export function parsePdfPages(text: string, count: number): number[] | null {
  const out: number[] = [];
  const parts = text
    .split(/[,;\s]+/)
    .map((s) => s.trim())
    .filter((s) => s !== "");
  if (parts.length === 0) return null;
  for (const part of parts) {
    const m = /^(\d+)(?:[-–](\d+))?$/.exec(part);
    if (m === null) return null;
    const from = Number(m[1]);
    const to = m[2] === undefined ? from : Number(m[2]);
    if (from < 1 || to < from || to > count) return null;
    for (let n = from; n <= to; n++) out.push(n);
    if (out.length > 500) return null;
  }
  return out;
}

export interface AssignForm {
  asset: string;
  pdfPages: string;
  firstPage: number;
  lastPage: number;
  mode: "all" | "one_each";
  fit: "page" | "width";
}

/** The request, or the message key of what is wrong in the form. */
export function assignmentRequest(
  form: AssignForm,
  memberId: string,
  arrangementId: string,
  pdfPageCount: number,
  stagePages: number,
): { request: PdfAssignment } | { problem: MessageKey } {
  if (form.asset === "") return { problem: "assign.problem.noPdf" };
  const pdfPages = parsePdfPages(form.pdfPages, pdfPageCount);
  if (pdfPages === null) return { problem: "assign.problem.pdfPages" };
  if (form.firstPage < 1 || form.lastPage < form.firstPage || form.lastPage > stagePages)
    return { problem: "assign.problem.range" };
  if (form.mode === "one_each" && pdfPages.length !== form.lastPage - form.firstPage + 1)
    return { problem: "assign.problem.oneEach" };
  return {
    request: {
      memberId,
      arrangementId,
      asset: form.asset,
      pdfPages,
      firstPage: form.firstPage,
      lastPage: form.lastPage,
      mode: form.mode,
      fit: form.fit,
    },
  };
}

/** "PDF page 2" / "PDF pages 1, 2". */
export function pdfPagesText(locale: Locale, pages: readonly number[]): string {
  return pages.length === 1
    ? t(locale, "assign.pdfPage", { page: pages[0] ?? "" })
    : t(locale, "assign.pdfPagesList", { pages: pages.join(", ") });
}

// ---------------------------------------------------------------------------------------------
// Teleprompter: the member's personal layer (`cs-snapshot-personal`)

/** The fields of a `cs-snapshot-personal` body the window uses (the layer ID is its hash). */
export interface PersonalLayer {
  format: "cs-snapshot-personal";
  snapshot_id: string;
  member_id: string;
  items: PersonalContent[];
}

/** Parses the layer bytes (`cs-snapshot-personal` JSON; verified by the backend). */
export function parseLayer(bytes: ArrayBuffer): PersonalLayer {
  const body = JSON.parse(new TextDecoder().decode(bytes)) as unknown;
  if (
    typeof body !== "object" ||
    body === null ||
    (body as { format?: unknown }).format !== "cs-snapshot-personal" ||
    !Array.isArray((body as { items?: unknown }).items)
  ) {
    throw new Error("not a personal layer");
  }
  return body as PersonalLayer;
}

/** The member's item for a page: own page → own for the whole song → `null` (band's page). */
export function resolvePersonal(
  layer: PersonalLayer,
  arrangementId: string,
  pageId: string,
): PersonalContent | null {
  const mine = [...layer.items]
    .filter((c) => c.arrangement_id === arrangementId)
    .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return (
    mine.find((c) => c.scope.type === "page" && c.scope.page_id === pageId) ??
    mine.find((c) => c.scope.type === "song") ??
    null
  );
}

const DIRECTIVE = /^\{\s*([A-Za-z_-]+)\s*(?::\s*(.*?))?\s*\}$/;

/** A ChordPro lyric line: `[Am]` chords on the next character (symbols as typed). */
function chordProLine(text: string, bold = false): Line {
  let plain = "";
  const chords: Chord[] = [];
  const re = /\[([^\]\s*][^\]\s]*)\]/g;
  let last = 0;
  for (let m = re.exec(text); m !== null; m = re.exec(text)) {
    plain += text.slice(last, m.index);
    chords.push({ at: plain.length, symbol: m[1] ?? "" } as Chord);
    last = m.index + m[0].length;
  }
  plain += text.slice(last);
  const seen = new Set<number>();
  const unique = chords.filter((c) => !seen.has(c.at) && seen.add(c.at));
  return {
    spans: plain === "" ? [] : [{ text: plain, voice: null, bold }],
    chords: unique,
  } as Line;
}

/**
 * The lines a ChordPro body is shown as: lyric lines with chords, comments as bold lines,
 * other directives and `#` lines left out. An approximation of the desktop's ChordPro import
 * (cs-app), which the editor and the preview use; good enough for the teleprompter view.
 */
export function chordProLines(text: string): Line[] {
  const out: Line[] = [];
  for (const raw of text.replace(/\r\n?/g, "\n").split("\n")) {
    const line = raw.replace(/\s+$/, "");
    if (line.startsWith("#")) continue;
    const d = DIRECTIVE.exec(line.trim());
    if (d !== null) {
      const name = (d[1] ?? "").toLowerCase();
      if (["c", "comment", "ci", "comment_italic", "cb", "comment_box"].includes(name))
        out.push(chordProLine(d[2] ?? "", true));
      continue;
    }
    out.push(chordProLine(line));
  }
  return out;
}

/** The document a personal body is shown as (cs-app `personal_page_on`). */
function bodyDocument(
  body: PersonalBody,
  page: Page,
): { layout: Page["layout"]; document: PageDocument } {
  switch (body.type) {
    case "richtext":
      return { layout: "flow", document: body.content };
    case "canvas":
      return { layout: "canvas", document: body.content };
    case "chordpro":
      return {
        layout: "flow",
        document: {
          schema: "cs.page/1",
          blocks: [{ type: "lyrics", lines: chordProLines(body.content) }],
        } as PageDocument,
      };
    case "pdf_view":
      return {
        layout: "canvas",
        document: {
          schema: "cs.page/1",
          blocks: [
            {
              type: "canvas",
              elements: [
                {
                  x: 0,
                  y: 0,
                  w: page.design.width,
                  h: page.design.height,
                  z: 0,
                  kind: { type: "pdf_view", ...body.content },
                },
              ],
            },
          ],
        } as unknown as PageDocument,
      };
  }
}

/** A personal body on a band page: the page's frame (id, design, style), the body's content. */
export function personalPageOn(c: PersonalContent, page: Page): Page {
  return { ...page, ...bodyDocument(c.body, page) };
}

/**
 * The snapshot as the member sees it: every page that resolves to a personal item is replaced
 * by that item drawn in the page's frame. Navigation is unchanged (same page IDs and counts).
 */
export function memberSnapshot(snapshot: SnapshotBody, layer: PersonalLayer): SnapshotBody {
  if (layer.items.length === 0) return snapshot;
  return {
    ...snapshot,
    pages: snapshot.pages.map((p) => {
      const c = resolvePersonal(layer, p.arrangement_id, p.id);
      return c === null ? p : personalPageOn(c, p);
    }),
  };
}
