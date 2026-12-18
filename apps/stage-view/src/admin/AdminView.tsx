// Minimal local admin (backlog 2.7): status, load show, navigation, go to, pause, blackout, end
// show. No content editing. Presentational: state comes from the LiveClient, actions go out
// through the callbacks. Mouse and keyboard (native buttons/selects, visible focus) at 1920×1080.
import { useState, type CSSProperties, type ReactNode } from "react";
import type { Locale } from "../i18n.js";
import { t, type MessageKey } from "../i18n.js";
import type { ClientState } from "../live/client.js";
import type { Action, ShowSummary } from "../live/protocol.js";
import type { LivePosition, SnapshotBody } from "../model.js";
import {
  NAV_ACTIONS,
  adminAction,
  availability,
  gotoAction,
  outcomeText,
  positionInfo,
  startSetAction,
  type AdminActionKind,
} from "./actions.js";

/** Show list: `null` = loading, `"error"` = could not be read. */
export type ShowList = ShowSummary[] | null | "error";

export interface AdminViewProps {
  locale: Locale;
  cs: ClientState;
  shows: ShowList;
  onLoadShow: (showId: string) => void;
  onAction: (action: Action) => void;
  onRefreshShows: () => void;
}

const COLORS = {
  text: "#FFFFFF",
  muted: "#C8C8C8",
  panel: "#1E1E1E",
  border: "#5A5A5A",
  ok: "#7CFC7C",
  warn: "#FFC04D",
  bad: "#FF7070",
} as const;

const panel: CSSProperties = {
  background: COLORS.panel,
  border: `2px solid ${COLORS.border}`,
  borderRadius: 8,
  padding: "16px 20px",
  display: "flex",
  flexDirection: "column",
  gap: 12,
  minWidth: 0,
};

const h2: CSSProperties = { margin: 0, fontSize: 28 };

export function AdminView({
  locale,
  cs,
  shows,
  onLoadShow,
  onAction,
  onRefreshShows,
}: AdminViewProps) {
  const tr = (key: MessageKey, params?: Record<string, string | number>) => t(locale, key, params);
  const av = availability(cs);
  const outcome = cs.lastOutcome ? outcomeText(locale, cs.lastOutcome) : null;
  const connColor =
    cs.connection === "connected"
      ? COLORS.ok
      : cs.connection === "connecting"
        ? COLORS.warn
        : COLORS.bad;

  return (
    <div
      className="cs-admin"
      style={{
        boxSizing: "border-box",
        minHeight: "100vh",
        padding: 24,
        display: "flex",
        flexDirection: "column",
        gap: 20,
        color: COLORS.text,
        background: "#000000",
        fontSize: 22,
      }}
    >
      <header style={{ display: "flex", alignItems: "baseline", gap: 24 }}>
        <h1 style={{ margin: 0, fontSize: 34 }}>{tr("admin.title")}</h1>
        <span data-connection={cs.connection} style={{ color: connColor, fontWeight: 700 }}>
          ● {tr(`connection.${cs.connection}`)}
        </span>
        {cs.welcome && <span style={{ color: COLORS.muted }}>{cs.welcome.display_name}</span>}
      </header>

      <div
        role="status"
        aria-live="polite"
        className="cs-admin-message"
        data-tone={outcome?.tone}
        style={{
          ...panel,
          flexDirection: "row",
          minHeight: 34,
          borderColor: outcome ? (outcome.tone === "ok" ? COLORS.ok : COLORS.warn) : COLORS.border,
        }}
      >
        <strong>{tr("admin.message")}:</strong>
        <span>{outcome ? outcome.text : tr("status.none")}</span>
      </div>

      <div
        style={{
          display: "grid",
          gridTemplateColumns: "1fr 1.3fr 1fr",
          gap: 20,
          alignItems: "start",
        }}
      >
        <StatusPanel locale={locale} cs={cs} />
        <section style={panel} aria-labelledby="cs-admin-nav">
          <h2 id="cs-admin-nav" style={h2}>
            {tr("admin.navigation")}
          </h2>
          <NavButtons locale={locale} enabled={av.actions} onAction={onAction} />
          <EndShow locale={locale} enabled={av.actions.end_show} onAction={onAction} />
          <h2 style={{ ...h2, marginTop: 12 }}>{tr("admin.goto")}</h2>
          {cs.snapshot && cs.snapshotId === cs.state?.snapshot_id ? (
            <GotoPanel
              key={cs.snapshotId}
              locale={locale}
              snapshot={cs.snapshot}
              initial={cs.state?.position ?? null}
              enabled={av.goto}
              blackout={cs.state?.blackout ?? false}
              onAction={onAction}
            />
          ) : (
            <p style={{ margin: 0, color: COLORS.muted }}>{tr("goto.noShow")}</p>
          )}
        </section>
        <ShowsPanel
          locale={locale}
          shows={shows}
          enabled={av.loadShow}
          ready={av.ready}
          onLoadShow={onLoadShow}
          onRefreshShows={onRefreshShows}
        />
      </div>
    </div>
  );
}

