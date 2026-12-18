// Pure logic of the import preview screen (M3.2b), tested without a DOM. The rules mirror
// `crates/cs-app/src/import/select.rs`; the backend checks them again on import.
//
// Choices: one per `new` item (import or not) and one per `changed` item (resolution).
// Defaults = what the backend does without a choice: every new item, every changed item kept
// as the local version. `unchanged` and `local_only` items need no choice.
import { t, type Locale, type MessageKey } from "./i18n.js";
import type {
  ChangeSummary,
  ChildChanges,
  CommandError,
  ImportPreview,
  ImportReport,
  ImportSelection,
  PreviewGroup,
  PreviewItem,
  Resolution,
  SelectedItem,
  SongContents,
} from "./ipc.js";
import { errorNotice, type Notice } from "./viewModel.js";
import { unfitLines } from "./pageModel.js";

/** Unfit pages named in the import result notice (the rest is counted). */
const MAX_UNFIT_IN_NOTICE = 5;

export type GroupKey = "bandSettings" | "members" | "songs" | "sets" | "shows";

/** The groups in display order with their headings. */
export const GROUPS: readonly { key: GroupKey; title: MessageKey }[] = [
  { key: "bandSettings", title: "group.band" },
  { key: "members", title: "group.members" },
  { key: "songs", title: "group.songs" },
  { key: "sets", title: "group.sets" },
  { key: "shows", title: "group.shows" },
];

export interface Choice {
  /** `new` items: import it. */
  include: boolean;
  /** `changed` items. */
  resolution: Resolution;
}

export type Choices = Readonly<Record<string, Choice>>;

export function allItems(preview: ImportPreview): PreviewItem[] {
  return GROUPS.flatMap((g) => preview[g.key].items);
}

export function itemIndex(preview: ImportPreview): Map<string, PreviewItem> {
  return new Map(allItems(preview).map((i) => [i.id, i]));
}

/** Whether the item needs a choice (new or changed). */
export function isChoosable(item: PreviewItem): boolean {
  return item.status === "new" || item.status === "changed";
}

/** Resolutions offered for a changed item: "keep both" only for songs (backend rule). */
export function resolutionsFor(item: PreviewItem): Resolution[] {
  return item.kind === "song"
    ? ["keep_local", "take_incoming", "keep_both"]
    : ["keep_local", "take_incoming"];
}

function defaultChoice(): Choice {
  return { include: true, resolution: "keep_local" };
}

/** Defaults for every new or changed item (= the backend's default import). */
export function defaultChoices(preview: ImportPreview): Choices {
  const out: Record<string, Choice> = {};
  for (const item of allItems(preview)) if (isChoosable(item)) out[item.id] = defaultChoice();
  return out;
}

/**
 * Choices for a refreshed preview: an item keeps the user's choice if it has the same status
 * as before; anything else (new items, a status change) gets the default.
 */
export function carryChoices(
  before: ImportPreview,
  choices: Choices,
  after: ImportPreview,
): Choices {
  const old = itemIndex(before);
  const out: Record<string, Choice> = {};
  for (const item of allItems(after)) {
    if (!isChoosable(item)) continue;
    const prev = old.get(item.id);
    const kept = choices[item.id];
    out[item.id] =
      prev !== undefined && prev.status === item.status && kept !== undefined
        ? kept
        : defaultChoice();
  }
  return out;
}

export function setInclude(choices: Choices, id: string, include: boolean): Choices {
  return { ...choices, [id]: { ...(choices[id] ?? defaultChoice()), include } };
}

export function setResolution(choices: Choices, id: string, resolution: Resolution): Choices {
  return { ...choices, [id]: { ...(choices[id] ?? defaultChoice()), resolution } };
}

/** Selects (or deselects) every new item of a group. */
export function setGroupNew(choices: Choices, group: PreviewGroup, include: boolean): Choices {
  let out = choices;
  for (const item of group.items)
    if (item.status === "new") out = setInclude(out, item.id, include);
  return out;
}

function choiceOf(choices: Choices, id: string): Choice {
  return choices[id] ?? defaultChoice();
}

/** The resolution of a changed item; one the item does not offer counts as `keep_local`. */
export function effectiveResolution(item: PreviewItem, choices: Choices): Resolution {
  const r = choiceOf(choices, item.id).resolution;
  return resolutionsFor(item).includes(r) ? r : "keep_local";
}

/** Whether the item writes something by itself: an included new item or a resolved change. */
export function isActive(item: PreviewItem, choices: Choices): boolean {
  const c = choiceOf(choices, item.id);
  if (item.status === "new") return c.include;
  if (item.status === "changed") return effectiveResolution(item, choices) !== "keep_local";
  return false;
}

/**
 * New items the backend adds although they are not selected, with the items that need them
 * (transitively; backend rule: dependencies with status `new` come along). The band item of
 * a band that is new in the library is always added (empty list of needers).
 */
