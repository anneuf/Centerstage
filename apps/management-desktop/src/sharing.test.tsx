// Band sharing UI (M4.5b): status texts, stop messages, invitation facts and the dialogs'
// screens (static render with a start state). Synthetic names only.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { LOCALES, t } from "./i18n.js";
import { sizeKibOf, toCommandError } from "./ipc.js";
import type {
  AccountView,
  AutoSyncResult,
  BandSharing,
  CommandError,
  DesktopApi,
  Diagnostics,
  InviteLink,
  InviteMade,
  JoinPreview,
  MemberSummary,
  SyncStatusView,
} from "./ipc.js";
import { NO_REVIEW } from "./reviewFixtures.js";
import {
  MemberRemoveDialog,
  ShareFirstHint,
  hostAccountText,
  invitationOf,
  removableAt,
} from "./membersScreens.js";
import {
  JOIN_STEPS,
  SHARE_STEPS,
  TOKEN_PERMISSIONS,
  inviteFacts,
  inviteMessage,
  previewNotices,
  requestStop,
  startAutoSync,
  stepStates,
  stopNotice,
  syncStatusText,
  uploadText,
} from "./sharingModel.js";
import {
  DeviceCodePanel,
  DiagnosticsSection,
  InviteDialog,
  deviceFlowOf,
  JoinDialog,
  type PreviewState,
  ShareDialog,
  SignInForm,
  SignInLinkRow,
} from "./sharingScreens.js";

const never = () => new Promise<never>(() => undefined);
const noop = () => undefined;
/** An API whose calls never answer (the first render). */
const pending = new Proxy({}, { get: () => never }) as DesktopApi;

const HOST = "https://band-host.example";
const band = { id: "b1", name: "Synthetic Band", keyNotation: "english" as const };

function status(over: Partial<SyncStatusView> = {}): SyncStatusView {
  return {
    state: "synced",
    reason: null,
    lastSyncMs: null,
    pendingChanges: 0,
    hostName: "band-host.example",
    review: NO_REVIEW,
    ...over,
  };
}

const account: AccountView = {
  host: HOST,
  hostName: "band-host.example",
  userId: 1,
  login: "alex",
  fullName: "Alex Leader",
  kind: "oauth",
  bands: [],
};

function invite(over: Partial<InviteLink> = {}): InviteLink {
  return {
    kind: "link",
    bandId: "b1",
    bandName: "Synthetic Band",
    from: "Alex Leader",
    host: HOST,
    hostName: "band-host.example",
    login: "sam",
    issued: "2026-12-01",
    ageDays: 16,
    old: false,
    knownHost: true,
    clientId: null,
    accounts: [account],
    alreadyHere: null,
    resumable: false,
    bandLocal: false,
    code: "ABCD-EFGH",
    ...over,
  };
}

const made: InviteMade = {
  memberId: "m2",
  login: "sam",
  link: "centerstage://join?x=1",
  code: "ABCD-EFGH",
  issued: "2026-12-17",
  accessEffective: false,
  hostName: "band-host.example",
  bandName: "Synthetic Band",
  synced: true,
};

const sharing: BandSharing = {
  bandId: "b1",
  remote: null,
  setup: null,
  operation: null,
  sync: status({ state: "not_shared", hostName: null }),
  drafts: 2,
};

/** No `{placeholder}` left over and no empty text. */
function clean(html: string, what: string) {
  expect(html, what).not.toMatch(/\{[a-zA-Z]+\}/);
  expect(html.length, what).toBeGreaterThan(0);
}

