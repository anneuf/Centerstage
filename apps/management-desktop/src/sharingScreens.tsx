// Band sharing (M4.5b, ADR-0019): sign-in to a server (browser, cancel, access-token fallback,
// sign-out), "Share this band" (guided, resumable, with progress and stop messages), "Join a
// band" (paste an invitation, resume after a stop), the invite dialog of the members screen,
// the sync status with "Synchronize now" in the top bar and the Diagnostics. Musicians never
// see Git terms (i18nSharing.ts, gitTerms.test.ts); technical details stay in Diagnostics.
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { t, type Locale, type MessageKey } from "./i18n.js";
import {
  candidatesOf,
  sizeKibOf,
  toCommandError,
  type AccountView,
  type BandEntry,
  type BandSharing,
  type CommandError,
  type DesktopApi,
  type DeviceCodeView,
  type Diagnostics,
  type InviteLink,
  type InviteMade,
  type InviteView,
  type JoinPreview,
  type MemberCandidate,
  type MemberSummary,
  type SharingOverview,
  type SyncStatusView,
} from "./ipc.js";
import {
  type AutoSyncHost,
  JOIN_STEPS,
  REDIRECT_URI,
  SHARE_STEPS,
  TOKEN_PERMISSIONS,
  inviteFacts,
  inviteMessage,
  previewNotices,
  requestStop,
  startAutoSync,
  stepStates,
  stepText,
  stopNotice,
  syncStatusText,
  timeText,
  uploadText,
} from "./sharingModel.js";
import { ModalDialog } from "./editView.js";
import { needsReview } from "./reviewModel.js";
import { ReviewDialog } from "./reviewScreens.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

/** How often a running share, join or sync is polled for its progress (ms). */
const POLL_MS = 500;
/** How often the sync status of the current band is refreshed (ms). */
const REFRESH_MS = 20_000;

const accountKey = (a: { host: string; userId: number }) => `${a.host}|${a.userId}`;

/** Copies `text`; `false` if the webview refuses (the user copies by hand). */
async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** A read-only field with a copy button and "Copied" feedback. */
function CopyField(p: {
  locale: Locale;
  label: string;
  value: string;
  copyLabel: string;
  multiline?: boolean;
  large?: boolean;
}) {
  const id = useId();
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const onCopy = async () => setState((await copyText(p.value)) ? "copied" : "failed");
  return (
    <div className="field wide copy-field">
      <label htmlFor={id}>{p.label}</label>
      {p.multiline ? (
        <textarea id={id} readOnly rows={6} value={p.value} onFocus={(e) => e.target.select()} />
      ) : (
        <input
          id={id}
          readOnly
          value={p.value}
          className={p.large ? "code-large" : undefined}
          onFocus={(e) => e.target.select()}
        />
      )}
      <div className="copy-row">
        <button type="button" onClick={() => void onCopy()}>
          {p.copyLabel}
        </button>
        <span role="status" aria-live="polite" className="hint">
          {state === "copied" && t(p.locale, "invite.copied")}
          {state === "failed" && t(p.locale, "invite.copyFailed")}
        </span>
      </div>
    </div>
  );
}

/** While the browser sign-in waits: "Copy sign-in link" (once known) and the wrong-account hint. */
export function SignInLinkRow(p: { locale: Locale; link: string | null }) {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  return (
    <>
      {p.link !== null && (
        <div className="copy-row">
          <button
            type="button"
            onClick={() =>
              void copyText(p.link ?? "").then((ok) => setState(ok ? "copied" : "failed"))
            }
          >
            {t(p.locale, "signin.copyLink")}
          </button>
          <span className="hint">
            {state === "copied" && t(p.locale, "signin.linkCopied")}
            {state === "failed" && t(p.locale, "invite.copyFailed")}
          </span>
        </div>
      )}
      <p className="hint">{t(p.locale, "signin.copyLinkHint")}</p>
    </>
  );
}

/** The step list of a share or join with done / current / waiting marks. */
export function StepList(p: {
  locale: Locale;
  kind: "share" | "join";
  reached: SetupStep | null;
  running: boolean;
  extra?: ReactNode;
}) {
  const steps = p.kind === "share" ? SHARE_STEPS : JOIN_STEPS;
  const states = stepStates(steps, p.reached, p.running);
  return (
    <ol className="step-list" aria-label={t(p.locale, "share.progressLabel")}>
      {steps.map((s, i) => (
        <li
          key={s}
          className={`step step-${states[i]}`}
          aria-current={states[i] === "current" ? "step" : undefined}
        >
          <span className="step-mark" aria-hidden="true">
            {states[i] === "done" ? "✓" : states[i] === "current" ? "…" : "○"}
          </span>
          <span>{stepText(p.locale, p.kind, s)}</span>
          {states[i] === "current" && p.extra}
        </li>
      ))}
    </ol>
  );
}

type SetupStep = NonNullable<BandSharing["setup"]>["step"];

// ---------------------------------------------------------------------------------------------
// Sign-in

const hostKey = (host: string) => hostNameOf(host.trim()).toLowerCase();

/** Whether signing in at `host` uses a code typed on the host's website (GitHub). */
export function deviceFlowOf(overview: SharingOverview | null, host: string): boolean {
  if (overview === null || host.trim() === "") return false;
  const key = hostKey(host);
  return (
    overview.presets.some((p) => p.deviceFlow && hostKey(p.host) === key) ||
    (overview.testDeviceFlow && overview.testHost !== null && hostKey(overview.testHost) === key)
  );
}

/** `m:ss` of a number of seconds. */
function clock(seconds: number): string {
  const m = Math.floor(seconds / 60);
  return `${m}:${String(seconds % 60).padStart(2, "0")}`;
}

/**
 * The device flow screen: the code in large type, "Copy code and open GitHub", the countdown
 * and Cancel. The page is opened by Rust (`openDevicePage`); the webview never supplies a URL.
 */
export function DeviceCodePanel(p: {
  locale: Locale;
  code: DeviceCodeView;
  onOpen: () => Promise<void>;
  onCancel: () => void;
  /** Tests and shots: the clock. */
  now?: () => number;
}) {
  const { locale, code } = p;
  const clockNow = p.now ?? Date.now;
  const [deadline] = useState(() => clockNow() + code.expiresInSecs * 1000);
  const [left, setLeft] = useState(code.expiresInSecs);
  const [copy, setCopy] = useState<"idle" | "copied" | "failed">("idle");
  const [opening, setOpening] = useState(false);
  const id = useId();
  useEffect(() => {
    const timer = setInterval(
      () => setLeft(Math.max(0, Math.ceil((deadline - clockNow()) / 1000))),
      1000,
    );
    return () => clearInterval(timer);
  }, [deadline, clockNow]);
  const onOpen = async () => {
    if (opening) return;
    setOpening(true);
    setCopy((await copyText(code.userCode)) ? "copied" : "failed");
    try {
      await p.onOpen();
    } finally {
      setOpening(false);
    }
  };
  return (
    <div className="device-flow" role="group" aria-labelledby={`${id}-label`}>
      <p id={`${id}-label`} className="hint">
        {t(locale, "github.codeLabel")}
      </p>
      <p className="device-code">{code.userCode}</p>
      <p>{t(locale, "github.warning")}</p>
      <div className="form-actions">
        <button
          type="button"
          className="primary"
          autoFocus
          disabled={opening || left === 0}
          onClick={() => void onOpen()}
        >
          {t(locale, "github.copyOpen")}
        </button>
        <button type="button" onClick={p.onCancel}>
          {t(locale, "github.cancel")}
        </button>
      </div>
      <p role="status" aria-live="polite" className="hint">
        {copy === "copied" && t(locale, "github.copied")}
        {copy === "failed" && t(locale, "github.copyFailed")}
      </p>
      <p className="hint">
        {t(locale, "github.page", { page: "" })}
        <code>{code.verificationUri}</code>
      </p>
      <p className="hint" aria-live="off">
        {left === 0
          ? t(locale, "github.expiredNow")
          : t(locale, "github.expiresIn", { time: clock(left) })}
      </p>
      <p className="hint">{t(locale, "github.slow")}</p>
    </div>
  );
}

export interface SignInFormProps {
  api: DesktopApi;
  locale: Locale;
  overview: SharingOverview | null;
  /** A fixed server (join: from the invitation); the user cannot change it. */
  fixed?: { host: string; hostName: string; clientId: string | null; login?: string };
  onSignedIn: (account: AccountView) => void;
}

