// Import preview screen (M3.2b): presentational, no IPC; state and actions come from App
// (logic in importModel.ts). Rendered by the tests with renderToStaticMarkup.
import { useEffect, useRef } from "react";
import { t, type Locale } from "./i18n.js";
import type { ImportPreview, ItemStatus, PreviewGroup, PreviewItem, Resolution } from "./ipc.js";
import {
  autoIncluded,
  changedDependencies,
  changeLines,
  contentsLine,
  GROUPS,
  hasSomethingToImport,
  isChoosable,
  labelList,
  plan,
  planLine,
  resolutionsFor,
  writesSomething,
  type Choices,
  type GroupKey,
  type PreviewScreen,
} from "./importModel.js";
import { NoticeBox } from "./views.js";
import { unfitLines } from "./pageModel.js";

export interface ImportPreviewViewProps {
  locale: Locale;
  screen: PreviewScreen;
  onInclude: (id: string, include: boolean) => void;
  onResolution: (id: string, resolution: Resolution) => void;
  onGroupNew: (group: GroupKey, include: boolean) => void;
  onImport: () => void;
  onCancel: () => void;
  onRefresh: () => void;
}

export function StatusBadge({ locale, status }: { locale: Locale; status: ItemStatus }) {
  return <span className={`badge badge-${status}`}>{t(locale, `status.${status}`)}</span>;
}

interface Derived {
  auto: Map<string, string[]>;
  changedDeps: Map<string, string[]>;
}

function Notes({ lines }: { lines: string[] }) {
  if (lines.length === 0) return null;
  return (
    <ul className="item-notes">
      {lines.map((line, i) => (
        <li key={i}>{line}</li>
      ))}
    </ul>
  );
}

/** Contents, auto-inclusion and kept-dependency notes of an item. */
function itemNotes(
  locale: Locale,
  preview: ImportPreview,
  item: PreviewItem,
  d: Derived,
): { info: string[]; hints: string[] } {
  const info = item.contents ? [contentsLine(locale, item.contents)] : [];
  const hints: string[] = [];
  const needers = d.auto.get(item.id);
  if (needers !== undefined) {
    hints.push(
      needers.length === 0
        ? t(locale, "preview.autoBand")
        : t(locale, "preview.autoNeeded", { items: labelList(preview, needers) }),
    );
  }
  const kept = d.changedDeps.get(item.id);
  if (kept !== undefined) {
    hints.push(t(locale, "preview.needsChanged", { items: labelList(preview, kept) }));
  }
  return { info, hints };
}

function NewItem(p: {
  locale: Locale;
  preview: ImportPreview;
  item: PreviewItem;
  choices: Choices;
  derived: Derived;
  disabled: boolean;
  onInclude: (id: string, include: boolean) => void;
}) {
  const { locale, item } = p;
  const include = p.choices[item.id]?.include ?? true;
  const auto = !include && p.derived.auto.has(item.id);
  const { info, hints } = itemNotes(locale, p.preview, item, p.derived);
  return (
    <li className="import-item">
      <div className="item-head">
        <label className="item-check">
          <input
            type="checkbox"
            checked={include || auto}
            disabled={p.disabled || auto}
            onChange={(e) => p.onInclude(item.id, e.target.checked)}
          />
          <span className="item-label">{item.label}</span>
        </label>
        <StatusBadge locale={locale} status={item.status} />
      </div>
      <Notes lines={info} />
      {hints.length > 0 && (
        <div className="item-hints">
          <Notes lines={hints} />
        </div>
      )}
    </li>
  );
}

function ChangedItem(p: {
  locale: Locale;
  preview: ImportPreview;
  item: PreviewItem;
  choices: Choices;
  derived: Derived;
  disabled: boolean;
  onResolution: (id: string, resolution: Resolution) => void;
}) {
  const { locale, item } = p;
  const current = p.choices[item.id]?.resolution ?? "keep_local";
  const { info, hints } = itemNotes(locale, p.preview, item, p.derived);
  return (
    <li className="import-item">
      <fieldset className="item-resolution" disabled={p.disabled}>
        <legend className="item-head">
          <span className="item-label">{item.label}</span>
          <StatusBadge locale={locale} status={item.status} />
        </legend>
        <Notes lines={[...changeLines(locale, item.changes), ...info]} />
        <div className="resolutions">
          {resolutionsFor(item).map((r) => (
            <label key={r} className="resolution">
              <input
                type="radio"
                name={`resolution-${item.id}`}
                value={r}
                checked={current === r}
                onChange={() => p.onResolution(item.id, r)}
              />
              <span>{t(locale, `resolution.${r}`)}</span>
            </label>
          ))}
        </div>
        {hints.length > 0 && (
          <div className="item-hints">
            <Notes lines={hints} />
          </div>
        )}
      </fieldset>
    </li>
  );
}

function OtherItems({ locale, items }: { locale: Locale; items: PreviewItem[] }) {
  if (items.length === 0) return null;
  return (
    <details className="other-items">
      <summary>{t(locale, "preview.otherItems", { count: items.length })}</summary>
      <ul>
        {items.map((item) => (
          <li key={item.id} className="item-head">
            <span className="item-label">{item.label}</span>
            <StatusBadge locale={locale} status={item.status} />
          </li>
        ))}
      </ul>
    </details>
  );
}