describe("sharing model", () => {
  it("marks steps done, current and waiting", () => {
    expect(stepStates(SHARE_STEPS, null, true)[0]).toBe("current");
    expect(stepStates(JOIN_STEPS, "signed_in", true)).toEqual(["done", "current", "todo"]);
    expect(stepStates(JOIN_STEPS, "signed_in", false)).toEqual(["done", "todo", "todo"]);
    expect(stepStates(JOIN_STEPS, "linked", false)).toEqual(["done", "done", "done"]);
  });

  it("has a status text for every state in every language", () => {
    const states: SyncStatusView[] = [
      status({ state: "not_shared" }),
      status({ state: "not_yet" }),
      status({ state: "synced", lastSyncMs: 1_000 }),
      status({ state: "synced", pendingChanges: 3 }),
      status({ state: "syncing" }),
      status({ state: "offline", pendingChanges: 2 }),
      status({ state: "local_storage" }),
      status({ state: "needs_attention", reason: "sign_in_required" }),
      status({ state: "needs_attention", reason: "something_new" }),
    ];
    for (const l of LOCALES) {
      for (const s of states) {
        const { text } = syncStatusText(l, s, null, 2_000);
        clean(text, `${l} ${s.state}`);
      }
    }
    expect(syncStatusText("en", status({ state: "offline" }), null).kind).toBe("warn");
    expect(syncStatusText("en", status({ state: "local_storage" }), null).kind).toBe("error");
    expect(syncStatusText("en", status({ state: "synced", lastSyncMs: 1 }), null).kind).toBe("ok");
  });

  it("shows the upload progress while syncing", () => {
    const up = { assetsDone: 1, assetsTotal: 4, bytesDone: 2_500_000, bytesTotal: 80_000_000 };
    const op = { kind: "share" as const, bandId: "b1", step: null, upload: up, cancelling: false };
    const { text, kind } = syncStatusText("en", status({ state: "syncing" }), op);
    expect(kind).toBe("busy");
    expect(text).toContain(uploadText("en", up));
    expect(uploadText("en", { ...up, bytesTotal: 0 })).toMatch(/1.*4/);
  });

  it("stops with our own words, never the backend's detail", () => {
    const err = (code: string): CommandError =>
      ({ code, message: "C:\\Users\\someone\\secret detail" }) as CommandError;
    for (const l of LOCALES) {
      for (const code of ["not_private", "name_taken", "offline", "brand_new_code"]) {
        const n = stopNotice(l, err(code), { host: "band-host.example" });
        expect(n.kind).toBe("error");
        for (const line of n.lines) {
          expect(line).not.toContain("secret detail");
          clean(line, `${l} ${code}`);
        }
      }
    }
    expect(stopNotice("en", err("not_private")).lines[0]).not.toBe(
      stopNotice("en", err("offline")).lines[0],
    );
  });

  it("lists the invitation's facts and builds the message to forward", () => {
    const facts = inviteFacts("en", invite());
    expect(facts.map((f) => f.value)).toEqual([
      "Synthetic Band",
      "Alex Leader",
      "band-host.example",
      "sam",
      "2026-12-01",
    ]);
    expect(inviteFacts("en", invite({ issued: null }))).toHaveLength(4);
    const msg = inviteMessage("de", made, "Sam");
    expect(msg).toContain(made.link);
    expect(msg).toContain(made.code);
    expect(msg).toContain("Sam");
  });

  it("shows a member's host account or that they are not invited yet", () => {
    const m = { displayName: "Sam" } as MemberSummary;
    expect(hostAccountText("en", m, HOST)).toBe(
      t("en", "members.notInvited", { host: "band-host.example" }),
    );
    const withAccount = { ...m, hostAccounts: [{ host: HOST, userId: 2, login: "sam" }] };
    expect(hostAccountText("en", withAccount, HOST)).toBe("Account: sam on band-host.example");
  });
});