export function autoIncluded(preview: ImportPreview, choices: Choices): Map<string, string[]> {
  const index = itemIndex(preview);
  const out = new Map<string, string[]>();
  const queue = allItems(preview).filter((i) => isActive(i, choices));
  const included = new Set(queue.map((i) => i.id));
  while (queue.length > 0) {
    const item = queue.shift() as PreviewItem;
    for (const dep of item.needs) {
      const d = index.get(dep);
      if (d === undefined || d.status !== "new") continue;
      if (!included.has(dep)) {
        included.add(dep);
        out.set(dep, []);
        queue.push(d);
      }
      const needers = out.get(dep);
      if (needers !== undefined && !needers.includes(item.id)) needers.push(item.id);
    }
  }
  if (!preview.bandExistsLocally) {
    for (const band of preview.bandSettings.items) {
      if (!included.has(band.id) && !out.has(band.id)) out.set(band.id, []);
    }
  }
  return out;
}

/**
 * For each active item: the `changed` items it needs that stay in the local version. The
 * import may be refused if the item only works with their folder version (backend rule), so
 * the screen points them out.
 */
export function changedDependencies(
  preview: ImportPreview,
  choices: Choices,
): Map<string, string[]> {
  const index = itemIndex(preview);
  const out = new Map<string, string[]>();
  for (const item of allItems(preview)) {
    if (!isActive(item, choices)) continue;
    const kept = item.needs.filter((dep) => {
      const d = index.get(dep);
      return d?.status === "changed" && effectiveResolution(d, choices) === "keep_local";
    });
    if (kept.length > 0) out.set(item.id, kept);
  }
  return out;
}

export interface Plan {
  add: number;
  replace: number;
  copy: number;
  keep: number;
}

/** What the import would do with the current choices (auto-included items count as added). */
export function plan(preview: ImportPreview, choices: Choices): Plan {
  const p: Plan = { add: autoIncluded(preview, choices).size, replace: 0, copy: 0, keep: 0 };
  for (const item of allItems(preview)) {
    const c = choiceOf(choices, item.id);
    if (item.status === "new" && c.include) p.add += 1;
    if (item.status === "changed") {
      const r = effectiveResolution(item, choices);
      if (r === "take_incoming") p.replace += 1;
      else if (r === "keep_both") p.copy += 1;
      else p.keep += 1;
    }
  }
  return p;
}

/** Whether the import would write anything. */
export function writesSomething(p: Plan): boolean {
  return p.add + p.replace + p.copy > 0;
}

/** Whether the folder has anything the library lacks or has in another version. */
export function hasSomethingToImport(preview: ImportPreview): boolean {
  return allItems(preview).some(isChoosable);
}

/**
 * The selection sent to `import_band_selected`: included new items, every unchanged item and
 * every changed item with its resolution (so the outcome counts them), never `local_only`
 * items. The copy suffix only if an item uses "keep both".
 */
export function buildSelection(
  preview: ImportPreview,
  choices: Choices,
  copySuffix: string,
): ImportSelection {
  const items: SelectedItem[] = [];
  for (const item of allItems(preview)) {
    const c = choiceOf(choices, item.id);
    if (item.status === "new" && c.include) items.push({ id: item.id });
    else if (item.status === "unchanged") items.push({ id: item.id });
    else if (item.status === "changed") {
      items.push({ id: item.id, resolution: effectiveResolution(item, choices) });
    }
  }
  const selection: ImportSelection = { revision: preview.revision, items };
  if (items.some((i) => i.resolution === "keep_both")) selection.copyTitleSuffix = copySuffix;
  return selection;
}

// ---------------------------------------------------------------------------------------------
// Texts

const FIELD_KEYS: Readonly<Record<string, MessageKey>> = {
  title: "field.title",
  artist: "field.artist",
  duration_s: "field.duration_s",
  key: "field.key",
  bpm: "field.bpm",
  time_signature: "field.time_signature",
  tags: "field.tags",
  notes: "field.notes",
  default_arrangement_id: "field.default_arrangement_id",
  extra: "field.extra",
  name: "field.name",
  settings: "field.settings",
  display_name: "field.display_name",
  instruments: "field.instruments",
  role: "field.role",
  active: "field.active",
  date: "field.date",
  venue: "field.venue",
};

/** Localized name of a changed record field; unknown codes become "other details". */
export function fieldLabel(locale: Locale, field: string): string {
  const key = Object.hasOwn(FIELD_KEYS, field) ? FIELD_KEYS[field] : undefined;
  return t(locale, key ?? "field.other");
}

function childLine(locale: Locale, c: ChildChanges): string {
  const parts: string[] = [];
  if (c.added > 0) parts.push(t(locale, "part.new", { n: c.added }));
  if (c.changed > 0) parts.push(t(locale, "part.changed", { n: c.changed }));
  if (c.localOnly > 0) parts.push(t(locale, "part.localOnly", { n: c.localOnly }));
  if (c.reordered) parts.push(t(locale, "part.reordered"));
  return `${t(locale, `child.${c.kind}`)} – ${parts.join(", ")}`;
}