/** Sign in to a server: browser sign-in with cancel, or an access token ("other ways"). */
export function SignInForm(p: SignInFormProps) {
  const { api, locale, overview, fixed } = p;
  const base = useId();
  const presets = overview?.presets ?? [];
  // The built-in server is the default, except with the debug test host (its form is "own").
  const [choice, setChoice] = useState<string>(
    overview?.testHost != null ? "own" : (presets[0]?.host ?? "own"),
  );
  const [address, setAddress] = useState(fixed?.hostName ?? overview?.testHost ?? "");
  const [clientId, setClientId] = useState(fixed?.clientId ?? "");
  const [token, setToken] = useState("");
  const [waiting, setWaiting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [device, setDevice] = useState<DeviceCodeView | null>(null);
  const [link, setLink] = useState<string | null>(null);
  const own = fixed === undefined && choice === "own";
  const host = fixed?.host ?? (own ? address : choice);
  const hostLabel = fixed?.hostName ?? (own ? address.trim() : choice);
  const deviceFlow = deviceFlowOf(overview, host);

  // The authorize URL is known a moment after the browser opened (the server is probed first).
  useEffect(() => {
    if (!waiting) {
      setLink(null);
      return;
    }
    let alive = true;
    const poll = () => {
      Promise.resolve()
        .then(() => api.signInLink())
        .then(
          (l) => {
            if (!alive) return;
            if (l === null) timer = setTimeout(poll, 300);
            else setLink(l);
          },
          () => undefined,
        );
    };
    let timer: ReturnType<typeof setTimeout> | undefined;
    poll();
    return () => {
      alive = false;
      if (timer !== undefined) clearTimeout(timer);
    };
  }, [api, waiting]);

  const fail = (e: unknown) => {
    const err = toCommandError(e);
    const deviceKey = deviceFlow
      ? (
          {
            sign_in_denied: "github.denied",
            sign_in_timed_out: "github.expired",
            offline: "github.offline",
          } as const
        )[err.code as "sign_in_denied" | "sign_in_timed_out" | "offline"]
      : undefined;
    setNotice(
      err.code === "cancelled"
        ? { kind: "info", lines: [t(locale, "signin.cancelled")] }
        : deviceKey !== undefined
          ? { kind: "error", lines: [t(locale, deviceKey)] }
          : stopNotice(locale, err, { host: hostLabel }),
    );
  };

  /** GitHub: a code instead of the loopback flow (never `signIn`). */
  const onDevice = async () => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      setDevice(await api.startDeviceSignIn(host));
      const account = await api.waitDeviceSignIn();
      p.onSignedIn(account);
    } catch (e) {
      fail(e);
    } finally {
      setDevice(null);
      setBusy(false);
    }
  };

  const onBrowser = async () => {
    if (busy) return;
    if (deviceFlow) {
      await onDevice();
      return;
    }
    setBusy(true);
    setWaiting(true);
    setNotice(null);
    try {
      const account = await api.signIn(host, clientId.trim() === "" ? null : clientId, locale);
      p.onSignedIn(account);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
      setWaiting(false);
    }
  };

  const onToken = async () => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const account = await api.signInWithToken(
        host,
        clientId.trim() === "" ? null : clientId,
        token,
      );
      setToken("");
      p.onSignedIn(account);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const adminText = t(locale, "signin.adminMessage", { redirect: REDIRECT_URI });
  return (
    <div className="sign-in" aria-labelledby={`${base}-title`} role="group">
      <h3 id={`${base}-title`}>{t(locale, "signin.title")}</h3>
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
        {waiting && (
          <div className="notice notice-info">
            <p>{t(locale, "signin.waiting")}</p>
            <p className="hint">{t(locale, "signin.waitingLimit")}</p>
            <SignInLinkRow locale={locale} link={link} />
          </div>
        )}
        {busy && deviceFlow && device === null && <p>{t(locale, "github.starting")}</p>}
      </div>
      {fixed === undefined && (
        <fieldset className="field wide" disabled={busy}>
          <legend>{t(locale, "signin.server")}</legend>
          {presets.map((pr) => (
            <label key={pr.host} className="radio">
              <input
                type="radio"
                name={`${base}-server`}
                checked={choice === pr.host}
                onChange={() => setChoice(pr.host)}
              />
              {pr.label}
            </label>
          ))}
          <label className="radio">
            <input
              type="radio"
              name={`${base}-server`}
              checked={choice === "own"}
              onChange={() => setChoice("own")}
            />
            {t(locale, "signin.own")}
          </label>
        </fieldset>
      )}
      {fixed !== undefined && (
        <p>
          {fixed.login === undefined
            ? t(locale, "signin.fixedHost", { host: fixed.hostName })
            : t(locale, "join.signInFirst", { host: fixed.hostName, login: fixed.login })}
        </p>
      )}
      {own && (
        <div className="form-grid">
          <div className="field wide">
            <label htmlFor={`${base}-address`}>{t(locale, "signin.address")}</label>
            <input
              id={`${base}-address`}
              value={address}
              disabled={busy}
              autoComplete="url"
              spellCheck={false}
              aria-describedby={`${base}-address-hint`}
              onChange={(e) => setAddress(e.target.value)}
            />
            <p id={`${base}-address-hint`} className="hint">
              {t(locale, "signin.addressHint")}
            </p>
          </div>
          <div className="field wide">
            <label htmlFor={`${base}-client`}>{t(locale, "signin.clientId")}</label>
            <input
              id={`${base}-client`}
              value={clientId}
              disabled={busy}
              spellCheck={false}
              aria-describedby={`${base}-client-hint`}
              onChange={(e) => setClientId(e.target.value)}
            />
            <p id={`${base}-client-hint`} className="hint">
              {t(locale, "signin.clientIdHint")}
            </p>
          </div>
          <details className="field wide">
            <summary>{t(locale, "signin.adminText")}</summary>
            <CopyField
              locale={locale}
              label={t(locale, "signin.adminText")}
              value={adminText}
              copyLabel={t(locale, "signin.copy")}
              multiline
            />
          </details>
        </div>
      )}
      {deviceFlow && device === null && <p>{t(locale, "github.intro")}</p>}
      {device !== null && (
        <DeviceCodePanel
          locale={locale}
          code={device}
          onOpen={() => api.openDevicePage().catch((e: unknown) => fail(e))}
          onCancel={() => void api.cancelSignIn()}
        />
      )}
      {device === null && (
        <div className="form-actions">
          <button
            type="button"
            className="primary"
            disabled={busy || host.trim() === ""}
            onClick={() => void onBrowser()}
          >
            {t(locale, deviceFlow ? "github.start" : "signin.start")}
          </button>
          {waiting && (
            <button type="button" onClick={() => void api.cancelSignIn()}>
              {t(locale, "signin.cancel")}
            </button>
          )}
        </div>
      )}
      {!deviceFlow && (
        <details className="sign-in-other">
          <summary>{t(locale, "signin.other")}</summary>
          <p>{t(locale, "signin.tokenIntro")}</p>
          <div className="form-actions">
            <button
              type="button"
              disabled={busy || host.trim() === ""}
              onClick={() =>
                void api.openHostPage({ page: "applications", host }).catch((e: unknown) => fail(e))
              }
            >
              {t(locale, "signin.tokenOpen")}
            </button>
          </div>
          <p>{t(locale, "signin.tokenPermissions")}</p>
          <ul className="token-permissions">
            {TOKEN_PERMISSIONS.map((perm) => (
              <li key={perm}>
                <code>{perm}</code>
              </li>
            ))}
          </ul>
          <div className="field wide">
            <label htmlFor={`${base}-token`}>{t(locale, "signin.token")}</label>
            <input
              id={`${base}-token`}
              type="password"
              autoComplete="off"
              spellCheck={false}
              value={token}
              disabled={busy}
              onChange={(e) => setToken(e.target.value)}
            />
          </div>
          <div className="form-actions">
            <button
              type="button"
              disabled={busy || token.trim() === "" || host.trim() === ""}
              onClick={() => void onToken()}
            >
              {t(locale, "signin.tokenStart")}
            </button>
          </div>
        </details>
      )}
    </div>
  );
}

/** Loads the sharing overview (accounts, presets) again when `token` changes. */
export function useOverview(api: DesktopApi, token: number): SharingOverview | null {
  const [overview, setOverview] = useState<SharingOverview | null>(null);
  useEffect(() => {
    let alive = true;
    api.sharingOverview().then(
      (o) => alive && setOverview(o),
      () => alive && setOverview(null),
    );
    return () => {
      alive = false;
    };
  }, [api, token]);
  return overview;
}

// ---------------------------------------------------------------------------------------------
// Settings → Accounts

