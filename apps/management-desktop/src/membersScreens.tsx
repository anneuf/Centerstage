// Members (M3.9b, ADR-0007 M3.9a amendment; owner 2026-12-15): the band's members with name,
// instruments, role and whether they are in the band. "Left the band" (`active: false`, the
// member and their content stay) is the normal way out; "Delete…" is a secondary action that
// names what goes to the trash with the member, and can be undone. Also the band's "Content
// without a page" (members' own versions whose band page was deleted: assign to a page or
// remove, both undoable) and the "Edit for: Band / <member>" choice used by the song editor and
// the page list (until M4 the desktop user picks the member they edit for).
// M4.5c: in a shared band, "Remove…" takes a member's access to the band library away at the
// server (with a confirmation); they stay listed as having left. "Left the band" stays primary.
import { useCallback, useEffect, useId, useState } from "react";
import { t, type Locale } from "./i18n.js";
import {
  fieldErrorsOf,
  fitReportOf,
  toCommandError,
  type DesktopApi,
  type InvitationView,
  type MemberSummary,
  type PageSummary,
  type PersonalItem,
  type PersonalTarget,
  type UndoEntry,
  type Usage,
} from "./ipc.js";
import { fieldMessages } from "./editModel.js";
import { ModalDialog } from "./editView.js";
import { InviteDialog, hostNameOf, useBandSharing } from "./sharingScreens.js";
import { stopNotice } from "./sharingModel.js";
import { previewText, unfitReason } from "./pageModel.js";
import {
  ROLES,
  emptyMemberForm,
  itemText,
  kindText,
  memberContentText,
  memberDeleteBlockers,
  memberDeleteLines,
  memberFacts,
  memberForm,
  memberInput,
  memberOptions,
  membersInOrder,
  roleText,
  withActive,
  type MemberForm,
} from "./personalModel.js";
import { errorNotice, type Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

// ---------------------------------------------------------------------------------------------
// "Edit for" choice

/** Loads the band's members (again when `reloadToken` changes); `null` while loading. */
export function useMembers(
  api: DesktopApi,
  bandId: string | null,
  reloadToken: number,
): MemberSummary[] | null {
  const [list, setList] = useState<MemberSummary[] | null>(null);
  useEffect(() => {
    if (bandId === null) {
      setList(null);
      return;
    }
    let alive = true;
    api
      .memberList(bandId)
      .then((l) => alive && setList(l))
      .catch(() => alive && setList([]));
    return () => {
      alive = false;
    };
  }, [api, bandId, reloadToken]);
  return list;
}

/** "Edit for: Band (shared) / <member>" (`value` `null` = the band). */
export function EditForPicker(p: {
  locale: Locale;
  members: readonly MemberSummary[] | null;
  value: string | null;
  onChange: (memberId: string | null) => void;
  disabled?: boolean;
}) {
  const id = useId();
  const { locale } = p;
  const options = memberOptions(locale, p.members ?? []);
  const known = p.value === null || options.some((o) => o.value === p.value);
  return (
    <div className="edit-for">
      <label htmlFor={id}>{t(locale, "editFor.label")}</label>
      <select
        id={id}
        className="edit-for-select"
        value={known ? (p.value ?? "") : ""}
        disabled={p.disabled === true || p.members === null}
        onChange={(e) => p.onChange(e.target.value === "" ? null : e.target.value)}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      <span className="hint">
        {t(locale, p.value === null ? "editFor.hintBand" : "editFor.hintMember")}
      </span>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Members screen

export interface MembersScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  reloadToken: number;
  /** "Share this band…" (B.7): goes to Settings, where the band is shared; absent: no button. */
  onShare?: (() => void) | undefined;
  /** An edit was saved (its undo entry, `null` if nothing changed). */
  onEdited: (undo: UndoEntry | null) => void;
}

type FormState = {
  /** `null`: a new member. */
  member: MemberSummary | null;
  form: MemberForm;
  busy: boolean;
  nameMessages: string[];
  instrumentMessages: string[];
  notice: Notice | null;
};

type DeleteState = {
  member: MemberSummary;
  usage: Usage | null;
  busy: boolean;
  notice: Notice | null;
};

/** An unshared band: members cannot be invited yet (B.7). */
export function ShareFirstHint(p: { locale: Locale; onShare?: (() => void) | undefined }) {
  return (
    <div className="hint share-first">
      <p>{t(p.locale, "members.shareFirst")}</p>
      {p.onShare !== undefined && (
        <button type="button" onClick={p.onShare}>
          {t(p.locale, "members.shareFirstButton")}
        </button>
      )}
    </div>
  );
}

export function MembersScreen(p: MembersScreenProps) {
  const { api, locale, bandId } = p;
  const [own, setOwn] = useState(0);
  const members = useMembers(api, bandId, p.reloadToken + own);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<FormState | null>(null);
  const [del, setDel] = useState<DeleteState | null>(null);

  const reload = () => setOwn((n) => n + 1);
  // Sharing (M4.5b): invites only once the band is shared.
  const [sharing] = useBandSharing(api, bandId, p.reloadToken + own);
  const remote = sharing !== null && sharing.bandId === bandId ? sharing.remote : null;
  const [invite, setInvite] = useState<{
    member: MemberSummary | null;
    again: boolean;
    login?: string | undefined;
  } | null>(null);
  // GitHub: invitations the members have not accepted yet, or that expired (M4.9b).
  const [invitations, setInvitations] = useState<InvitationView[]>([]);
  const hasRemote = remote !== null;
  useEffect(() => {
    if (!hasRemote) {
      setInvitations([]);
      return;
    }
    let alive = true;
    Promise.resolve()
      .then(() => api.memberInvitations(bandId))
      .then(
        (l) => alive && setInvitations(l),
        () => alive && setInvitations([]),
      );
    return () => {
      alive = false;
    };
  }, [api, bandId, hasRemote, p.reloadToken, own]);
  const [remove, setRemove] = useState<{ member: MemberSummary; busy: boolean } | null>(null);

  /** "Remove…" (M4.5c): access at the band's server goes, the member stays (left). */
  const onRemove = async () => {
    if (remove === null || remove.busy || remote === null) return;
    const m = remove.member;
    setRemove({ member: m, busy: true });
    setNotice(null);
    try {
      const r = await api.removeBandMember(bandId, m.id, m.revision);
      setNotice({
        kind: "success",
        lines: [
          t(locale, "remove.done", { name: m.displayName }),
          ...(r.synced ? [] : [t(locale, "remove.notSynced")]),
        ],
      });
    } catch (e) {
      const err = toCommandError(e);
      setNotice(
        err.code === "stale_record"
          ? { kind: "error", lines: [t(locale, "members.stale")] }
          : stopNotice(locale, err, { host: remote.hostName }),
      );
    }
    setRemove(null);
    reload();
  };

  const openForm = (member: MemberSummary | null) => {
    setNotice(null);
    setForm({
      member,
      form: member === null ? emptyMemberForm() : memberForm(member),
      busy: false,
      nameMessages: [],
      instrumentMessages: [],
      notice: null,
    });
  };

  const onSave = async () => {
    if (form === null || form.busy) return;
    setForm({ ...form, busy: true, notice: null });
    const input = memberInput(form.form);
    try {
      const edited =
        form.member === null
          ? await api.createMember(bandId, input)
          : await api.updateMember(bandId, form.member.id, form.member.revision, input);
      setForm(null);
      p.onEdited(edited.undo);
      reload();
    } catch (e) {
      const err = toCommandError(e);
      const fields = fieldErrorsOf(err);
      const name = fields.filter((f) => f.field === "displayName");
      const instruments = fields.filter((f) => f.field.startsWith("instruments"));
      setForm(
        (f) =>
          f && {
            ...f,
            busy: false,
            nameMessages: fieldMessages(locale, "displayName", name),
            instrumentMessages: fieldMessages(locale, "instruments", instruments),
            notice:
              err.code === "invalid_input" && name.length + instruments.length > 0
                ? null
                : err.code === "stale_record"
                  ? { kind: "error", lines: [t(locale, "members.stale")] }
                  : errorNotice(err, locale),
          },
      );
      if (err.code === "stale_record") reload();
    }
  };

  /** "Left the band" / "Back in the band": `active` only, everything else stays. */
  const onActive = async (m: MemberSummary, active: boolean) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const edited = await api.updateMember(bandId, m.id, m.revision, withActive(m, active));
      p.onEdited(edited.undo);
      reload();
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
      reload();
    } finally {
      setBusy(false);
    }
  };

  const openDelete = async (m: MemberSummary) => {
    setNotice(null);
    setDel({ member: m, usage: null, busy: false, notice: null });
    try {
      const usage = await api.memberUsage(bandId, m.id);
      setDel((d) => (d !== null && d.member.id === m.id ? { ...d, usage } : d));
    } catch (e) {
      setDel((d) => d && { ...d, notice: errorNotice(toCommandError(e), locale) });
    }
  };

  const onDelete = async () => {
    if (del === null || del.busy) return;
    setDel({ ...del, busy: true, notice: null });
    try {
      const entry = await api.deleteMember(bandId, del.member.id, del.member.revision);
      setDel(null);
      p.onEdited(entry);
      reload();
    } catch (e) {
      const err = toCommandError(e);
      const usage = err.details !== undefined && "usage" in err.details ? err.details.usage : null;
      setDel(
        (d) =>
          d && {
            ...d,
            busy: false,
            usage: usage ?? d.usage,
            notice: err.code === "in_use" ? null : errorNotice(err, locale),
          },
      );
      reload();
    }
  };

  const ordered = members === null ? null : membersInOrder(members);
  return (
    <section className="members" aria-labelledby="members-title">
      <h1 id="members-title">{t(locale, "members.title")}</h1>
      <p className="intro">{t(locale, "members.intro")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      {sharing !== null && sharing.bandId === bandId && remote === null && (
        <ShareFirstHint locale={locale} onShare={p.onShare} />
      )}
      <div className="section-head">
        <button
          type="button"
          className="primary"
          disabled={busy || form !== null}
          onClick={() => openForm(null)}
        >
          {t(locale, "members.add")}
        </button>
        {remote !== null && (
          <button
            type="button"
            disabled={busy || form !== null}
            onClick={() => setInvite({ member: null, again: false })}
          >
            {t(locale, "invite.newMember")}
          </button>
        )}
      </div>
      {form !== null && form.member === null && (
        <MemberFormView
          locale={locale}
          state={form}
          onChange={(f) => setForm((s) => s && { ...s, form: f })}
          onSave={() => void onSave()}
          onCancel={() => setForm(null)}
        />
      )}
      {ordered === null && <p>{t(locale, "members.loading")}</p>}
      {ordered !== null && ordered.length === 0 && <p>{t(locale, "members.empty")}</p>}
      {ordered !== null && ordered.length > 0 && (
        <ul className="member-list" aria-label={t(locale, "members.listLabel")}>
          {ordered.map((m) => (
            <li key={m.id} className={`member-row${m.active ? "" : " member-left"}`}>
              <div className="member-head">
                <span className="member-name">{m.displayName}</span>
                {!m.active && <span className="badge badge-left">{t(locale, "members.left")}</span>}
                <span className="member-facts">{memberFacts(locale, m)}</span>
                <span className="member-content">{memberContentText(locale, m)}</span>
                {remote !== null && (
                  <span className="member-host">{hostAccountText(locale, m, remote.host)}</span>
                )}
                {remote !== null && invitationOf(m, remote.host, invitations) !== null && (
                  <span
                    className={`badge ${invitationOf(m, remote.host, invitations)?.expired === true ? "badge-expired" : "badge-pending"}`}
                  >
                    {t(
                      locale,
                      invitationOf(m, remote.host, invitations)?.expired === true
                        ? "github.inviteExpired"
                        : "github.invitePending",
                      { host: remote.hostName },
                    )}
                  </span>
                )}
              </div>
              {form !== null && form.member?.id === m.id ? (
                <MemberFormView
                  locale={locale}
                  state={form}
                  onChange={(f) => setForm((s) => s && { ...s, form: f })}
                  onSave={() => void onSave()}
                  onCancel={() => setForm(null)}
                />
              ) : (
                <div className="member-actions">
                  <button
                    type="button"
                    disabled={busy || form !== null}
                    aria-label={t(locale, "members.editLabel", { name: m.displayName })}
                    onClick={() => openForm(m)}
                  >
                    {t(locale, "members.edit")}
                  </button>
                  <button
                    type="button"
                    className={m.active ? "member-leave" : "member-back"}
                    disabled={busy || form !== null}
                    aria-label={t(locale, m.active ? "members.leaveLabel" : "members.backLabel", {
                      name: m.displayName,
                    })}
                    onClick={() => void onActive(m, !m.active)}
                  >
                    {t(locale, m.active ? "members.leave" : "members.back")}
                  </button>
                  {remote !== null && m.active && (
                    <InviteButton
                      locale={locale}
                      member={m}
                      host={remote.host}
                      invitation={invitationOf(m, remote.host, invitations)}
                      disabled={busy || form !== null}
                      onInvite={(again, login) => setInvite({ member: m, again, login })}
                    />
                  )}
                  {remote !== null && removableAt(m, remote.host, remote.login) && (
                    <button
                      type="button"
                      className="link-button member-remove"
                      disabled={busy || form !== null}
                      aria-label={t(locale, "remove.buttonLabel", { name: m.displayName })}
                      onClick={() => setRemove({ member: m, busy: false })}
                    >
                      {t(locale, "remove.button")}
                    </button>
                  )}
                  <button
                    type="button"
                    className="link-button member-delete"
                    disabled={busy || form !== null}
                    aria-label={t(locale, "members.deleteLabel", { name: m.displayName })}
                    onClick={() => void openDelete(m)}
                  >
                    {t(locale, "members.delete")}
                  </button>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
      <UnreferencedSection
        api={api}
        locale={locale}
        bandId={bandId}
        memberId={null}
        reloadToken={p.reloadToken + own}
        onEdited={(u) => {
          p.onEdited(u);
          reload();
        }}
      />
      {invite !== null && remote !== null && (
        <InviteDialog
          api={api}
          locale={locale}
          bandId={bandId}
          hostName={remote.hostName}
          member={invite.member}
          again={invite.again}
          initialLogin={invite.login}
          onInvited={reload}
          onClose={() => setInvite(null)}
        />
      )}
      {remove !== null && remote !== null && (
        <MemberRemoveDialog
          locale={locale}
          member={remove.member}
          host={remote.host}
          hostName={remote.hostName}
          busy={remove.busy}
          onConfirm={() => void onRemove()}
          onCancel={() => setRemove(null)}
        />
      )}
      {del !== null && (
        <MemberDeleteDialog
          locale={locale}
          state={del}
          onConfirm={() => void onDelete()}
          onCancel={() => setDel(null)}
        />
      )}
    </section>
  );
}

/** The member's account at the band's host, or that they are not invited yet. */
export function hostAccountText(locale: Locale, m: MemberSummary, host: string): string {
  const account = (m.hostAccounts ?? []).find((a) => a.host === host);
  const hostName = hostNameOf(host);
  return account === undefined
    ? t(locale, "members.notInvited", { host: hostName })
    : t(locale, "members.hostAccount", { login: account.login, host: hostName });
}

/**
 * Whether "Remove…" applies (M4.5c): the member has an account at the band's server and is not
 * this computer's own account (`ownLogin`; the app refuses that too).
 */
export function removableAt(m: MemberSummary, host: string, ownLogin: string): boolean {
  return (m.hostAccounts ?? []).some(
    (a) => a.host === host && a.login.toLowerCase() !== ownLogin.toLowerCase(),
  );
}

/** Confirmation of "Remove…": what goes (access at the server) and what stays. */
export function MemberRemoveDialog(p: {
  locale: Locale;
  member: MemberSummary;
  host: string;
  hostName: string;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale, member } = p;
  const login = (member.hostAccounts ?? []).find((a) => a.host === p.host)?.login ?? "";
  return (
    <ModalDialog
      id="member-remove-dialog"
      title={t(locale, "remove.title", { name: member.displayName })}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{t(locale, "remove.text", { login, host: p.hostName })}</p>
      <p>{t(locale, "remove.keep", { name: member.displayName })}</p>
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "remove.cancel")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onConfirm}>
          {t(locale, "remove.confirm")}
        </button>
      </div>
    </ModalDialog>
  );
}

/** The member's open invitation at the band's host (matched by their login there). */
export function invitationOf(
  m: MemberSummary,
  host: string,
  invitations: readonly InvitationView[],
): InvitationView | null {
  const account = (m.hostAccounts ?? []).find((a) => a.host === host);
  if (account === undefined) return null;
  return invitations.find((i) => i.login.toLowerCase() === account.login.toLowerCase()) ?? null;
}

/**
 * "Invite…" (no account at the band's host yet), "Send the invite again" or, for an expired
 * invitation on GitHub, "Invite again" (a new invitation for the same account).
 */
function InviteButton(p: {
  locale: Locale;
  member: MemberSummary;
  host: string;
  invitation: InvitationView | null;
  disabled: boolean;
  onInvite: (again: boolean, login?: string) => void;
}) {
  const { locale, member } = p;
  const again = (member.hostAccounts ?? []).some((a) => a.host === p.host);
  if (p.invitation?.expired === true) {
    const login = p.invitation.login;
    return (
      <button
        type="button"
        disabled={p.disabled}
        aria-label={t(locale, "github.inviteAgainLabel", { name: member.displayName })}
        onClick={() => p.onInvite(false, login)}
      >
        {t(locale, "github.inviteAgain")}
      </button>
    );
  }
  return (
    <button
      type="button"
      disabled={p.disabled}
      aria-label={t(locale, again ? "invite.againLabel" : "invite.buttonLabel", {
        name: member.displayName,
      })}
      onClick={() => p.onInvite(again)}
    >
      {t(locale, again ? "invite.again" : "invite.button")}
    </button>
  );
}

function MemberFormView(p: {
  locale: Locale;
  state: FormState;
  onChange: (f: MemberForm) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const { locale, state } = p;
  const f = state.form;
  const base = useId();
  const nameErr = state.nameMessages.length > 0;
  const instErr = state.instrumentMessages.length > 0;
  return (
    <form
      className="edit-form member-form"
      noValidate
      aria-label={t(locale, state.member === null ? "members.formNew" : "members.formEdit")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!state.busy) p.onSave();
      }}
    >
      {state.notice && <NoticeBox notice={state.notice} />}
      <div className="form-grid">
        <div className="field wide">
          <label htmlFor={`${base}-name`}>{t(locale, "members.name")}</label>
          <input
            id={`${base}-name`}
            value={f.displayName}
            autoFocus
            disabled={state.busy}
            aria-invalid={nameErr}
            aria-describedby={nameErr ? `${base}-name-msg` : undefined}
            onChange={(e) => p.onChange({ ...f, displayName: e.target.value })}
          />
          {nameErr && (
            <p id={`${base}-name-msg`} className="field-error">
              {state.nameMessages.join(" ")}
            </p>
          )}
        </div>
        <div className="field wide">
          <label htmlFor={`${base}-inst`}>{t(locale, "members.instruments")}</label>
          <input
            id={`${base}-inst`}
            value={f.instruments}
            disabled={state.busy}
            aria-invalid={instErr}
            aria-describedby={`${base}-inst-hint`}
            onChange={(e) => p.onChange({ ...f, instruments: e.target.value })}
          />
          <p id={`${base}-inst-hint`} className="hint">
            {t(locale, "members.instrumentsHint")}
          </p>
          {instErr && <p className="field-error">{state.instrumentMessages.join(" ")}</p>}
        </div>
        <div className="field">
          <label htmlFor={`${base}-role`}>{t(locale, "members.roleLabel")}</label>
          <select
            id={`${base}-role`}
            value={f.role}
            disabled={state.busy}
            onChange={(e) => p.onChange({ ...f, role: e.target.value as MemberForm["role"] })}
          >
            {ROLES.map((r) => (
              <option key={r} value={r}>
                {roleText(locale, r)}
              </option>
            ))}
          </select>
          <p className="hint">{t(locale, "members.roleHint")}</p>
        </div>
      </div>
      <div className="form-actions">
        <button type="submit" className="primary" disabled={state.busy}>
          {t(locale, state.member === null ? "members.create" : "members.save")}
        </button>
        <button type="button" disabled={state.busy} onClick={p.onCancel}>
          {t(locale, "members.cancel")}
        </button>
      </div>
    </form>
  );
}

function MemberDeleteDialog(p: {
  locale: Locale;
  state: DeleteState;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale, state } = p;
  const blockers = state.usage === null ? [] : memberDeleteBlockers(locale, state.usage);
  const blocked = blockers.length > 0;
  return (
    <ModalDialog
      id="member-delete-dialog"
      title={t(locale, "members.delete.title", { name: state.member.displayName })}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <div role="status" aria-live="polite" className="live-region">
        {state.notice && <NoticeBox notice={state.notice} />}
      </div>
      {state.usage === null ? (
        <p>{t(locale, "members.loading")}</p>
      ) : (
        <>
          {state.member.active && <p className="hint">{t(locale, "members.delete.leaveFirst")}</p>}
          {memberDeleteLines(locale, state.usage).map((line) => (
            <p key={line}>{line}</p>
          ))}
          {blocked ? (
            blockers.map((line) => (
              <p key={line} className="field-error">
                {line}
              </p>
            ))
          ) : (
            <p>{t(locale, "members.delete.undo")}</p>
          )}
        </>
      )}
      <div className="form-actions">
        <button type="button" autoFocus disabled={state.busy} onClick={p.onCancel}>
          {t(locale, blocked ? "delete.close" : "delete.cancel")}
        </button>
        {!blocked && (
          <button
            type="button"
            className="danger"
            disabled={state.busy || state.usage === null}
            onClick={p.onConfirm}
          >
            {t(locale, "members.delete.confirm")}
          </button>
        )}
      </div>
    </ModalDialog>
  );
}

// ---------------------------------------------------------------------------------------------
// Content without a page (unreferenced, ADR-0007)

export interface UnreferencedSectionProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  /** One member's content, or every member's (`null`). */
  memberId: string | null;
  /** Only content of this arrangement (the member-mode page list). */
  arrangementId?: string;
  reloadToken: number;
  onEdited: (undo: UndoEntry | null) => void;
}

/**
 * Members' own versions whose band page was deleted: never deleted or re-attached by the app;
 * here they can be assigned to a page (or the whole song) of their arrangement, or removed
 * (to the trash; Undo brings them back).
 */
export function UnreferencedSection(p: UnreferencedSectionProps) {
  const { api, locale, bandId } = p;
  const [items, setItems] = useState<PersonalItem[] | null>(null);
  const [own, setOwn] = useState(0);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [assigning, setAssigning] = useState<PersonalItem | null>(null);
  const [removing, setRemoving] = useState<PersonalItem | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .unreferencedPersonal(bandId, p.memberId)
      .then((l) => alive && setItems(l))
      .catch((e: unknown) => alive && setNotice(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
  }, [api, bandId, p.memberId, p.reloadToken, own]);

  const shown =
    items === null
      ? null
      : items.filter((i) => p.arrangementId === undefined || i.arrangementId === p.arrangementId);

  const done = (undo: UndoEntry | null) => {
    p.onEdited(undo);
    setOwn((n) => n + 1);
  };

  const onRemove = async () => {
    if (removing === null || removing.revision === null || busy) return;
    setBusy(true);
    try {
      const entry = await api.deletePersonal(bandId, removing.id, removing.revision);
      setRemoving(null);
      done(entry);
    } catch (e) {
      setRemoving(null);
      setNotice(errorNotice(toCommandError(e), locale));
      setOwn((n) => n + 1);
    } finally {
      setBusy(false);
    }
  };

  if (shown === null || (shown.length === 0 && notice === null)) return null;
  return (
    <section className="unreferenced" aria-labelledby="unreferenced-title">
      <h2 id="unreferenced-title">{t(locale, "unreferenced.title")}</h2>
      <p className="hint">{t(locale, "unreferenced.hint")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      <ul className="page-list">
        {shown.map((i) => (
          <li key={i.id} className="page-row unreferenced-row">
            <div className="page-head">
              <span className="page-number">{i.memberName ?? "–"}</span>
              <span className="page-preview">
                {itemText(locale, i)} · {kindText(locale, i.kind)}
                {i.preview ? ` · ${i.preview}` : ""}
              </span>
            </div>
            <div className="page-actions">
              <button
                type="button"
                className="primary"
                disabled={busy || i.revision === null}
                aria-label={t(locale, "unreferenced.assignLabel", { what: itemText(locale, i) })}
                onClick={() => {
                  setNotice(null);
                  setAssigning(i);
                }}
              >
                {t(locale, "unreferenced.assign")}
              </button>
              <button
                type="button"
                className="danger"
                disabled={busy || i.revision === null || i.hasDraft}
                aria-label={t(locale, "unreferenced.removeLabel", { what: itemText(locale, i) })}
                onClick={() => {
                  setNotice(null);
                  setRemoving(i);
                }}
              >
                {t(locale, "unreferenced.remove")}
              </button>
            </div>
          </li>
        ))}
      </ul>
      {assigning !== null && (
        <AssignToPageDialog
          api={api}
          locale={locale}
          bandId={bandId}
          item={assigning}
          onCancel={() => setAssigning(null)}
          onDone={(undo) => {
            setAssigning(null);
            done(undo);
          }}
        />
      )}
      {removing !== null && (
        <ModalDialog
          id="unreferenced-remove"
          title={t(locale, "unreferenced.removeTitle")}
          onCancel={() => setRemoving(null)}
          role="alertdialog"
        >
          <p>{itemText(locale, removing)}</p>
          <p>{t(locale, "unreferenced.removeText")}</p>
          <div className="form-actions">
            <button type="button" autoFocus disabled={busy} onClick={() => setRemoving(null)}>
              {t(locale, "delete.cancel")}
            </button>
            <button
              type="button"
              className="danger"
              disabled={busy}
              onClick={() => void onRemove()}
            >
              {t(locale, "unreferenced.removeConfirm")}
            </button>
          </div>
        </ModalDialog>
      )}
    </section>
  );
}

/** Assign one item to a page of its arrangement, or to the whole song (retarget). */
function AssignToPageDialog(p: {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  item: PersonalItem;
  onCancel: () => void;
  onDone: (undo: UndoEntry | null) => void;
}) {
  const { api, locale, bandId, item } = p;
  const [pages, setPages] = useState<PageSummary[] | null>(null);
  const [target, setTarget] = useState("song");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const id = useId();

  useEffect(() => {
    let alive = true;
    api
      .pageList(bandId, item.arrangementId)
      .then((l) => {
        if (!alive) return;
        setPages(l.pages);
        const first = l.pages[0];
        if (first) setTarget(first.id);
      })
      .catch((e: unknown) => alive && setNotice(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
  }, [api, bandId, item.arrangementId, locale]);

  const onAssign = useCallback(async () => {
    if (item.revision === null || busy) return;
    setBusy(true);
    setNotice(null);
    const to: PersonalTarget =
      target === "song" ? { scope: "song" } : { scope: "page", pageId: target };
    try {
      const edited = await api.retargetPersonal(bandId, item.id, item.revision, to);
      p.onDone(edited.undo);
    } catch (e) {
      const err = toCommandError(e);
      const report = fitReportOf(err);
      const fields = fieldErrorsOf(err);
      setNotice(
        report !== null
          ? {
              kind: "error",
              lines: [t(locale, "unreferenced.doesNotFit"), unfitReason(locale, report)],
            }
          : fields.some((f) => f.field === "target" && f.code === "duplicate")
            ? { kind: "error", lines: [t(locale, "personal.targetDuplicate")] }
            : fields.some((f) => f.field === "target")
              ? { kind: "error", lines: [t(locale, "personal.targetInvalid")] }
              : errorNotice(err, locale),
      );
    } finally {
      setBusy(false);
    }
  }, [api, bandId, busy, item, locale, p, target]);

  return (
    <ModalDialog
      id="assign-page"
      title={t(locale, "unreferenced.assignTitle")}
      onCancel={p.onCancel}
    >
      <p>{itemText(locale, item)}</p>
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      <div className="field">
        <label htmlFor={id}>{t(locale, "unreferenced.target")}</label>
        <select
          id={id}
          value={target}
          disabled={busy || pages === null}
          onChange={(e) => setTarget(e.target.value)}
        >
          {(pages ?? []).map((pg) => (
            <option key={pg.id} value={pg.id}>
              {t(locale, "pages.number", { n: pg.number })} – {previewText(locale, pg)}
            </option>
          ))}
          <option value="song">{t(locale, "unreferenced.wholeSong")}</option>
        </select>
      </div>
      <div className="form-actions">
        <button type="button" disabled={busy} onClick={p.onCancel}>
          {t(locale, "delete.cancel")}
        </button>
        <button
          type="button"
          className="primary"
          disabled={busy || pages === null}
          onClick={() => void onAssign()}
        >
          {t(locale, "unreferenced.assignConfirm")}
        </button>
      </div>
    </ModalDialog>
  );
}