describe("GitHub sign-in and invitations (M4.9b)", () => {
  const overview = {
    accounts: [],
    presets: [{ label: "GitHub", host: "https://github.com", deviceFlow: true }],
    credentialStore: "os" as const,
    signInRunning: false,
    testHost: null,
    testDeviceFlow: false,
    githubInstall: false,
  };

  it("uses the code flow for GitHub, however the address is typed", () => {
    expect(deviceFlowOf(overview, "https://github.com")).toBe(true);
    expect(deviceFlowOf(overview, "GitHub.com")).toBe(true);
    expect(deviceFlowOf(overview, "https://band-host.example")).toBe(false);
    expect(deviceFlowOf(null, "github.com")).toBe(false);
    const test = { ...overview, testHost: HOST, testDeviceFlow: true };
    expect(deviceFlowOf(test, HOST)).toBe(true);
  });

  it("shows the code in large type with copy-and-open, cancel and the warning, in every language", () => {
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <DeviceCodePanel
          locale={l}
          code={{
            host: "https://github.com",
            hostName: "github.com",
            userCode: "WDJB-MJHT",
            verificationUri: "https://github.com/login/device",
            expiresInSecs: 900,
          }}
          onOpen={() => Promise.resolve()}
          onCancel={noop}
        />,
      );
      expect(html, l).toContain("WDJB-MJHT");
      expect(html, l).toContain('class="device-code"');
      expect(html, l).toContain(t(l, "github.copyOpen"));
      expect(html, l).toContain(t(l, "github.cancel"));
      expect(html, l).toContain(t(l, "github.warning"));
      expect(html, l).toContain(t(l, "github.expiresIn", { time: "15:00" }));
    }
  });

  it("stops with its own words when GitHub is not set up or the invitation ran out", () => {
    for (const l of LOCALES) {
      const a = stopNotice(l, toCommandError({ code: "not_configured", message: "m" }));
      expect(a.lines).toEqual([t(l, "stop.not_configured")]);
      const b = stopNotice(l, toCommandError({ code: "invitation_expired", message: "m" }));
      expect(b.lines).toEqual([t(l, "stop.invitation_expired")]);
    }
  });

  it("matches an open invitation to the member's account at the band's server", () => {
    const m = {
      ...({ displayName: "Sam" } as MemberSummary),
      hostAccounts: [{ host: "https://github.com", userId: 2, login: "Sam" }],
    };
    const open = [{ login: "sam", userId: 2, expired: true }];
    expect(invitationOf(m, "https://github.com", open)).toEqual(open[0]);
    expect(invitationOf(m, "https://band-host.example", open)).toBeNull();
    expect(invitationOf(m, "https://github.com", [])).toBeNull();
  });
});