export function AccountsSection(p: {
  api: DesktopApi;
  locale: Locale;
  /** An account was added or removed (the sync status loads again). */
  onChanged?: () => void;
  /** Opens "Join a band" (also here: narrow windows have no room for it in the top bar). */
  onJoinBand?: () => void;
}) {
  const { api, locale } = p;
  const [reload, setReload] = useState(0);
  const overview = useOverview(api, reload);
  const [signingIn, setSigningIn] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [withdraw, setWithdraw] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const onSignOut = async (a: AccountView) => {
    if (busy) return;
    setBusy(true);
    try {
      const out = await api.signOut(a.host, a.userId);
      setNotice({
        kind: "info",
        lines: [
          out.bands.length === 0
            ? t(locale, "accounts.signedOutNone", { host: a.hostName })
            : t(locale, "accounts.signedOut", { host: a.hostName, bands: out.bands.join(", ") }),
          t(locale, "accounts.withdrawHint"),
        ],
      });
      setWithdraw(a.host);
      setReload((n) => n + 1);
      p.onChanged?.();
    } catch (e) {
      setNotice(stopNotice(locale, toCommandError(e), { host: a.hostName }));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-labelledby="settings-accounts" className="accounts">
      <h2 id="settings-accounts">{t(locale, "accounts.title")}</h2>
      <p>{t(locale, "accounts.intro")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      {withdraw !== null && (
        <div className="form-actions">
          <button
            type="button"
            onClick={() => void api.openHostPage({ page: "applications", host: withdraw })}
          >
            {t(locale, "accounts.withdraw", { host: hostNameOf(withdraw) })}
          </button>
        </div>
      )}
      {overview?.credentialStore === "session_only" && (
        <p className="hint">{t(locale, "accounts.sessionOnly")}</p>
      )}
      {overview === null && <p>{t(locale, "accounts.loading")}</p>}
      {overview !== null && overview.accounts.length === 0 && <p>{t(locale, "accounts.none")}</p>}
      {overview !== null && overview.accounts.length > 0 && (
        <ul className="account-list" aria-label={t(locale, "accounts.listLabel")}>
          {overview.accounts.map((a) => (
            <li key={accountKey(a)} className="account-row">
              <div>
                <strong>{t(locale, "accounts.item", { login: a.login, host: a.hostName })}</strong>
                {a.fullName !== "" && <span className="hint"> · {a.fullName}</span>}
                {a.kind === "pat" && <span className="hint"> · {t(locale, "accounts.token")}</span>}
                <p className="hint">
                  {a.bands.length === 0
                    ? t(locale, "accounts.unused")
                    : t(locale, "accounts.usedBy", { bands: a.bands.join(", ") })}
                </p>
              </div>
              <div className="member-actions">
                {deviceFlowOf(overview, a.host) && (
                  <GithubLinks
                    api={api}
                    locale={locale}
                    account={a}
                    install={overview.githubInstall}
                  />
                )}
                <button
                  type="button"
                  disabled={busy}
                  aria-label={t(locale, "accounts.signOutLabel", {
                    login: a.login,
                    host: a.hostName,
                  })}
                  onClick={() => void onSignOut(a)}
                >
                  {t(locale, "accounts.signOut")}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {overview !== null &&
        overview.githubInstall &&
        overview.accounts.some((a) => deviceFlowOf(overview, a.host)) && (
          <p id="github-install-hint" className="hint">
            {t(locale, "github.installHint")}
          </p>
        )}
      {!signingIn && (
        <div className="form-actions">
          <button type="button" onClick={() => setSigningIn(true)}>
            {t(locale, "accounts.signIn")}
          </button>
          {p.onJoinBand && (
            <button type="button" onClick={p.onJoinBand}>
              {t(locale, "join.menu")}
            </button>
          )}
        </div>
      )}
      {signingIn && (
        <>
          <SignInForm
            api={api}
            locale={locale}
            overview={overview}
            onSignedIn={(a) => {
              setSigningIn(false);
              setWithdraw(null);
              setNotice({
                kind: "success",
                lines: [t(locale, "signin.done", { host: a.hostName, login: a.login })],
              });
              setReload((n) => n + 1);
              p.onChanged?.();
            }}
          />
          <div className="form-actions">
            <button type="button" onClick={() => setSigningIn(false)}>
              {t(locale, "signin.close")}
            </button>
          </div>
        </>
      )}
    </section>
  );
}

/** "Manage app access" and, once the app has an installation page, "Install the app". */
function GithubLinks(p: {
  api: DesktopApi;
  locale: Locale;
  account: AccountView;
  install: boolean;
}) {
  const { api, locale, account } = p;
  const [error, setError] = useState<Notice | null>(null);
  const open = (page: "applications" | "installation") =>
    api.openHostPage({ page, host: account.host }).then(
      () => setError(null),
      (e: unknown) => setError(stopNotice(locale, toCommandError(e), { host: account.hostName })),
    );
  return (
    <>
      <button
        type="button"
        aria-label={t(locale, "github.manageLabel", { host: account.hostName })}
        onClick={() => void open("applications")}
      >
        {t(locale, "github.manage")}
      </button>
      {p.install && (
        <button
          type="button"
          aria-label={t(locale, "github.installLabel", { host: account.hostName })}
          aria-describedby="github-install-hint"
          onClick={() => void open("installation")}
        >
          {t(locale, "github.install")}
        </button>
      )}
      {error !== null && <NoticeBox notice={error} />}
    </>
  );
}

export function hostNameOf(host: string): string {
  return host.replace(/^https:\/\//, "").replace(/\/.*$/, "");
}

// ---------------------------------------------------------------------------------------------
// Sync status (top bar)

/** Loads a band's sharing state; polls while something runs for it. */
export function useBandSharing(
  api: DesktopApi,
  bandId: string | null,
  token: number,
): [BandSharing | null, () => void] {
  const [sharing, setSharing] = useState<BandSharing | null>(null);
  const [tick, setTick] = useState(0);
  const refresh = useCallback(() => setTick((n) => n + 1), []);
  useEffect(() => {
    if (bandId === null) {
      setSharing(null);
      return;
    }
    let alive = true;
    api.bandSharing(bandId).then(
      (s) => alive && setSharing(s),
      () => undefined,
    );
    return () => {
      alive = false;
    };
  }, [api, bandId, token, tick]);
  const running = sharing?.operation != null || sharing?.sync.state === "syncing";
  useEffect(() => {
    const id = setInterval(refresh, running ? POLL_MS : REFRESH_MS);
    return () => clearInterval(id);
  }, [running, refresh]);
  return [sharing, refresh];
}

export interface SyncStatusBarProps {
  api: DesktopApi;
  locale: Locale;
  band: BandEntry;
  reloadToken: number;
  /** A sync brought changes (the views load again). */
  onSynced?: () => void;
}

/** The band's sync status with "Synchronize now" (ADR-0019 §4.3). */
export function SyncStatusBar(p: SyncStatusBarProps) {
  const { api, locale, band } = p;
  const [sharing, refresh] = useBandSharing(api, band.id, p.reloadToken);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<SyncStatusView | null>(null);
  const [reviewing, setReviewing] = useState(false);
  // The manual sync was stopped by the user: shown neutrally, not as an error.
  const [stopped, setStopped] = useState(false);
  const [stopping, setStopping] = useState(false);
  const stoppingRef = useRef(false);
  useEffect(() => {
    setStatus(null);
    setStopped(false);
  }, [band.id]);
  // Another sync finished meanwhile: the old "Stopped" no longer describes the band.
  const lastSyncMs = sharing?.sync.lastSyncMs ?? null;
  useEffect(() => setStopped(false), [lastSyncMs]);
  if (sharing === null || sharing.bandId !== band.id) return null;
  const view = busy
    ? { ...(status ?? sharing.sync), state: "syncing" as const }
    : status !== null && sharing.sync.state !== "syncing"
      ? latest(status, sharing.sync)
      : sharing.sync;
  const shown = syncStatusText(locale, view, sharing.operation);
  const showStopped = stopped && !busy && view.state !== "syncing";
  const text = showStopped ? t(locale, "sync.stopped") : shown.text;
  const kind = showStopped ? "plain" : shown.kind;
  const onSync = async () => {
    if (busy) return;
    setBusy(true);
    setStopped(false);
    setStopping(false);
    let wasStopped = false;
    try {
      setStatus(await api.syncNow(band.id));
      p.onSynced?.();
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "cancelled") wasStopped = true;
      else setStatus({ ...sharing.sync, state: "needs_attention", reason: err.code });
    } finally {
      // A stop that arrived before the sync ended is shown as "Stopped" (nothing failed).
      setStopped(wasStopped || stoppingRef.current);
      stoppingRef.current = false;
      setStopping(false);
      setBusy(false);
      refresh();
    }
  };
  const onStop = async () => {
    stoppingRef.current = true;
    setStopping(true);
    if (!(await requestStop(api, band.id))) {
      stoppingRef.current = false;
      setStopping(false);
    }
  };
  const waits = view.state !== "not_shared" && needsReview(view.review);
  return (
    <>
      <div
        className={`sync-status sync-${kind} sync-state-${view.state}`}
        role="group"
        aria-label={t(locale, "sync.label", { band: band.name })}
      >
        <span role="status" aria-live="polite" className="sync-text">
          {text}
        </span>
        {waits && (
          <button
            type="button"
            className="primary"
            aria-label={t(locale, "review.openLabel", { band: band.name })}
            onClick={() => setReviewing(true)}
          >
            {t(locale, "review.open")}
          </button>
        )}
        {view.state !== "not_shared" && (
          <button
            type="button"
            disabled={busy || view.state === "syncing"}
            aria-label={t(locale, "sync.nowLabel", { band: band.name })}
            onClick={() => void onSync()}
          >
            {t(locale, "sync.now")}
          </button>
        )}
        {busy && (
          <button
            type="button"
            disabled={stopping}
            aria-label={t(locale, "sync.stopLabel", { band: band.name })}
            onClick={() => void onStop()}
          >
            {t(locale, "sync.stop")}
          </button>
        )}
      </div>
      {reviewing && (
        <ReviewDialog
          api={api}
          locale={locale}
          band={band}
          onSynced={() => {
            refresh();
            p.onSynced?.();
          }}
          onClose={(changed) => {
            setReviewing(false);
            refresh();
            if (changed) p.onSynced?.();
          }}
        />
      )}
    </>
  );
}

/** The window as the automatic sync's timer and focus source. */
const windowHost: AutoSyncHost = {
  setInterval: (run, ms) => window.setInterval(run, ms),
  clearInterval: (id) => window.clearInterval(id as number),
  onFocus: (run) => {
    window.addEventListener("focus", run);
    return () => window.removeEventListener("focus", run);
  },
};

/**
 * The automatic sync (M4.5c, {@link startAutoSync}): every minute, at start and when the
 * window gets the focus, the app synchronizes the shared bands that are due.
 */
export function useAutoSync(api: DesktopApi, enabled: boolean, onSynced: () => void): void {
  const synced = useRef(onSynced);
  useEffect(() => {
    synced.current = onSynced;
  });
  useEffect(() => {
    if (!enabled) return;
    return startAutoSync(
      () => api.autoSync(),
      () => synced.current(),
      windowHost,
    );
  }, [api, enabled]);
}

/** The newer of the status from "Synchronize now" and the one loaded since. */
function latest(a: SyncStatusView, b: SyncStatusView): SyncStatusView {
  return (b.lastSyncMs ?? 0) >= (a.lastSyncMs ?? 0) ? b : a;
}

// ---------------------------------------------------------------------------------------------
// Settings → band: Share this band

export interface ShareSectionProps {
  api: DesktopApi;
  locale: Locale;
  band: BandEntry;
  reloadToken: number;
  onOpenMembers: () => void;
  /** Sharing finished, stopped or was cancelled (the sync status loads again). */
  onChanged?: () => void;
  /** Opens "Join a band" (a stopped join continues with the invitation). */
  onJoinBand?: () => void;
}

export function ShareSection(p: ShareSectionProps) {
  const { api, locale, band } = p;
  const [own, setOwn] = useState(0);
  const [sharing, refresh] = useBandSharing(api, band.id, p.reloadToken + own);
  const [open, setOpen] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [discarding, setDiscarding] = useState(false);

  const onDiscardJoin = async () => {
    try {
      const r = await api.discardBandSetup(band.id);
      const kept = r.status === "cancelled" && r.resumable;
      setNotice({
        kind: "info",
        lines: [t(locale, kept ? "join.discardedKept" : "join.discarded")],
      });
    } catch (e) {
      setNotice(stopNotice(locale, toCommandError(e)));
    }
    setDiscarding(false);
    setOwn((n) => n + 1);
    p.onChanged?.();
  };

  const onCancelSetup = async () => {
    try {
      const r = await api.cancelBandSetup(band.id);
      if (r.status === "cancelled") {
        setNotice(cancelledNoticeOf(locale, r.kind, r.leftOnHost, r.hostName));
      }
    } catch (e) {
      setNotice(stopNotice(locale, toCommandError(e)));
    }
    setOwn((n) => n + 1);
  };

  return (
    <section aria-labelledby="settings-share" className="share-section">
      <h3 id="settings-share">{t(locale, "share.title")}</h3>
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      {sharing === null && <p>{t(locale, "accounts.loading")}</p>}
      {sharing !== null && sharing.remote !== null && (
        <>
          <p>
            {t(locale, "share.shared", {
              host: sharing.remote.hostName,
              login: sharing.remote.login,
            })}
          </p>
          {!sharing.remote.signedIn && (
            <p className="field-error">
              {t(locale, "share.signInAgain", { host: sharing.remote.hostName })}
            </p>
          )}
          <div className="form-actions">
            <button
              type="button"
              onClick={() => void api.openHostPage({ page: "library", bandId: band.id })}
            >
              {t(locale, "share.openWebsite")}
            </button>
          </div>
        </>
      )}
      {sharing !== null && sharing.remote === null && sharing.setup?.kind === "share" && (
        <>
          <p>
            {t(locale, "share.interrupted", {
              step: stepText(locale, "share", sharing.setup.step),
            })}
          </p>
          <div className="form-actions">
            <button type="button" className="primary" onClick={() => setOpen(true)}>
              {t(locale, "share.continue")}
            </button>
            <button type="button" onClick={() => void onCancelSetup()}>
              {t(locale, "share.cancelSetup")}
            </button>
          </div>
        </>
      )}
      {sharing !== null && sharing.remote === null && sharing.setup?.kind === "join" && (
        <>
          <p>{t(locale, "share.joinStopped")}</p>
          {discarding ? (
            <div className="notice notice-error" role="group" aria-labelledby="share-discard">
              <p id="share-discard">
                <strong>{t(locale, "join.discardTitle", { band: band.name })}</strong>
              </p>
              {/* The band is in the library (this is its settings): discard keeps it. */}
              <p>{t(locale, "join.discardTextKept")}</p>
              <div className="form-actions">
                <button type="button" autoFocus onClick={() => setDiscarding(false)}>
                  {t(locale, "join.discardKeep")}
                </button>
                <button type="button" className="danger" onClick={() => void onDiscardJoin()}>
                  {t(locale, "join.discardConfirm")}
                </button>
              </div>
            </div>
          ) : (
            <div className="form-actions">
              {p.onJoinBand && (
                <button type="button" className="primary" onClick={p.onJoinBand}>
                  {t(locale, "share.joinContinue")}
                </button>
              )}
              <button type="button" onClick={() => setDiscarding(true)}>
                {t(locale, "join.discard")}
              </button>
            </div>
          )}
        </>
      )}
      {sharing !== null && sharing.remote === null && sharing.setup === null && (
        <>
          <p>{t(locale, "share.intro")}</p>
          <div className="form-actions">
            <button type="button" className="primary" onClick={() => setOpen(true)}>
              {t(locale, "share.button")}
            </button>
          </div>
        </>
      )}
      {open && sharing !== null && (
        <ShareDialog
          api={api}
          locale={locale}
          band={band}
          sharing={sharing}
          onOpenMembers={() => {
            setOpen(false);
            p.onChanged?.();
            p.onOpenMembers();
          }}
          onClose={(n) => {
            setOpen(false);
            setNotice(n);
            refresh();
            p.onChanged?.();
          }}
        />
      )}
    </section>
  );
}

function cancelledNoticeOf(
  locale: Locale,
  kind: "share" | "join",
  leftOnHost: string | null,
  hostName: string,
): Notice {
  if (kind === "join") return { kind: "info", lines: [t(locale, "join.cancelled")] };
  const lines = [t(locale, "share.cancelled")];
  if (leftOnHost !== null) lines.push(t(locale, "share.leftOnHost", { host: hostName }));
  return { kind: "info", lines };
}

type ShareRun =
  | { phase: "choose" }
  | { phase: "running" }
  | { phase: "done"; hostName: string; protected: boolean | null }
  | { phase: "stopped"; notice: Notice };

export interface ShareDialogProps {
  api: DesktopApi;
  locale: Locale;
  band: BandEntry;
  sharing: BandSharing;
  onOpenMembers: () => void;
  /** Closed; a notice for the settings (cancelled) or `null`. */
  onClose: (notice: Notice | null) => void;
  /** Tests: start with this state. */
  initialRun?: ShareRun;
}

export function ShareDialog(p: ShareDialogProps) {
  const { api, locale, band } = p;
  const [reload, setReload] = useState(0);
  const overview = useOverview(api, reload);
  const setupAccount = p.sharing.setup?.userId ?? null;
  const [chosen, setChosen] = useState<string | null>(null);
  const [run, setRun] = useState<ShareRun>(p.initialRun ?? { phase: "choose" });
  const [live, setLive] = useState<BandSharing>(p.sharing);
  const [stopping, setStopping] = useState(false);
  const runningRef = useRef(false);

  const accounts = overview?.accounts ?? [];
  const selected =
    accounts.find((a) => accountKey(a) === chosen) ??
    accounts.find(
      (a) => setupAccount !== null && a.userId === setupAccount && a.host === p.sharing.setup?.host,
    ) ??
    accounts[0] ??
    null;

  // Progress while sharing runs.
  useEffect(() => {
    if (run.phase !== "running") return;
    const id = setInterval(() => {
      api.bandSharing(band.id).then(setLive, () => undefined);
    }, POLL_MS);
    return () => clearInterval(id);
  }, [api, band.id, run.phase]);

  const onStart = async () => {
    if (selected === null || runningRef.current) return;
    runningRef.current = true;
    setRun({ phase: "running" });
    try {
      const r = await api.shareBand(band.id, selected.host, selected.userId);
      if (r.status === "linked") {
        setRun({ phase: "done", hostName: r.hostName, protected: r.protected });
      } else {
        p.onClose(cancelledNoticeOf(locale, "share", r.leftOnHost, r.hostName));
      }
    } catch (e) {
      setRun({
        phase: "stopped",
        notice: stopNotice(locale, toCommandError(e), { host: selected.hostName }),
      });
      api.bandSharing(band.id).then(setLive, () => undefined);
    } finally {
      runningRef.current = false;
      setStopping(false);
    }
  };

  const onStop = async () => {
    setStopping(true);
    if (!(await requestStop(api, band.id))) setStopping(false);
  };

  const running = run.phase === "running";
  const reached =
    run.phase === "done" ? "linked" : (live.operation?.step ?? live.setup?.step ?? null);
  const upload = live.operation?.upload ?? null;
  const drafts = p.sharing.drafts;
  return (
    <ModalDialog
      id="share-dialog"
      title={t(locale, "share.dialogTitle", { band: band.name })}
      onCancel={() => {
        if (running) void onStop();
        else p.onClose(null);
      }}
    >
      <div role="status" aria-live="polite" className="live-region">
        {run.phase === "stopped" && <NoticeBox notice={run.notice} />}
        {run.phase === "done" && (
          <NoticeBox
            notice={{
              kind: "success",
              lines: [
                t(locale, "share.done", { band: band.name }),
                ...(run.protected === false ? [t(locale, "share.protectedNo")] : []),
              ],
            }}
          />
        )}
        {stopping && <p>{t(locale, "share.stopping")}</p>}
      </div>
      {(run.phase === "choose" || run.phase === "stopped") && (
        <>
          {accounts.length > 0 && (
            <fieldset className="field wide">
              <legend>{t(locale, "share.account")}</legend>
              {accounts.map((a) => (
                <label key={accountKey(a)} className="radio">
                  <input
                    type="radio"
                    name="share-account"
                    checked={selected !== null && accountKey(selected) === accountKey(a)}
                    onChange={() => setChosen(accountKey(a))}
                  />
                  {t(locale, "accounts.item", { login: a.login, host: a.hostName })}
                </label>
              ))}
            </fieldset>
          )}
          {overview !== null && accounts.length === 0 && (
            <>
              <p>{t(locale, "share.noAccount")}</p>
              <SignInForm
                api={api}
                locale={locale}
                overview={overview}
                onSignedIn={(a) => {
                  setChosen(accountKey(a));
                  setReload((n) => n + 1);
                }}
              />
            </>
          )}
          {selected !== null && (
            <p className="hint">{t(locale, "share.residency", { host: selected.hostName })}</p>
          )}
          {drafts > 0 && (
            <p className="hint">
              {drafts === 1
                ? t(locale, "share.draftsOne")
                : t(locale, "share.drafts", { n: drafts })}
            </p>
          )}
          <p className="hint">{t(locale, "share.resumeHint")}</p>
        </>
      )}
      {(running || run.phase === "done" || reached !== null) && (
        <StepList
          locale={locale}
          kind="share"
          reached={reached}
          running={running}
          extra={
            upload !== null && upload.bytesTotal > 0 ? (
              <span className="hint"> {uploadText(locale, upload)}</span>
            ) : undefined
          }
        />
      )}
      <div className="form-actions">
        {(run.phase === "choose" || run.phase === "stopped") && (
          <button
            type="button"
            className="primary"
            autoFocus
            disabled={selected === null}
            onClick={() => void onStart()}
          >
            {p.sharing.setup !== null || run.phase === "stopped"
              ? t(locale, "share.continue")
              : t(locale, "share.start")}
          </button>
        )}
        {running && (
          <button type="button" disabled={stopping} onClick={() => void onStop()}>
            {t(locale, "share.stop")}
          </button>
        )}
        {run.phase === "done" && (
          <button type="button" className="primary" autoFocus onClick={p.onOpenMembers}>
            {t(locale, "share.toMembers")}
          </button>
        )}
        {!running && (
          <button type="button" onClick={() => p.onClose(null)}>
            {t(locale, "share.close")}
          </button>
        )}
      </div>
    </ModalDialog>
  );
}

// ---------------------------------------------------------------------------------------------
// Join a band

type JoinRun =
  | { phase: "paste" }
  | { phase: "read"; invite: InviteView }
  /** Only a short code: look the band up with a signed-in account (M4.5c). */
  | { phase: "code"; code: string }
  | { phase: "running"; invite: InviteLink }
  | { phase: "who"; invite: InviteLink; candidates: MemberCandidate[] }
  /** Stopped by the user: continue, or discard what was copied (M4.5c). */
  | { phase: "stopped"; invite: InviteLink; step: SetupStep | null }
  | {
      phase: "large";
      invite: InviteLink;
      account: AccountView;
      member: string | null;
      sizeKib: number;
    }
  | { phase: "discard"; invite: InviteLink; back: JoinRun }
  | { phase: "done"; bandId: string; bandName: string };

export interface JoinDialogProps {
  api: DesktopApi;
  locale: Locale;
  /** The pasted text (kept by the app, so joining can continue after a stop). */
  text: string;
  onText: (text: string) => void;
  onJoined: (bandId: string) => void;
  onClose: () => void;
  /** Tests: start with this state. */
  initialRun?: JoinRun;
  initialNotice?: Notice | null;
  /** Tests: the invitation found for a short code. */
  initialResolved?: string | null;
  /** Tests: what the host said about the band library. */
  initialPreview?: PreviewState;
}

/** What the server says about the band library of the invitation (`preview_join`). */
export type PreviewState =
  | { state: "none" }
  | { state: "loading" }
  | { state: "failed" }
  | { state: "ok"; preview: JoinPreview };

/** The account to join with: the chosen one, else the invited login, else the first. */
function joinAccount(invite: InviteLink, chosen: string | null): AccountView | null {
  return (
    invite.accounts.find((a) => accountKey(a) === chosen) ??
    invite.accounts.find((a) => a.login.toLowerCase() === invite.login.toLowerCase()) ??
    invite.accounts[0] ??
    null
  );
}

export function JoinDialog(p: JoinDialogProps) {
  const { api, locale } = p;
  const id = useId();
  const [run, setRun] = useState<JoinRun>(p.initialRun ?? { phase: "paste" });
  const [notice, setNotice] = useState<Notice | null>(p.initialNotice ?? null);
  const [busy, setBusy] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  const [who, setWho] = useState<string>("new");
  const [step, setStep] = useState<SetupStep | null>(null);
  const [stopping, setStopping] = useState(false);
  const [overview, setOverview] = useState<SharingOverview | null>(null);
  const [overviewToken, setOverviewToken] = useState(0);
  // A short code resolves to an invitation link (a data format, never shown as a label); it
  // is what joining uses until the pasted text changes.
  const [resolved, setResolved] = useState<string | null>(p.initialResolved ?? null);
  const joinText = resolved ?? p.text;
  const [previewState, setPreviewState] = useState<PreviewState>(
    p.initialPreview ?? { state: "none" },
  );

  useEffect(() => {
    api.sharingOverview().then(setOverview, () => undefined);
  }, [api, overviewToken]);

  const runningBand = run.phase === "running" ? run.invite.bandId : null;
  useEffect(() => {
    if (runningBand === null) return;
    const t = setInterval(() => {
      api.bandSharing(runningBand).then(
        (s) => setStep(s.operation?.step ?? s.setup?.step ?? null),
        () => undefined,
      );
    }, POLL_MS);
    return () => clearInterval(t);
  }, [api, runningBand]);

  const onRead = async () => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    setConfirmed(false);
    setResolved(null);
    try {
      const invite = await api.readInvite(p.text);
      setRun(
        invite.kind === "code" ? { phase: "code", code: invite.code } : { phase: "read", invite },
      );
    } catch (e) {
      setNotice(stopNotice(locale, toCommandError(e)));
      setRun({ phase: "paste" });
    } finally {
      setBusy(false);
    }
  };

  const onFind = async (account: AccountView) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const found = await api.findInviteByCode(p.text, account.host, account.userId);
      setResolved(found.text);
      setChosen(accountKey(account));
      setRun({ phase: "read", invite: found.invite });
    } catch (e) {
      setNotice(stopNotice(locale, toCommandError(e), { host: account.hostName }));
    } finally {
      setBusy(false);
    }
  };

  const reRead = async (invite: InviteLink) => {
    try {
      const again = await api.readInvite(joinText);
      setRun({ phase: "read", invite: again.kind === "link" ? again : invite });
    } catch {
      setRun({ phase: "read", invite });
    }
  };

  const onJoin = async (
    invite: InviteLink,
    account: AccountView,
    member: string | null,
    confirmedSizeKib: number | null = null,
  ) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    setStep(null);
    setRun({ phase: "running", invite });
    try {
      const r = await api.joinBand(joinText, account.userId, member, null, confirmedSizeKib);
      if (r.status === "joined") {
        setRun({ phase: "done", bandId: r.bandId, bandName: r.bandName });
      } else if (r.resumable) {
        // Read again: the download may have finished (then discarding keeps the band).
        const again = await api.readInvite(joinText).catch(() => null);
        const now = again?.kind === "link" ? again : invite;
        const s = await api.bandSharing(invite.bandId).catch(() => null);
        setRun({ phase: "stopped", invite: now, step: s?.setup?.step ?? null });
      } else {
        setNotice({ kind: "info", lines: [t(locale, "join.cancelled")] });
        await reRead(invite);
      }
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "who_are_you") {
        setRun({ phase: "who", invite, candidates: candidatesOf(err) });
      } else if (err.code === "large_download" && sizeKibOf(err) !== null) {
        setRun({ phase: "large", invite, account, member, sizeKib: sizeKibOf(err) ?? 0 });
      } else {
        setNotice(
          stopNotice(locale, err, {
            host: invite.hostName,
            login: invite.login,
            actual: account.login,
          }),
        );
        await reRead(invite);
      }
    } finally {
      setBusy(false);
      setStopping(false);
    }
  };

  const onStop = async () => {
    if (runningBand === null) return;
    setStopping(true);
    if (!(await requestStop(api, runningBand))) setStopping(false);
  };

  const onDiscard = async (invite: InviteLink) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const r = await api.discardBandSetup(invite.bandId);
      const kept = r.status === "cancelled" && r.resumable;
      setNotice({
        kind: "info",
        lines: [t(locale, kept ? "join.discardedKept" : "join.discarded")],
      });
      setRun({ phase: "paste" });
    } catch (e) {
      setNotice(stopNotice(locale, toCommandError(e), { host: invite.hostName }));
      setRun({ phase: "stopped", invite, step: null });
    } finally {
      setBusy(false);
    }
  };

  const invite = run.phase === "read" && run.invite.kind === "link" ? run.invite : null;
  const account = invite === null ? null : joinAccount(invite, chosen);
  const blocked = invite !== null && invite.alreadyHere !== null;
  const needsConfirm = invite !== null && !invite.knownHost && !confirmed;
  const codeAccounts = overview?.accounts ?? [];
  const codeAccount = codeAccounts.find((a) => accountKey(a) === chosen) ?? codeAccounts[0] ?? null;
  // GitHub: the short code finds nothing until the invitation is accepted; the link does it.
  const codeNeedsLink = codeAccount !== null && deviceFlowOf(overview, codeAccount.host);

  // Ask the server who owns the band library (read only) once an account is chosen (M4.9d).
  const previewBand = invite !== null && !blocked ? invite.bandId : null;
  const previewUser = account?.userId ?? null;
  useEffect(() => {
    if (previewBand === null || previewUser === null) {
      setPreviewState((s) => (s.state === "none" || p.initialPreview ? s : { state: "none" }));
      return;
    }
    if (p.initialPreview) return;
    let alive = true;
    setPreviewState({ state: "loading" });
    api.previewJoin(joinText, previewUser).then(
      (preview) => alive && setPreviewState({ state: "ok", preview }),
      () => alive && setPreviewState({ state: "failed" }),
    );
    return () => {
      alive = false;
    };
  }, [api, previewBand, previewUser, joinText]);

  return (
    <ModalDialog
      id="join-dialog"
      title={
        run.phase === "discard"
          ? t(locale, "join.discardTitle", { band: run.invite.bandName })
          : t(locale, "join.title")
      }
      role={run.phase === "discard" ? "alertdialog" : "dialog"}
      onCancel={() => {
        if (run.phase === "running") void onStop();
        else if (run.phase === "discard") setRun(run.back);
        else p.onClose();
      }}
    >
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
        {stopping && <p>{t(locale, "share.stopping")}</p>}
        {run.phase === "code" && busy && <p>{t(locale, "join.codeFinding")}</p>}
      </div>
      {(run.phase === "paste" || run.phase === "read" || run.phase === "code") && (
        <div className="field wide">
          <label htmlFor={`${id}-text`}>{t(locale, "join.paste")}</label>
          <textarea
            id={`${id}-text`}
            rows={4}
            value={p.text}
            disabled={busy}
            spellCheck={false}
            aria-describedby={`${id}-hint`}
            onChange={(e) => {
              p.onText(e.target.value);
              setResolved(null);
              if (run.phase !== "paste") setRun({ phase: "paste" });
            }}
          />
          <p id={`${id}-hint`} className="hint">
            {t(locale, "join.pasteHint")}
          </p>
        </div>
      )}
      {run.phase === "paste" && (
        <div className="form-actions">
          <button
            type="button"
            className="primary"
            disabled={busy || p.text.trim() === ""}
            onClick={() => void onRead()}
          >
            {t(locale, "join.read")}
          </button>
          <button type="button" onClick={p.onClose}>
            {t(locale, "join.close")}
          </button>
        </div>
      )}
      {run.phase === "code" && (
        <>
          <p>{t(locale, "join.code", { code: run.code })}</p>
          {codeAccounts.length > 0 && (
            <fieldset className="field wide" disabled={busy}>
              <legend>{t(locale, "join.codeAccount")}</legend>
              {codeAccounts.map((a) => (
                <label key={accountKey(a)} className="radio">
                  <input
                    type="radio"
                    name={`${id}-code-account`}
                    checked={codeAccount !== null && accountKey(codeAccount) === accountKey(a)}
                    onChange={() => setChosen(accountKey(a))}
                  />
                  {t(locale, "accounts.item", { login: a.login, host: a.hostName })}
                </label>
              ))}
            </fieldset>
          )}
          {overview !== null && codeAccounts.length === 0 && (
            <>
              <p>{t(locale, "join.codeSignIn")}</p>
              <SignInForm
                api={api}
                locale={locale}
                overview={overview}
                onSignedIn={(a) => {
                  setChosen(accountKey(a));
                  setOverviewToken((n) => n + 1);
                }}
              />
            </>
          )}
          {codeNeedsLink && (
            <p className="notice notice-info">{t(locale, "github.joinLinkNeeded")}</p>
          )}
          <div className="form-actions">
            {codeAccount !== null && !codeNeedsLink && (
              <button
                type="button"
                className="primary"
                autoFocus
                disabled={busy}
                onClick={() => void onFind(codeAccount)}
              >
                {t(locale, "join.codeFind")}
              </button>
            )}
            {codeNeedsLink && (
              <button
                type="button"
                className="primary"
                autoFocus
                onClick={() => {
                  p.onText("");
                  setRun({ phase: "paste" });
                }}
              >
                {t(locale, "github.joinLink")}
              </button>
            )}
            <button type="button" onClick={p.onClose}>
              {t(locale, "join.close")}
            </button>
          </div>
        </>
      )}
      {invite !== null && (
        <>
          <InviteVerify locale={locale} invite={invite} preview={previewState} />
          <dl className="facts invite-facts">
            {inviteFacts(locale, invite).map((f) => (
              <div key={f.label}>
                <dt>{f.label}</dt>
                <dd>{f.value}</dd>
              </div>
            ))}
          </dl>
          {invite.old && (
            <p className="notice notice-error">
              {t(locale, "join.old", { days: invite.ageDays ?? 0 })}
            </p>
          )}
          {invite.alreadyHere === "linked" && <p>{t(locale, "join.linked")}</p>}
          {invite.alreadyHere === "local" && <p>{t(locale, "join.local")}</p>}
          {invite.resumable && <p>{t(locale, "join.resume")}</p>}
          {!blocked && !invite.knownHost && (
            <div className="notice notice-error unknown-host">
              <p>{t(locale, "join.unknownHost", { host: invite.hostName, from: invite.from })}</p>
              <label className="checkbox">
                <input
                  type="checkbox"
                  checked={confirmed}
                  onChange={(e) => setConfirmed(e.target.checked)}
                />
                {t(locale, "join.unknownHostConfirm", { host: invite.hostName, from: invite.from })}
              </label>
            </div>
          )}
          {!blocked && !needsConfirm && invite.accounts.length > 1 && (
            <fieldset className="field wide">
              <legend>{t(locale, "join.account")}</legend>
              {invite.accounts.map((a) => (
                <label key={accountKey(a)} className="radio">
                  <input
                    type="radio"
                    name={`${id}-account`}
                    checked={account !== null && accountKey(account) === accountKey(a)}
                    onChange={() => setChosen(accountKey(a))}
                  />
                  {t(locale, "accounts.item", { login: a.login, host: a.hostName })}
                </label>
              ))}
            </fieldset>
          )}
          {!blocked && !needsConfirm && invite.accounts.length === 1 && account !== null && (
            <p>{t(locale, "join.as", { login: account.login, host: account.hostName })}</p>
          )}
          {!blocked && !needsConfirm && account === null && (
            <SignInForm
              api={api}
              locale={locale}
              overview={overview}
              fixed={{
                host: invite.host,
                hostName: invite.hostName,
                clientId: builtInHost(overview, invite.host) ? null : invite.clientId,
                login: invite.login,
              }}
              onSignedIn={() => void reRead(invite)}
            />
          )}
          <div className="form-actions">
            {!blocked && !needsConfirm && account !== null && (
              <button
                type="button"
                className="primary"
                autoFocus
                disabled={busy}
                onClick={() => void onJoin(invite, account, null)}
              >
                {invite.resumable
                  ? t(locale, "join.continue", { band: invite.bandName })
                  : t(locale, "join.start", { band: invite.bandName })}
              </button>
            )}
            {invite.resumable && (
              <button
                type="button"
                disabled={busy}
                onClick={() => setRun({ phase: "discard", invite, back: run })}
              >
                {t(locale, "join.discard")}
              </button>
            )}
            <button type="button" onClick={p.onClose}>
              {t(locale, "join.close")}
            </button>
          </div>
        </>
      )}
      {run.phase === "running" && (
        <>
          <p>{t(locale, "join.running", { band: run.invite.bandName })}</p>
          <StepList locale={locale} kind="join" reached={step} running />
          <div className="form-actions">
            <button type="button" disabled={stopping} onClick={() => void onStop()}>
              {t(locale, "join.stop")}
            </button>
          </div>
        </>
      )}
      {run.phase === "stopped" && (
        <JoinStopped
          locale={locale}
          run={run}
          busy={busy}
          account={joinAccount(run.invite, chosen)}
          onContinue={(a) => void onJoin(run.invite, a, null)}
          onDiscard={() => setRun({ phase: "discard", invite: run.invite, back: run })}
          onClose={p.onClose}
        />
      )}
      {run.phase === "discard" && (
        <>
          <p>
            {run.invite.bandLocal
              ? t(locale, "join.discardTextKept")
              : t(locale, "join.discardText", { host: run.invite.hostName })}
          </p>
          <div className="form-actions">
            <button type="button" autoFocus disabled={busy} onClick={() => setRun(run.back)}>
              {t(locale, "join.discardKeep")}
            </button>
            <button
              type="button"
              className="danger"
              disabled={busy}
              onClick={() => void onDiscard(run.invite)}
            >
              {t(locale, "join.discardConfirm")}
            </button>
          </div>
        </>
      )}
      {run.phase === "large" && (
        <>
          <h3>{t(locale, "join.large.title")}</h3>
          <p>{t(locale, "join.large.text", { size: megabytes(run.sizeKib) })}</p>
          <div className="form-actions">
            <button
              type="button"
              autoFocus
              disabled={busy}
              onClick={() => {
                void reRead(run.invite);
              }}
            >
              {t(locale, "join.large.cancel")}
            </button>
            <button
              type="button"
              className="primary"
              disabled={busy}
              onClick={() => void onJoin(run.invite, run.account, run.member, run.sizeKib)}
            >
              {t(locale, "join.large.confirm", { size: megabytes(run.sizeKib) })}
            </button>
          </div>
        </>
      )}
      {run.phase === "who" && (
        <>
          <fieldset className="field wide">
            <legend>{t(locale, "join.who", { band: run.invite.bandName })}</legend>
            {run.candidates.map((c) => (
              <label key={c.id} className="radio">
                <input
                  type="radio"
                  name={`${id}-who`}
                  checked={who === c.id}
                  onChange={() => setWho(c.id)}
                />
                {c.displayName}
              </label>
            ))}
            <label className="radio">
              <input
                type="radio"
                name={`${id}-who`}
                checked={who === "new"}
                onChange={() => setWho("new")}
              />
              {t(locale, "join.whoNew")}
            </label>
          </fieldset>
          <div className="form-actions">
            <button
              type="button"
              className="primary"
              disabled={busy}
              onClick={() => {
                const inv = run.invite;
                const acc = joinAccount(inv, chosen);
                if (acc !== null) void onJoin(inv, acc, who);
              }}
            >
              {t(locale, "join.whoContinue")}
            </button>
            <button type="button" onClick={p.onClose}>
              {t(locale, "join.close")}
            </button>
          </div>
        </>
      )}
      {run.phase === "done" && (
        <>
          <NoticeBox
            notice={{ kind: "success", lines: [t(locale, "join.done", { band: run.bandName })] }}
          />
          <div className="form-actions">
            <button
              type="button"
              className="primary"
              autoFocus
              onClick={() => p.onJoined(run.bandId)}
            >
              {t(locale, "join.open")}
            </button>
          </div>
        </>
      )}
    </ModalDialog>
  );
}