/** The change summary of a changed item as short lines ("Changed: title, artist", …). */
export function changeLines(locale: Locale, changes: ChangeSummary | null): string[] {
  if (changes === null) return [];
  const lines: string[] = [];
  if (changes.fields.length > 0) {
    // Unknown fields collapse into one "other details".
    const labels = [...new Set(changes.fields.map((f) => fieldLabel(locale, f)))];
    lines.push(t(locale, "preview.changedFields", { fields: labels.join(", ") }));
  }
  for (const c of changes.children) lines.push(childLine(locale, c));
  return lines;
}

export function contentsLine(locale: Locale, c: SongContents): string {
  return t(locale, "preview.contents", {
    arrangements: c.arrangements,
    pages: c.pages,
    personal: c.personalContents,
    assets: c.assets,
  });
}

/** "A", "B" – labels of item IDs (unknown IDs are skipped). */
export function labelList(preview: ImportPreview, ids: readonly string[]): string {
  const index = itemIndex(preview);
  return ids
    .map((id) => index.get(id)?.label)
    .filter((l): l is string => l !== undefined)
    .map((l) => `“${l}”`)
    .join(", ");
}

export function planLine(locale: Locale, p: Plan): string {
  return [
    t(locale, "plan.add", { n: p.add }),
    t(locale, "plan.replace", { n: p.replace }),
    t(locale, "plan.copy", { n: p.copy }),
    t(locale, "plan.keep", { n: p.keep }),
  ].join(" · ");
}

/** The result summary after an import of a selection. */
export function outcomeNotice(report: ImportReport, locale: Locale): Notice {
  const lines = [t(locale, "import.result", { band: report.band.name })];
  const o = report.selection;
  if (o !== null) {
    const main: [MessageKey, number][] = [
      ["outcome.added", o.added],
      ["outcome.replaced", o.replaced],
      ["outcome.copied", o.copied],
      ["outcome.keptLocal", o.keptLocal],
      ["outcome.unchanged", o.unchanged],
      ["outcome.notSelected", o.notSelected],
    ];
    const shown = main.filter(([, n]) => n > 0).map(([key, n]) => t(locale, key, { n }));
    if (shown.length > 0) lines.push(shown.join(" · "));
    if (o.autoIncluded.length > 0) {
      lines.push(t(locale, "outcome.autoIncluded", { n: o.autoIncluded.length }));
    }
    if (o.keptLocalPages > 0) {
      lines.push(t(locale, "outcome.keptLocalPages", { n: o.keptLocalPages }));
    }
  }
  if (report.assetFilesCopied + report.assetFilesPresent + report.assetFilesRepaired > 0) {
    lines.push(
      t(locale, "import.files", {
        copied: report.assetFilesCopied,
        present: report.assetFilesPresent,
        repaired: report.assetFilesRepaired,
      }),
    );
  }
  if (report.warnings.length > 0) {
    lines.push(t(locale, "import.warnings", { count: report.warnings.length }));
  }
  // Unfit pages were imported (never discarded) but block shows until fixed (M3.3e).
  if (report.unfitPages.length > 0) {
    lines.push(t(locale, "outcome.unfit", { n: report.unfitPages.length }));
    lines.push(...unfitLines(locale, report.unfitPages, MAX_UNFIT_IN_NOTICE));
  }
  return { kind: "success", lines };
}

// ---------------------------------------------------------------------------------------------
// Screen state

export type Busy = "import" | "refresh" | null;

export interface PreviewScreen {
  preview: ImportPreview;
  choices: Choices;
  busy: Busy;
  /** Error or info shown on the screen (choices stay). */
  notice: Notice | null;
  /** The last import was refused as stale: offer "check the folder again". */
  stale: boolean;
}

export function openScreen(preview: ImportPreview): PreviewScreen {
  return { preview, choices: defaultChoices(preview), busy: null, notice: null, stale: false };
}

export function screenBusy(s: PreviewScreen, busy: Busy): PreviewScreen {
  return { ...s, busy, notice: null };
}

/** A failed import or refresh: the choices stay; a stale preview offers a refresh. */
export function screenFailed(s: PreviewScreen, error: CommandError, locale: Locale): PreviewScreen {
  return {
    ...s,
    busy: null,
    notice: errorNotice(error, locale),
    stale: error.code === "stale_preview",
  };
}

/** A refreshed preview: choices carried over where the item did not change. */
export function screenRefreshed(
  s: PreviewScreen,
  preview: ImportPreview,
  locale: Locale,
): PreviewScreen {
  return {
    preview,
    choices: carryChoices(s.preview, s.choices, preview),
    busy: null,
    notice: { kind: "info", lines: [t(locale, "preview.refreshed")] },
    stale: false,
  };
}