describe("sharing screens", () => {
  it("offers browser sign-in, cancel-free start and the token way with fixed permission names", () => {
    const html = renderToStaticMarkup(
      <SignInForm
        api={pending}
        locale="en"
        overview={{
          accounts: [],
          presets: [],
          credentialStore: "os",
          signInRunning: false,
          testHost: null,
          testDeviceFlow: false,
          githubInstall: false,
        }}
        onSignedIn={noop}
      />,
    );
    expect(html).toContain(t("en", "signin.server"));
    for (const p of TOKEN_PERMISSIONS) expect(html).toContain(p);
    expect(html).toContain('type="password"');
  });

  it("offers the sign-in link once known, with the wrong-account hint (B.6)", () => {
    for (const l of LOCALES) {
      const none = renderToStaticMarkup(<SignInLinkRow locale={l} link={null} />);
      expect(none).not.toContain(t(l, "signin.copyLink"));
      expect(none).toContain(t(l, "signin.copyLinkHint"));
      const html = renderToStaticMarkup(<SignInLinkRow locale={l} link="https://h.example/a" />);
      expect(html).toContain(t(l, "signin.copyLink"));
      expect(html).not.toContain("https://h.example/a");
    }
  });

  it("tells an unshared band's members screen to share first, with a way to Settings (B.7)", () => {
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(<ShareFirstHint locale={l} onShare={noop} />);
      expect(html).toContain(t(l, "members.shareFirst"));
      expect(html).toContain(t(l, "members.shareFirstButton"));
      expect(renderToStaticMarkup(<ShareFirstHint locale={l} />)).not.toContain("<button");
    }
  });

  it("renders the share dialog's screens in every language", () => {
    for (const l of LOCALES) {
      for (const initialRun of [
        { phase: "choose" as const },
        { phase: "running" as const },
        { phase: "done" as const, hostName: "band-host.example", protected: true },
        {
          phase: "stopped" as const,
          notice: { kind: "error" as const, lines: [t(l, "stop.not_private")] },
        },
      ]) {
        const html = renderToStaticMarkup(
          <ShareDialog
            api={pending}
            locale={l}
            band={band}
            sharing={sharing}
            onOpenMembers={noop}
            onClose={noop}
            initialRun={initialRun}
          />,
        );
        clean(html, `${l} share ${initialRun.phase}`);
      }
    }
  });

  it("renders the join dialog: facts, an old invitation, resume and who-are-you", () => {
    for (const l of LOCALES) {
      const runs = [
        { phase: "paste" as const },
        { phase: "read" as const, invite: invite({ old: true, ageDays: 45 }) },
        { phase: "read" as const, invite: invite({ knownHost: false, accounts: [] }) },
        { phase: "read" as const, invite: invite({ resumable: true }) },
        { phase: "read" as const, invite: invite({ alreadyHere: "linked" }) },
        { phase: "running" as const, invite: invite() },
        {
          phase: "who" as const,
          invite: invite(),
          candidates: [{ id: "m2", displayName: "Sam Drums" }],
        },
        { phase: "done" as const, bandId: "b1", bandName: "Synthetic Band" },
      ];
      for (const initialRun of runs) {
        const html = renderToStaticMarkup(
          <JoinDialog
            api={pending}
            locale={l}
            text=""
            onText={noop}
            onJoined={noop}
            onClose={noop}
            initialRun={initialRun}
          />,
        );
        clean(html, `${l} join ${initialRun.phase}`);
      }
    }
    const old = renderToStaticMarkup(
      <JoinDialog
        api={pending}
        locale="en"
        text=""
        onText={noop}
        onJoined={noop}
        onClose={noop}
        initialRun={{ phase: "read", invite: invite({ old: true, ageDays: 45 }) }}
      />,
    );
    expect(old).toContain("45");
    expect(old).toContain("Synthetic Band");
  });

  it("shows the invitation with link and code and copy buttons", () => {
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <InviteDialog
          api={pending}
          locale={l}
          bandId="b1"
          hostName="band-host.example"
          member={null}
          again={false}
          onInvited={noop}
          onClose={noop}
          initialRun={{ phase: "done", made }}
        />,
      );
      clean(html, `${l} invite done`);
      expect(html).toContain(made.code);
      expect(html).toContain(t(l, "invite.copyLink"));
      expect(html).toContain(t(l, "invite.copyCode"));
    }
  });

  it("shows diagnostics without tokens or user folders", () => {
    const diag: Diagnostics = {
      appVersion: "0.1.0",
      libraryFormat: "1",
      inviteFormat: "1",
      credentialStore: "os",
      accounts: [{ host: HOST, login: "alex", kind: "oauth", serverVersion: "1.22" }],
      bands: [
        {
          bandName: "Synthetic Band",
          host: HOST,
          library: "alex/synthetic-band",
          login: "alex",
          setupStep: null,
          lastSyncMs: 1_000,
          lastAttemptMs: 1_000,
          lastErrorCode: "offline",
          consecutiveFailures: 3,
          pendingChanges: 0,
        },
      ],
    };
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <DiagnosticsSection api={pending} locale={l} initial={diag} />,
      );
      clean(html, `${l} diagnostics`);
      expect(html).toContain("offline");
      expect(html).toContain("0.1.0");
      expect(html).toContain(t(l, "diag.failures", { n: 3 }));
    }
  });

  it("joins with a code, stops, continues and discards (M4.5c)", () => {
    const stopped = { phase: "stopped" as const, invite: invite(), step: "downloaded" as const };
    for (const l of LOCALES) {
      const runs = [
        { phase: "code" as const, code: "ABCDE-FGHJK" },
        stopped,
        { phase: "discard" as const, invite: invite(), back: stopped },
      ];
      for (const initialRun of runs) {
        const html = renderToStaticMarkup(
          <JoinDialog
            api={pending}
            locale={l}
            text="ABCDE-FGHJK"
            onText={noop}
            onJoined={noop}
            onClose={noop}
            initialRun={initialRun}
          />,
        );
        clean(html, `${l} join ${initialRun.phase}`);
      }
      for (const code of ["code_not_found", "code_ambiguous"]) {
        const n = stopNotice(l, { code, message: "alex/centerstage-x" } as CommandError);
        expect(n.lines[0]).not.toBe(t(l, "stop.other"));
        expect(n.lines[0]).not.toContain("alex/");
      }
    }
    const render = (initialRun: NonNullable<Parameters<typeof JoinDialog>[0]["initialRun"]>) =>
      renderToStaticMarkup(
        <JoinDialog
          api={pending}
          locale="en"
          text="ABCDE-FGHJK"
          onText={noop}
          onJoined={noop}
          onClose={noop}
          initialRun={initialRun}
          initialResolved={`centerstage:join?v=1&host=${encodeURIComponent(HOST)}&repo=alex%2Fx`}
        />,
      );
    const stoppedHtml = render(stopped);
    expect(stoppedHtml).toContain("Continue joining “Synthetic Band”");
    expect(stoppedHtml).toContain("Discard…");
    const discard = render({ phase: "discard", invite: invite(), back: stopped });
    expect(discard).toContain('role="alertdialog"');
    expect(discard).toContain("partial download is removed from this computer only");
    expect(discard).not.toContain("stays on this computer");
    // Download finished: discard keeps the band (cs-app `discard_setup`), and says so.
    const keptRun = { phase: "stopped" as const, invite: invite({ bandLocal: true }), step: null };
    for (const l of LOCALES) {
      const kept = renderToStaticMarkup(
        <JoinDialog
          api={pending}
          locale={l}
          text=""
          onText={noop}
          onJoined={noop}
          onClose={noop}
          initialRun={{ phase: "discard", invite: invite({ bandLocal: true }), back: keptRun }}
        />,
      );
      clean(kept, `${l} discard kept`);
      expect(kept).toContain(t(l, "join.discardTextKept"));
      expect(kept).not.toContain(t(l, "join.discardText", { host: "band-host.example" }));
    }
    expect(t("en", "join.discardTextKept")).toBe(
      "The band stays on this computer but is no longer kept in sync with the band. You can join again later.",
    );
    // The code's invitation link is a data format: never shown, the pasted code stays.
    const found = render({ phase: "read", invite: invite({ issued: null }) });
    expect(found).not.toContain("repo=");
    expect(found).toContain("ABCDE-FGHJK");
  });

  it("never shows the invitation link's query in a label (M4.5c)", () => {
    const link = `centerstage:join?v=1&host=${encodeURIComponent(HOST)}&repo=alex%2Fsynthetic`;
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <InviteDialog
          api={pending}
          locale={l}
          bandId="b1"
          hostName="band-host.example"
          member={null}
          again={false}
          onInvited={noop}
          onClose={noop}
          initialRun={{ phase: "done", made: { ...made, link } }}
        />,
      );
      // The link is kept as it is in the copy fields (it is a format, not UI text) …
      expect(html).toContain("repo=alex%2Fsynthetic");
      // … but no label, heading or accessible name shows it.
      expect(html).not.toMatch(/<label[^>]*>[^<]*repo=/);
      expect(html).not.toMatch(/aria-label="[^"]*repo=/);
      expect(html).not.toMatch(/<h2[^>]*>[^<]*repo=/);
    }
  });

  it("offers Remove… only for other members with an account at the band's server (M4.5c)", () => {
    const m = {
      id: "m2",
      displayName: "Synthetic Sam",
      hostAccounts: [{ host: HOST, userId: 2, login: "sam" }],
    } as MemberSummary;
    expect(removableAt(m, HOST, "alex")).toBe(true);
    expect(removableAt(m, HOST, "SAM")).toBe(false);
    expect(removableAt(m, "https://other.example", "alex")).toBe(false);
    expect(removableAt({ ...m, hostAccounts: [] }, HOST, "alex")).toBe(false);
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <MemberRemoveDialog
          locale={l}
          member={m}
          host={HOST}
          hostName="band-host.example"
          busy={false}
          onConfirm={noop}
          onCancel={noop}
        />,
      );
      clean(html, `${l} remove`);
      expect(html).toContain('role="alertdialog"');
      expect(html).toContain("sam");
      expect(html).toContain(t(l, "remove.confirm"));
    }
  });
});