/** A built-in host signs in with its own client ID; an invitation's one is ignored (L1). */
function builtInHost(overview: SharingOverview | null, host: string): boolean {
  return overview === null || overview.presets.some((p) => p.host === host);
}

/** Download size in whole MB (rounded up). */
function megabytes(kib: number): string {
  return String(Math.max(1, Math.ceil(kib / 1024)));
}

/**
 * Where the invitation leads (L3): the server address and the band library name, prominent,
 * and what the server says about the library (owner, private or public, your access) with
 * warnings (`preview_join`, M4.9d). Without a signed-in account, or while the server cannot be
 * asked, the owner stays unchecked and the text says so.
 */
function InviteVerify(p: { locale: Locale; invite: InviteLink; preview: PreviewState }) {
  const { locale, invite, preview } = p;
  const v = preview.state === "ok" ? preview.preview : null;
  return (
    <div className="join-verify">
      <dl className="join-verify-facts">
        <div>
          <dt>{t(locale, "join.verify.host")}</dt>
          <dd>{invite.host}</dd>
        </div>
        <div>
          <dt>{t(locale, "join.verify.library")}</dt>
          <dd>{invite.bandName}</dd>
        </div>
        {v !== null && (
          <>
            <div>
              <dt>{t(locale, "join.verify.owner")}</dt>
              <dd>{v.ownerLogin ?? t(locale, "join.verify.unknown")}</dd>
            </div>
            <div>
              <dt>{t(locale, "join.verify.visibility")}</dt>
              <dd>
                {v.private === null
                  ? t(locale, "join.verify.unknown")
                  : t(locale, v.private ? "join.verify.private" : "join.verify.public")}
              </dd>
            </div>
            <div>
              <dt>{t(locale, "join.verify.access")}</dt>
              <dd>{t(locale, `join.verify.access.${v.access}` as MessageKey)}</dd>
            </div>
          </>
        )}
      </dl>
      {preview.state === "loading" && <p className="hint">{t(locale, "join.verify.checking")}</p>}
      {preview.state === "none" && (
        <p className="notice notice-error">{t(locale, "join.verify.unchecked")}</p>
      )}
      {preview.state === "failed" && (
        <p className="notice notice-error">{t(locale, "join.verify.failed")}</p>
      )}
      {v !== null &&
        previewNotices(locale, v).map((n) => (
          <p
            key={n.text}
            className={n.kind === "warn" ? "notice notice-error" : "notice notice-info"}
          >
            {n.text}
          </p>
        ))}
    </div>
  );
}