function Group(p: {
  locale: Locale;
  groupKey: GroupKey;
  title: string;
  group: PreviewGroup;
  props: ImportPreviewViewProps;
  derived: Derived;
  disabled: boolean;
}) {
  const { locale, group } = p;
  const choosable = group.items.filter(isChoosable);
  const others = group.items.filter((i) => !isChoosable(i));
  const newCount = group.counts.new;
  const headingId = `group-${p.groupKey}`;
  const { screen } = p.props;
  return (
    <section className="import-group" aria-labelledby={headingId}>
      <div className="group-head">
        <h2 id={headingId}>{p.title}</h2>
        <span className="count">
          {t(locale, "preview.counts", {
            new: group.counts.new,
            changed: group.counts.changed,
            unchanged: group.counts.unchanged,
            localOnly: group.counts.localOnly,
          })}
        </span>
      </div>
      {newCount > 1 && (
        <div className="group-actions">
          <button
            type="button"
            disabled={p.disabled}
            onClick={() => p.props.onGroupNew(p.groupKey, true)}
          >
            {t(locale, "preview.selectAllNew")}
          </button>
          <button
            type="button"
            disabled={p.disabled}
            onClick={() => p.props.onGroupNew(p.groupKey, false)}
          >
            {t(locale, "preview.selectNoNew")}
          </button>
        </div>
      )}
      {choosable.length > 0 && (
        <ul className="import-items">
          {choosable.map((item) =>
            item.status === "new" ? (
              <NewItem
                key={item.id}
                locale={locale}
                preview={screen.preview}
                item={item}
                choices={screen.choices}
                derived={p.derived}
                disabled={p.disabled}
                onInclude={p.props.onInclude}
              />
            ) : (
              <ChangedItem
                key={item.id}
                locale={locale}
                preview={screen.preview}
                item={item}
                choices={screen.choices}
                derived={p.derived}
                disabled={p.disabled}
                onResolution={p.props.onResolution}
              />
            ),
          )}
        </ul>
      )}
      <OtherItems locale={locale} items={others} />
    </section>
  );
}

export function ImportPreviewView(props: ImportPreviewViewProps) {
  const { locale, screen } = props;
  const { preview } = screen;
  const heading = useRef<HTMLHeadingElement>(null);
  // Move the focus to the screen's heading when a (new) preview opens.
  useEffect(() => heading.current?.focus(), [preview.revision]);

  const busy = screen.busy !== null;
  const something = hasSomethingToImport(preview);
  const derived: Derived = {
    auto: autoIncluded(preview, screen.choices),
    changedDeps: changedDependencies(preview, screen.choices),
  };
  const planned = plan(preview, screen.choices);
  const writes = writesSomething(planned);

  return (
    <section className="import-preview" aria-labelledby="preview-title">
      <h1 id="preview-title" tabIndex={-1} ref={heading}>
        {t(locale, "preview.title", { band: preview.band.name })}
      </h1>
      <p className="intro">
        {t(locale, preview.bandExistsLocally ? "preview.introExisting" : "preview.introNew")}
      </p>
      {preview.warnings.length > 0 && (
        <details className="warnings">
          <summary>{t(locale, "preview.warnings", { count: preview.warnings.length })}</summary>
          <ul>
            {preview.warnings.map((w, i) => (
              <li key={i}>{w}</li>
            ))}
          </ul>
        </details>
      )}
      {preview.unfitPages.length > 0 && (
        <section className="unfit-pages" aria-labelledby="unfit-title">
          <h2 id="unfit-title">{t(locale, "unfit.title", { n: preview.unfitPages.length })}</h2>
          <p>{t(locale, "unfit.note")}</p>
          <ul>
            {unfitLines(locale, preview.unfitPages).map((line, i) => (
              <li key={i}>{line}</li>
            ))}
          </ul>
        </section>
      )}
      <div role="status" aria-live="polite" className="live-region">
        {screen.busy === "import" && (
          <NoticeBox notice={{ kind: "info", lines: [t(locale, "preview.importing")] }} />
        )}
        {screen.busy === "refresh" && (
          <NoticeBox notice={{ kind: "info", lines: [t(locale, "preview.refreshing")] }} />
        )}
        {!busy && screen.notice && <NoticeBox notice={screen.notice} />}
      </div>
      {screen.stale && (
        <p>
          <button type="button" className="primary" disabled={busy} onClick={props.onRefresh}>
            {t(locale, "preview.refresh")}
          </button>
        </p>
      )}

      {!something && (
        <section className="nothing" aria-labelledby="nothing-title">
          <h2 id="nothing-title">{t(locale, "preview.nothingTitle")}</h2>
          <p>{t(locale, "preview.nothingText")}</p>
          <p>
            <button type="button" className="primary" onClick={props.onCancel}>
              {t(locale, "preview.close")}
            </button>
          </p>
          {GROUPS.filter((g) => preview[g.key].items.length > 0).map((g) => (
            <section key={g.key} aria-labelledby={`nothing-${g.key}`}>
              <h3 id={`nothing-${g.key}`}>{t(locale, g.title)}</h3>
              <OtherItems locale={locale} items={preview[g.key].items} />
            </section>
          ))}
        </section>
      )}

      {something && (
        <>
          {GROUPS.filter((g) => preview[g.key].items.length > 0).map((g) => (
            <Group
              key={g.key}
              locale={locale}
              groupKey={g.key}
              title={t(locale, g.title)}
              group={preview[g.key]}
              props={props}
              derived={derived}
              disabled={busy}
            />
          ))}
          <footer className="import-footer">
            <p className="plan">{planLine(locale, planned)}</p>
            {!writes && <p className="hint">{t(locale, "preview.nothingSelected")}</p>}
            <div className="footer-actions">
              <button type="button" disabled={busy} onClick={props.onCancel}>
                {t(locale, "preview.cancel")}
              </button>
              <button
                type="button"
                className="primary"
                disabled={busy || !writes || screen.stale}
                onClick={props.onImport}
              >
                {t(locale, "preview.import")}
              </button>
            </div>
          </footer>
        </>
      )}
    </section>
  );
}