describe("automatic sync (M4.5c)", () => {
  /** A fake timer/focus source and a controllable `autoSync`. */
  function harness() {
    let tick: (() => void) | null = null;
    let focus: (() => void) | null = null;
    const resolvers: ((r: AutoSyncResult) => void)[] = [];
    const autoSync = vi.fn(() => new Promise<AutoSyncResult>((resolve) => resolvers.push(resolve)));
    const onSynced = vi.fn();
    const stop = startAutoSync(autoSync, onSynced, {
      setInterval: (run, ms) => {
        expect(ms).toBe(60_000);
        tick = run;
        return 1;
      },
      clearInterval: () => {
        tick = null;
      },
      onFocus: (run) => {
        focus = run;
        return () => {
          focus = null;
        };
      },
    });
    return {
      autoSync,
      onSynced,
      stop,
      tick: () => tick?.(),
      focus: () => focus?.(),
      answer: async (r: AutoSyncResult) => {
        resolvers.shift()?.(r);
        await Promise.resolve();
        await Promise.resolve();
      },
      stopped: () => tick === null && focus === null,
    };
  }

  it("runs at once, every minute and on focus, never twice at the same time", async () => {
    const h = harness();
    expect(h.autoSync).toHaveBeenCalledTimes(1);
    h.tick();
    h.focus();
    expect(h.autoSync).toHaveBeenCalledTimes(1);
    await h.answer({ synced: [], skipped: null });
    expect(h.onSynced).not.toHaveBeenCalled();
    h.focus();
    expect(h.autoSync).toHaveBeenCalledTimes(2);
    await h.answer({ synced: ["b1"], skipped: null });
    expect(h.onSynced).toHaveBeenCalledTimes(1);
    h.tick();
    expect(h.autoSync).toHaveBeenCalledTimes(3);
    await h.answer({ synced: [], skipped: "busy" });
    expect(h.onSynced).toHaveBeenCalledTimes(1);
    h.stop();
    expect(h.stopped()).toBe(true);
  });

  it("keeps running after a failed call and reports nothing after stop", async () => {
    const h = harness();
    h.stop();
    await h.answer({ synced: ["b1"], skipped: null });
    expect(h.onSynced).not.toHaveBeenCalled();
    const rejecting = vi.fn(() => Promise.reject(new Error("library_unavailable")));
    let tick: () => void = () => undefined;
    const stop = startAutoSync(rejecting, noop, {
      setInterval: (run) => {
        tick = run;
        return 1;
      },
      clearInterval: noop,
      onFocus: () => noop,
    });
    await Promise.resolve();
    await Promise.resolve();
    tick();
    expect(rejecting).toHaveBeenCalledTimes(2);
    stop();
  });
});