/** A join stopped by the user: what was copied stays; continue or discard (M4.5c). */
function JoinStopped(p: {
  locale: Locale;
  run: { invite: InviteLink; step: SetupStep | null };
  busy: boolean;
  account: AccountView | null;
  onContinue: (account: AccountView) => void;
  onDiscard: () => void;
  onClose: () => void;
}) {
  const { locale, run, account } = p;
  return (
    <>
      <p>{t(locale, "join.stopped", { band: run.invite.bandName })}</p>
      {run.step !== null && (
        <StepList locale={locale} kind="join" reached={run.step} running={false} />
      )}
      <div className="form-actions">
        {account !== null && (
          <button
            type="button"
            className="primary"
            autoFocus
            disabled={p.busy}
            onClick={() => p.onContinue(account)}
          >
            {t(locale, "join.continue", { band: run.invite.bandName })}
          </button>
        )}
        <button type="button" disabled={p.busy} onClick={p.onDiscard}>
          {t(locale, "join.discard")}
        </button>
        <button type="button" onClick={p.onClose}>
          {t(locale, "join.close")}
        </button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------------------------
// Invite (members screen)

type InviteRun =
  | { phase: "form" }
  | { phase: "confirm"; found: boolean; login: string; fullName: string }
  | { phase: "done"; made: InviteMade };

export interface InviteDialogProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  hostName: string;
  /** `null`: a new member. */
  member: MemberSummary | null;
  /** Send the invite again (the member has an account at the band's host). */
  again: boolean;
  onInvited: () => void;
  onClose: () => void;
  /** The login to invite (an expired invitation: the same account again). */
  initialLogin?: string | undefined;
  /** Tests: start with this state. */
  initialRun?: InviteRun;
}

export function InviteDialog(p: InviteDialogProps) {
  const { api, locale, bandId, hostName, member } = p;
  const id = useId();
  const [name, setName] = useState(member?.displayName ?? "");
  const [login, setLogin] = useState(p.initialLogin ?? "");
  const [run, setRun] = useState<InviteRun>(p.initialRun ?? { phase: "form" });
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const started = useRef(false);

  const fail = (e: unknown) =>
    setNotice(stopNotice(locale, toCommandError(e) as CommandError, { host: hostName }));

  useEffect(() => {
    if (!p.again || member === null || started.current || p.initialRun !== undefined) return;
    started.current = true;
    setBusy(true);
    api.inviteAgain(bandId, member.id).then(
      (made) => {
        setBusy(false);
        setRun({ phase: "done", made });
      },
      (e: unknown) => {
        setBusy(false);
        fail(e);
      },
    );
  });

  const onCheck = async () => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const f = await api.findHostUser(bandId, login.trim());
      setRun({ phase: "confirm", found: f.found, login: f.login, fullName: f.fullName });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const onInvite = async (confirmedLogin: string) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const made = await api.inviteMember(bandId, name.trim(), confirmedLogin, member?.id ?? null);
      setRun({ phase: "done", made });
      p.onInvited();
    } catch (e) {
      fail(e);
      setRun({ phase: "form" });
    } finally {
      setBusy(false);
    }
  };

  const shownName = name.trim() === "" ? (member?.displayName ?? "") : name.trim();
  return (
    <ModalDialog
      id="invite-dialog"
      title={
        member === null
          ? t(locale, "invite.titleNew")
          : t(locale, "invite.title", { name: member.displayName })
      }
      onCancel={p.onClose}
    >
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      {run.phase === "form" && !p.again && (
        <form
          noValidate
          onSubmit={(e) => {
            e.preventDefault();
            if (login.trim() !== "" && name.trim() !== "") void onCheck();
          }}
        >
          <div className="form-grid">
            <div className="field wide">
              <label htmlFor={`${id}-name`}>{t(locale, "invite.name")}</label>
              <input
                id={`${id}-name`}
                value={name}
                disabled={busy}
                autoFocus={member === null}
                onChange={(e) => setName(e.target.value)}
              />
            </div>
            <div className="field wide">
              <label htmlFor={`${id}-login`}>{t(locale, "invite.login", { host: hostName })}</label>
              <input
                id={`${id}-login`}
                value={login}
                disabled={busy}
                autoFocus={member !== null}
                spellCheck={false}
                autoComplete="off"
                aria-describedby={`${id}-login-hint`}
                onChange={(e) => setLogin(e.target.value)}
              />
              <p id={`${id}-login-hint`} className="hint">
                {t(locale, "invite.loginHint", { host: hostName })}
              </p>
            </div>
          </div>
          <div className="form-actions">
            <button
              type="submit"
              className="primary"
              disabled={busy || login.trim() === "" || name.trim() === ""}
            >
              {t(locale, "invite.check")}
            </button>
            <button type="button" onClick={p.onClose}>
              {t(locale, "invite.close")}
            </button>
          </div>
        </form>
      )}
      {run.phase === "form" && p.again && <p>{t(locale, "invite.busy")}</p>}
      {run.phase === "confirm" && (
        <>
          <p className="invite-confirm">
            {run.found
              ? run.fullName !== ""
                ? t(locale, "invite.found", {
                    fullName: run.fullName,
                    login: run.login,
                    host: hostName,
                  })
                : t(locale, "invite.foundNoName", { login: run.login, host: hostName })
              : t(locale, "invite.notFound", { login: run.login, host: hostName })}
          </p>
          <div className="form-actions">
            <button
              type="button"
              className="primary"
              autoFocus
              disabled={busy}
              onClick={() => void onInvite(run.login)}
            >
              {run.found ? t(locale, "invite.yes") : t(locale, "invite.anyway")}
            </button>
            <button type="button" disabled={busy} onClick={() => setRun({ phase: "form" })}>
              {t(locale, "invite.change")}
            </button>
          </div>
        </>
      )}
      {run.phase === "done" && (
        <InviteResultView locale={locale} made={run.made} name={shownName} onClose={p.onClose} />
      )}
    </ModalDialog>
  );
}

