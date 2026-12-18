// "Review changes" (M4.6, ADR-0019 §4.2/§4.3, ADR-0011): the dialog that lists what needs the
// musician's decision after a synchronization – items with different versions (keep mine, keep
// theirs, keep both) and a sync stopped by many removals (accept: they go to the trash, or
// restore). After every decision the app synchronizes so the decision reaches the band. Nothing
// is ever discarded silently; musicians never see Git terms (i18nReview.ts, gitTerms.test.ts).
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { t, type Locale } from "./i18n.js";
import {
  type BandEntry,
  type DesktopApi,
  type RemovalChoice,
  type RemovalReview,
  type ReviewList,
  type ReviewVersion,
  type VersionChoice,
  type VersionItem,
} from "./ipc.js";
import { ModalDialog } from "./editView.js";
import {
  authorText,
  createSyncQueue,
  decideRemovals,
  decideVersion,
  fieldText,
  itemName,
  itemTitle,
  recordKind,
  removalRows,
  removalText,
  valueText,
} from "./reviewModel.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

/** Record types whose copy can be named. */
const NAMED_COPIES: readonly string[] = ["song", "arrangement", "set", "show"];
/** Most removed items listed by name. */
const MAX_NAMED = 20;

export interface ReviewDialogProps {
  api: DesktopApi;
  locale: Locale;
  band: BandEntry;
  /** Closed; `changed`: a decision was made (the views load again). */
  onClose: (changed: boolean) => void;
  /** A synchronization after a decision finished (the views load again). */
  onSynced?: () => void;
  /** Tests: start with this list. */
  initial?: ReviewList;
}

export function ReviewDialog(p: ReviewDialogProps) {
  const { api, locale, band } = p;
  const [list, setList] = useState<ReviewList | null>(p.initial ?? null);
  const [failed, setFailed] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [busy, setBusy] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [names, setNames] = useState<Record<string, string>>({});
  const changed = useRef(false);
  const alive = useRef(true);
  const onSynced = useRef(p.onSynced);
  useEffect(() => {
    onSynced.current = p.onSynced;
  });
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const load = useCallback(async () => {
    try {
      const l = await api.reviewItems(band.id);
      if (alive.current) {
        setList(l);
        setFailed(false);
      }
    } catch {
      if (alive.current) setFailed(true);
    }
  }, [api, band.id]);

  useEffect(() => {
    if (p.initial === undefined) void load();
  }, [load, p.initial]);

  /** Synchronizes after a decision; decisions made meanwhile share one more run. */
  const requestSync = useMemo(
    () =>
      createSyncQueue(
        () => api.syncNow(band.id).then(() => undefined),
        (running) => {
          if (alive.current) setSyncing(running);
        },
        () => {
          if (alive.current) void load();
          onSynced.current?.();
        },
      ),
    [api, band.id, load],
  );

  const onVersion = async (item: VersionItem, choice: VersionChoice) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    const d = await decideVersion(api, locale, band.id, item, choice, names[item.id] ?? "");
    setNotice(d.notice);
    if (d.changed) {
      changed.current = true;
      requestSync();
    }
    await load();
    setBusy(false);
  };

  const onRemovals = async (review: RemovalReview, choice: RemovalChoice) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    const d = await decideRemovals(api, locale, band.id, review, choice, band.name);
    setNotice(d.notice);
    if (d.changed) {
      changed.current = true;
      requestSync();
    }
    await load();
    setBusy(false);
  };

  const versions = list?.versions ?? [];
  const removals = list?.removals ?? null;
  const empty = list !== null && versions.length === 0 && removals === null;
  return (
    <ModalDialog
      id="review-dialog"
      title={t(locale, "review.title", { band: band.name })}
      onCancel={() => p.onClose(changed.current)}
    >
      <div className="review-body">
        <div role="status" aria-live="polite" className="live-region">
          {notice && <NoticeBox notice={notice} />}
          {syncing && <p className="hint">{t(locale, "review.syncing")}</p>}
        </div>
        <p>{t(locale, "review.intro")}</p>
        {list === null && !failed && <p>{t(locale, "review.loading")}</p>}
        {failed && <p className="field-error">{t(locale, "review.loadFailed")}</p>}
        {empty && <p>{t(locale, "review.empty")}</p>}
        {versions.length > 0 && (
          <section aria-labelledby="review-versions">
            <h3 id="review-versions">{t(locale, "review.versions.title")}</h3>
            <p>{t(locale, "review.versions.intro")}</p>
            <ul className="review-list">
              {versions.map((item) => (
                <VersionCard
                  key={item.id}
                  locale={locale}
                  item={item}
                  busy={busy}
                  copyName={names[item.id] ?? ""}
                  onCopyName={(v) => setNames((n) => ({ ...n, [item.id]: v }))}
                  onChoose={(c) => void onVersion(item, c)}
                />
              ))}
            </ul>
          </section>
        )}
        {removals !== null && (
          <RemovalsCard
            locale={locale}
            review={removals}
            busy={busy}
            onChoose={(c) => void onRemovals(removals, c)}
          />
        )}
        <div className="form-actions">
          <button type="button" onClick={() => p.onClose(changed.current)}>
            {t(locale, "review.close")}
          </button>
        </div>
      </div>
    </ModalDialog>
  );
}