describe("security fixes M4.8 (UI)", () => {
  it("has texts for the new codes in every locale, without Git terms", () => {
    for (const l of LOCALES) {
      for (const code of ["member_taken", "member_inactive", "download_too_large"]) {
        const n = stopNotice(l, { code, message: "x" } as CommandError);
        expect(n.lines[0]).not.toBe(t(l, "stop.other"));
      }
      for (const k of ["join.large.text", "join.large.confirm"] as const) {
        expect(t(l, k, { size: "700" })).toContain("700");
      }
    }
  });

  it("reads the size of a large_download error", () => {
    const e = toCommandError({
      code: "large_download",
      message: "m",
      details: { sizeKib: 716800 },
    });
    expect(e.code).toBe("large_download");
    expect(sizeKibOf(e)).toBe(716800);
    expect(sizeKibOf(toCommandError({ code: "large_download", message: "m" }))).toBeNull();
  });

  it("shows the confirmation with the size, and the server and library prominently", () => {
    const render = (run: NonNullable<Parameters<typeof JoinDialog>[0]["initialRun"]>) =>
      renderToStaticMarkup(
        <JoinDialog
          api={pending}
          locale="en"
          text="x"
          onText={noop}
          onJoined={noop}
          onClose={noop}
          initialRun={run}
        />,
      );
    const large = render({
      phase: "large",
      invite: invite(),
      account,
      member: null,
      sizeKib: 716800,
    });
    expect(large).toContain("700 MB");
    const read = render({ phase: "read", invite: invite() });
    expect(read).toContain(HOST);
    expect(read).toContain("Synthetic Band");
    expect(read).toContain(t("en", "join.verify.unchecked"));
  });

  it("shows what the server says and warns about a public library, a stranger and no access", () => {
    const base: JoinPreview = {
      host: HOST,
      ownerLogin: "alex",
      repoName: "synthetic-band",
      private: true,
      inviterLogin: null,
      access: "visible",
      ownerIsKnownLeader: true,
      bandName: "Synthetic Band",
      from: "Alex",
    };
    const render = (preview: PreviewState, locale: "en" | "de" = "en") =>
      renderToStaticMarkup(
        <JoinDialog
          api={pending}
          locale={locale}
          text="x"
          onText={noop}
          onJoined={noop}
          onClose={noop}
          initialRun={{ phase: "read", invite: invite() }}
          initialPreview={preview}
        />,
      );
    const ok = render({ state: "ok", preview: base });
    expect(ok).toContain("alex");
    expect(ok).toContain(t("en", "join.verify.private"));
    expect(ok).not.toContain(t("en", "join.verify.unchecked"));
    expect(previewNotices("en", base)).toEqual([]);
    const bad: JoinPreview = {
      ...base,
      private: false,
      ownerIsKnownLeader: false,
      ownerLogin: "mallory",
      access: "not_visible",
    };
    expect(previewNotices("en", bad).map((n) => n.kind)).toEqual(["warn", "warn", "warn"]);
    expect(render({ state: "ok", preview: bad }, "de")).toContain(t("de", "join.warn.public"));
    expect(previewNotices("en", { ...base, access: "invitation_expired" })[0]?.kind).toBe("warn");
    expect(previewNotices("en", { ...base, access: "invitation_pending" })).toEqual([
      { kind: "info", text: t("en", "join.info.pending") },
    ]);
    expect(render({ state: "failed" })).toContain(t("en", "join.verify.failed"));
  });

  it("Stop asks the app to cancel the running operation", async () => {
    const cancelBandSetup = vi.fn().mockResolvedValue({ status: "stopping" });
    const api = { cancelBandSetup } as unknown as DesktopApi;
    expect(await requestStop(api, "b1")).toBe(true);
    expect(cancelBandSetup).toHaveBeenCalledWith("b1");
    const failing = { cancelBandSetup: vi.fn().mockRejectedValue(new Error("x")) };
    expect(await requestStop(failing as unknown as DesktopApi, "b1")).toBe(false);
  });
});