function InviteResultView(p: {
  locale: Locale;
  made: InviteMade;
  name: string;
  onClose: () => void;
}) {
  const { locale, made } = p;
  return (
    <>
      <p>{t(locale, "invite.sendThis", { name: p.name })}</p>
      <CopyField
        locale={locale}
        label={t(locale, "invite.messageLabel")}
        value={inviteMessage(locale, made, p.name)}
        copyLabel={t(locale, "invite.copyMessage")}
        multiline
      />
      <CopyField
        locale={locale}
        label={t(locale, "invite.link")}
        value={made.link}
        copyLabel={t(locale, "invite.copyLink")}
      />
      <CopyField
        locale={locale}
        label={t(locale, "invite.codeLabel")}
        value={made.code}
        copyLabel={t(locale, "invite.copyCode")}
        large
      />
      {!made.accessEffective && (
        <p className="hint">
          {t(locale, "invite.mustAccept", { login: made.login, host: made.hostName })}
        </p>
      )}
      {!made.synced && <p className="hint">{t(locale, "invite.notSynced")}</p>}
      <div className="form-actions">
        <button type="button" className="primary" onClick={p.onClose}>
          {t(locale, "invite.close")}
        </button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------------------------
// Settings → Diagnostics

export function DiagnosticsSection(p: { api: DesktopApi; locale: Locale; initial?: Diagnostics }) {
  const { api, locale } = p;
  const [diag, setDiag] = useState<Diagnostics | null>(p.initial ?? null);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (p.initial !== undefined && tick === 0) return;
    let alive = true;
    api.diagnostics().then(
      (d) => alive && setDiag(d),
      () => undefined,
    );
    return () => {
      alive = false;
    };
  }, [api, tick, p.initial]);
  const dash = t(locale, "diag.none");
  const time = (ms: number | null) => (ms === null ? dash : timeText(locale, ms));
  return (
    <section aria-labelledby="settings-diag" className="diagnostics">
      <h2 id="settings-diag">{t(locale, "diag.title")}</h2>
      <p>{t(locale, "diag.intro")}</p>
      {diag === null && <p>{t(locale, "accounts.loading")}</p>}
      {diag !== null && (
        <>
          <dl className="facts">
            <dt>{t(locale, "diag.version")}</dt>
            <dd>{diag.appVersion}</dd>
            <dt>{t(locale, "diag.formats")}</dt>
            <dd>
              {diag.libraryFormat}, {diag.inviteFormat}
            </dd>
            <dt>{t(locale, "diag.store")}</dt>
            <dd>{t(locale, `diag.store.${diag.credentialStore}`)}</dd>
            <dt>{t(locale, "diag.accounts")}</dt>
            <dd>
              {diag.accounts.length === 0
                ? dash
                : diag.accounts
                    .map(
                      (a) =>
                        t(locale, "diag.accountItem", {
                          login: a.login,
                          host: a.host,
                          kind: t(locale, `diag.kind.${a.kind}`),
                        }) +
                        (a.serverVersion === null
                          ? ""
                          : ` · ${t(locale, "diag.serverVersion", { version: a.serverVersion })}`),
                    )
                    .join("; ")}
            </dd>
          </dl>
          {diag.bands.length > 0 && (
            <div className="table-scroll">
              <table className="diag-table">
                <caption>{t(locale, "diag.bands")}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t(locale, "diag.col.band")}</th>
                    <th scope="col">{t(locale, "diag.col.host")}</th>
                    <th scope="col">{t(locale, "diag.col.library")}</th>
                    <th scope="col">{t(locale, "diag.col.lastSync")}</th>
                    <th scope="col">{t(locale, "diag.col.lastAttempt")}</th>
                    <th scope="col">{t(locale, "diag.col.problem")}</th>
                    <th scope="col">{t(locale, "diag.col.pending")}</th>
                    <th scope="col">{t(locale, "diag.col.setup")}</th>
                  </tr>
                </thead>
                <tbody>
                  {diag.bands.map((b) => (
                    <tr key={b.bandName + (b.library ?? "")}>
                      <th scope="row">{b.bandName}</th>
                      <td>{b.host ?? dash}</td>
                      <td>
                        <code>{b.library ?? dash}</code>
                      </td>
                      <td>{time(b.lastSyncMs)}</td>
                      <td>{time(b.lastAttemptMs)}</td>
                      <td>
                        <code>{b.lastErrorCode ?? dash}</code>
                        {b.lastErrorCode !== null && b.consecutiveFailures > 1 && (
                          <span className="hint">
                            {" "}
                            · {t(locale, "diag.failures", { n: b.consecutiveFailures })}
                          </span>
                        )}
                      </td>
                      <td>{b.pendingChanges}</td>
                      <td>
                        <code>{b.setupStep ?? dash}</code>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <div className="form-actions">
            <button type="button" onClick={() => setTick((n) => n + 1)}>
              {t(locale, "diag.refresh")}
            </button>
          </div>
        </>
      )}
    </section>
  );
}