function VersionCard(p: {
  locale: Locale;
  item: VersionItem;
  busy: boolean;
  copyName: string;
  onCopyName: (v: string) => void;
  onChoose: (c: VersionChoice) => void;
}) {
  const { locale, item } = p;
  const id = useId();
  const name = itemName(locale, item);
  const whole = item.field === "";
  const mineLabel = t(locale, item.mineIsOwn ? "review.version.mine" : "review.version.minePlain");
  const theirsLabel = t(
    locale,
    item.mineIsOwn ? "review.version.theirs" : "review.version.theirsPlain",
  );
  return (
    <li className="review-item" aria-labelledby={`${id}-title`}>
      <p className="review-kind">
        <span className="badge">{recordKind(locale, item.recordType)}</span>
      </p>
      <h4 id={`${id}-title`}>{itemTitle(locale, item)}</h4>
      <p className="hint">
        {t(locale, `review.diff.${item.difference}`)}{" "}
        {t(locale, "review.item.field", { field: fieldText(locale, item.field) })}
      </p>
      <div className="review-versions">
        <VersionBox locale={locale} label={mineLabel} version={item.mine} whole={whole} />
        <VersionBox locale={locale} label={theirsLabel} version={item.theirs} whole={whole} />
      </div>
      <div className="form-actions">
        <button
          type="button"
          disabled={p.busy}
          aria-label={t(locale, "review.keepMineLabel", { name })}
          onClick={() => p.onChoose("keep_mine")}
        >
          {t(locale, "review.keepMine")}
        </button>
        <button
          type="button"
          disabled={p.busy}
          aria-label={t(locale, "review.keepTheirsLabel", { name })}
          onClick={() => p.onChoose("keep_theirs")}
        >
          {t(locale, "review.keepTheirs")}
        </button>
        {item.canKeepBoth && (
          <button
            type="button"
            disabled={p.busy}
            aria-label={t(locale, "review.keepBothLabel", { name })}
            aria-describedby={`${id}-both`}
            onClick={() => p.onChoose("keep_both")}
          >
            {t(locale, "review.keepBoth")}
          </button>
        )}
      </div>
      {item.canKeepBoth && (
        <div className="review-copy">
          <p id={`${id}-both`} className="hint">
            {t(locale, "review.keepBothHint")}
          </p>
          {NAMED_COPIES.includes(item.recordType) && (
            <div className="field wide">
              <label htmlFor={`${id}-copy`}>{t(locale, "review.copyName")}</label>
              <input
                id={`${id}-copy`}
                value={p.copyName}
                disabled={p.busy}
                aria-describedby={`${id}-copy-hint`}
                onChange={(e) => p.onCopyName(e.target.value)}
              />
              <p id={`${id}-copy-hint`} className="hint">
                {t(locale, "review.copyNameHint")}
              </p>
            </div>
          )}
        </div>
      )}
    </li>
  );
}

function VersionBox(p: { locale: Locale; label: string; version: ReviewVersion; whole: boolean }) {
  const { locale, version } = p;
  return (
    <section
      className={`review-version${version.active ? " review-active" : ""}`}
      aria-label={p.label}
    >
      <p>
        <strong>{p.label}</strong>
        {version.active && (
          <>
            {" "}
            <span className="badge badge-changed">{t(locale, "review.version.active")}</span>
          </>
        )}
      </p>
      <p className="review-value">{valueText(locale, version.value, p.whole)}</p>
      <p className="hint">{authorText(locale, version.by, version.atMs)}</p>
    </section>
  );
}

function RemovalsCard(p: {
  locale: Locale;
  review: RemovalReview;
  busy: boolean;
  onChoose: (c: RemovalChoice) => void;
}) {
  const { locale, review } = p;
  const rows = removalRows(locale, review);
  const shown = review.records.slice(0, MAX_NAMED);
  return (
    <section aria-labelledby="review-removals" className="review-removals">
      <h3 id="review-removals">{t(locale, "review.removals.title")}</h3>
      <p>{removalText(locale, review)}</p>
      {rows.length > 0 && (
        <>
          <h4>{t(locale, "review.removals.counts")}</h4>
          <dl className="facts review-counts">
            {rows.map((r) => (
              <div key={r.type}>
                <dt>{r.label}</dt>
                <dd>{r.text}</dd>
              </div>
            ))}
          </dl>
        </>
      )}
      {shown.length > 0 && (
        <>
          <h4>{t(locale, "review.removals.records")}</h4>
          <ul className="review-names">
            {shown.map((r) => (
              <li key={`${r.recordType}-${r.recordId}`}>
                <span className="badge">{recordKind(locale, r.recordType)}</span> {r.name}
              </li>
            ))}
          </ul>
          {review.records.length > shown.length && (
            <p className="hint">
              {t(locale, "review.removals.more", { n: review.records.length - shown.length })}
            </p>
          )}
        </>
      )}
      {review.decision !== null && (
        <p className="notice notice-info">
          {t(
            locale,
            review.decision === "accept"
              ? "review.removals.decided.accept"
              : "review.removals.decided.restore",
          )}
        </p>
      )}
      <div className="form-actions">
        <button
          type="button"
          disabled={p.busy}
          aria-describedby="review-accept-hint"
          onClick={() => p.onChoose("accept")}
        >
          {t(locale, "review.removals.accept")}
        </button>
        <button
          type="button"
          disabled={p.busy}
          aria-describedby="review-restore-hint"
          onClick={() => p.onChoose("restore")}
        >
          {t(locale, "review.removals.restore")}
        </button>
      </div>
      <p id="review-accept-hint" className="hint">
        {t(locale, "review.removals.acceptHint")}
      </p>
      <p id="review-restore-hint" className="hint">
        {t(locale, "review.removals.restoreHint")}
      </p>
    </section>
  );
}