function Row({ label, children, field }: { label: string; children: ReactNode; field: string }) {
  return (
    <>
      <dt style={{ color: COLORS.muted }}>{label}</dt>
      <dd style={{ margin: 0, fontWeight: 700 }} data-field={field}>
        {children}
      </dd>
    </>
  );
}

function StatusPanel({ locale, cs }: { locale: Locale; cs: ClientState }) {
  const tr = (key: MessageKey, params?: Record<string, string | number>) => t(locale, key, params);
  const s = cs.state;
  const pos = positionInfo(cs);
  const none = tr("status.none");
  return (
    <section style={panel} aria-labelledby="cs-admin-status">
      <h2 id="cs-admin-status" style={h2}>
        {tr("admin.status")}
      </h2>
      <dl
        style={{
          margin: 0,
          display: "grid",
          gridTemplateColumns: "auto 1fr",
          columnGap: 16,
          rowGap: 8,
        }}
      >
        <Row label={tr("status.connection")} field="connection">
          {tr(`connection.${cs.connection}`)}
        </Row>
        <Row label={tr("status.phase")} field="phase">
          {s ? tr(`phase.${s.phase}`) : none}
        </Row>
        <Row label={tr("status.revision")} field="revision">
          {s ? s.revision : none}
        </Row>
        <Row label={tr("status.set")} field="set">
          {pos ? `${pos.setLabel} (${pos.setNumber}/${pos.setCount})` : none}
        </Row>
        <Row label={tr("status.song")} field="song">
          {pos && pos.songNumber > 0
            ? `${pos.songTitle} (${pos.songNumber}/${pos.songCount})`
            : pos
              ? tr("goto.emptySet")
              : none}
        </Row>
        <Row label={tr("status.page")} field="page">
          {pos ? tr("status.pageValue", { page: pos.page, count: pos.pageCount }) : none}
        </Row>
        <Row label={tr("status.blackout")} field="blackout">
          {s ? tr(s.blackout ? "yes" : "no") : none}
        </Row>
        <Row label={tr("status.footSwitch")} field="foot-switch">
          {s ? tr(s.foot_switch.attached ? "footSwitch.attached" : "footSwitch.detached") : none}
        </Row>
      </dl>
      {s?.recovery && (
        <p
          data-field="recovery"
          style={{ margin: 0, padding: 12, border: `2px solid ${COLORS.bad}`, borderRadius: 6 }}
        >
          <strong>{tr("status.recovery")}:</strong>{" "}
          {tr("recovery.reason", { reason: s.recovery.reason })}
        </p>
      )}
    </section>
  );
}

function Button({
  children,
  disabled,
  onClick,
  name,
  wide = false,
  danger = false,
}: {
  children: ReactNode;
  disabled: boolean;
  onClick: () => void;
  name: string;
  wide?: boolean;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      className="cs-admin-button"
      data-action={name}
      disabled={disabled}
      onClick={onClick}
      style={{
        gridColumn: wide ? "1 / -1" : undefined,
        fontSize: 24,
        padding: "14px 16px",
        borderRadius: 6,
        border: `2px solid ${danger ? COLORS.bad : COLORS.border}`,
        background: disabled ? "#2A2A2A" : danger ? "#5A1414" : "#33415C",
        color: disabled ? "#8C8C8C" : COLORS.text,
        cursor: disabled ? "not-allowed" : "pointer",
      }}
    >
      {children}
    </button>
  );
}

function NavButtons({
  locale,
  enabled,
  onAction,
}: {
  locale: Locale;
  enabled: Record<AdminActionKind, boolean>;
  onAction: (a: Action) => void;
}) {
  return (
    <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
      {NAV_ACTIONS.map((kind) => (
        <Button
          key={kind}
          name={kind}
          wide={kind === "start"}
          disabled={!enabled[kind]}
          onClick={() => onAction(adminAction(kind))}
        >
          {t(locale, `action.${kind}`)}
        </Button>
      ))}
    </div>
  );
}

function EndShow({
  locale,
  enabled,
  onAction,
}: {
  locale: Locale;
  enabled: boolean;
  onAction: (a: Action) => void;
}) {
  const [confirming, setConfirming] = useState(false);
  if (!confirming || !enabled) {
    return (
      <div style={{ display: "grid" }}>
        <Button name="end_show" danger disabled={!enabled} onClick={() => setConfirming(true)}>
          {t(locale, "action.end_show")}
        </Button>
      </div>
    );
  }
  return (
    <div
      role="group"
      aria-label={t(locale, "action.end_confirm")}
      style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}
    >
      <strong style={{ gridColumn: "1 / -1", color: COLORS.warn }}>
        {t(locale, "action.end_confirm")}
      </strong>
      <Button
        name="end_show_confirm"
        danger
        disabled={false}
        onClick={() => {
          setConfirming(false);
          onAction(adminAction("end_show"));
        }}
      >
        {t(locale, "action.end_yes")}
      </Button>
      <Button name="end_show_cancel" disabled={false} onClick={() => setConfirming(false)}>
        {t(locale, "action.cancel")}
      </Button>
    </div>
  );
}

const selectStyle: CSSProperties = {
  fontSize: 22,
  padding: "8px 10px",
  borderRadius: 6,
  background: "#111111",
  color: COLORS.text,
  border: `2px solid ${COLORS.border}`,
  minWidth: 0,
  width: "100%",
};

function GotoPanel({
  locale,
  snapshot,
  initial,
  enabled,
  blackout,
  onAction,
}: {
  locale: Locale;
  snapshot: SnapshotBody;
  /** Preselected target: the position when the panel appears (show loaded / page opened). */
  initial: LivePosition | null;
  enabled: boolean;
  blackout: boolean;
  onAction: (a: Action) => void;
}) {
  const startSet = Math.max(0, Math.min(initial?.set_index ?? 0, snapshot.sets.length - 1));
  const startEntries = snapshot.sets[startSet]?.entries ?? [];
  const startEntry = Math.max(
    0,
    startEntries.findIndex((e) => e.entry_id === initial?.entry_id),
  );
  const startPages = Math.max(1, startEntries[startEntry]?.page_ids.length ?? 1);
  const [setIndex, setSetIndex] = useState(startSet);
  const [entryIndex, setEntryIndex] = useState(startEntry);
  const [page, setPage] = useState(Math.min(Math.max(1, initial?.page ?? 1), startPages));
  const set = snapshot.sets[setIndex];
  const entries = set?.entries ?? [];
  const entry = entries[entryIndex];
  const pageCount = Math.max(1, entry?.page_ids.length ?? 1);
  const label = (text: string, id: string) => (
    <label htmlFor={id} style={{ color: COLORS.muted }}>
      {text}
    </label>
  );
  return (
    <div
      style={{
        display: "grid",
        gridTemplateColumns: "auto 1fr",
        gap: 10,
        alignItems: "center",
      }}
    >
      {label(t(locale, "goto.set"), "cs-goto-set")}
      <select
        id="cs-goto-set"
        style={selectStyle}
        value={setIndex}
        onChange={(e) => {
          setSetIndex(Number(e.target.value));
          setEntryIndex(0);
          setPage(1);
        }}
      >
        {snapshot.sets.map((s, i) => (
          <option key={i} value={i}>
            {`${i + 1} · ${s.label}`}
          </option>
        ))}
      </select>
      {label(t(locale, "goto.song"), "cs-goto-song")}
      <select
        id="cs-goto-song"
        style={selectStyle}
        value={entryIndex}
        onChange={(e) => {
          setEntryIndex(Number(e.target.value));
          setPage(1);
        }}
      >
        {entries.length === 0 ? (
          <option value={0}>{t(locale, "goto.emptySet")}</option>
        ) : (
          entries.map((e, i) => (
            <option key={e.entry_id} value={i}>
              {`${i + 1} · ${e.title}`}
            </option>
          ))
        )}
      </select>
      {label(t(locale, "goto.page"), "cs-goto-page")}
      <select
        id="cs-goto-page"
        style={selectStyle}
        value={page}
        onChange={(e) => setPage(Number(e.target.value))}
      >
        {Array.from({ length: pageCount }, (_, i) => (
          <option key={i} value={i + 1}>
            {`${i + 1} / ${pageCount}`}
          </option>
        ))}
      </select>
      <div
        style={{ gridColumn: "1 / -1", display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}
      >
        <Button
          name="goto"
          disabled={!enabled}
          onClick={() => onAction(gotoAction(setIndex, entry?.entry_id ?? null, page))}
        >
          {t(locale, "action.goto")}
        </Button>
        <Button
          name="start_set"
          disabled={!enabled}
          onClick={() => onAction(startSetAction(setIndex))}
        >
          {t(locale, "action.start_set")}
        </Button>
      </div>
      {blackout && (
        <p style={{ gridColumn: "1 / -1", margin: 0, color: COLORS.warn }}>
          {t(locale, "goto.blockedBlackout")}
        </p>
      )}
    </div>
  );
}

function ShowsPanel({
  locale,
  shows,
  enabled,
  ready,
  onLoadShow,
  onRefreshShows,
}: {
  locale: Locale;
  shows: ShowList;
  enabled: boolean;
  ready: boolean;
  onLoadShow: (id: string) => void;
  onRefreshShows: () => void;
}) {
  return (
    <section style={panel} aria-labelledby="cs-admin-shows">
      <h2 id="cs-admin-shows" style={h2}>
        {t(locale, "admin.shows")}
      </h2>
      {ready && !enabled && (
        <p style={{ margin: 0, color: COLORS.muted }}>{t(locale, "shows.onlyIdle")}</p>
      )}
      {shows === "error" && (
        <p style={{ margin: 0, color: COLORS.bad }}>{t(locale, "shows.failed")}</p>
      )}
      {Array.isArray(shows) && shows.length === 0 && (
        <p style={{ margin: 0, color: COLORS.muted }}>{t(locale, "shows.empty")}</p>
      )}
      {Array.isArray(shows) && shows.length > 0 && (
        <ul style={{ listStyle: "none", margin: 0, padding: 0, display: "grid", gap: 10 }}>
          {shows.map((s) => (
            <li
              key={s.id}
              data-show-id={s.id}
              style={{
                display: "grid",
                gridTemplateColumns: "1fr auto",
                gap: 12,
                alignItems: "center",
              }}
            >
              <span>
                <strong>{s.name}</strong>
                <br />
                <span style={{ color: COLORS.muted }}>
                  {t(locale, "shows.sets", { count: s.set_count })}
                </span>
              </span>
              <Button name="load_show" disabled={!enabled} onClick={() => onLoadShow(s.id)}>
                {t(locale, "shows.load")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div style={{ display: "grid" }}>
        <Button name="refresh_shows" disabled={false} onClick={onRefreshShows}>
          {t(locale, "shows.refresh")}
        </Button>
      </div>
    </section>
  );
}
