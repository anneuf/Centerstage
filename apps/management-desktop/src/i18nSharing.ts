// UI strings of band sharing (M4.5b, ADR-0019): sign-in to a server, "Share this band", "Join a
// band", invites, the sync status (ADR-0019 §4.3) and the Diagnostics. Merged into the tables
// of i18n.ts; every locale is typed against the `en` keys. Musicians never see Git terms here
// (gitTerms.test.ts): "band library", "server", "synchronize", "upload". fr/it/es: drafts –
// native-speaker review required before release (ADR-0016).

/** Error codes of band sharing (`ipc.ts` `ErrorCode`), grouped for their short headline. */
const ERROR_GROUPS = {
  signIn: [
    "invalid_address",
    "not_a_host",
    "unsupported_host",
    "sign_in_required",
    "sign_in_timed_out",
    "sign_in_denied",
    "scope_conflict",
    "client_id_required",
    "invalid_token",
    "browser_failed",
    "not_configured",
    "tls",
    "credential_store",
  ],
  host: [
    "host_refused",
    "not_found_on_host",
    "name_taken",
    "host_error",
    "not_private",
    "no_free_name",
    "unknown_host_user",
    "no_access",
    "access_removed",
    "server_limit",
    "repository_replaced",
  ],
  offline: ["offline"],
  invite: [
    "invalid_invite",
    "invite_too_new",
    "invitation_expired",
    "code_not_found",
    "code_ambiguous",
    "wrong_account",
  ],
  setup: [
    "not_shared",
    "who_are_you",
    "account_mismatch",
    "host_mismatch",
    "setup_conflict",
    "already_linked",
    "band_already_local",
    "interrupted",
    "cancelled",
    "member_taken",
    "member_inactive",
    "large_download",
    "download_too_large",
  ],
  sync: ["read_only", "needs_review", "sync_error"],
  storage: ["local_storage"],
} as const;

type Group = keyof typeof ERROR_GROUPS;
type SharingErrorCode = (typeof ERROR_GROUPS)[Group][number];
type ErrorKeys = Record<`error.${SharingErrorCode}`, string>;

/** `error.<code>` headlines (used by `errorNotice`) from one text per group. */
function errorTexts(group: Record<Group, string>): ErrorKeys {
  const out: Record<string, string> = {};
  for (const g of Object.keys(ERROR_GROUPS) as Group[]) {
    for (const code of ERROR_GROUPS[g]) out[`error.${code}`] = group[g];
  }
  return out as ErrorKeys;
}

const sharingEnBase = {
  // Top bar
  "join.menu": "Join a band…",

  // Sync status (ADR-0019 §4.3)
  "sync.label": "Synchronization of “{band}”",
  "sync.now": "Synchronize now",
  "sync.nowLabel": "Synchronize “{band}” now",
  "sync.notShared": "Only on this computer",
  "sync.notYet": "Not synchronized yet",
  "sync.running": "Synchronizing…",
  "sync.uploading": "Uploading {done} of {total} MB",
  "sync.uploadingFiles": "Uploading files: {done} of {total}",
  "sync.upToDate": "Up to date · last synchronized {time}",
  "sync.upToDateNow": "Up to date",
  "sync.pending": "{n} changes pending",
  "sync.pendingOne": "1 change pending",
  "sync.offline": "Offline – everything is saved on this computer.",
  "sync.offlinePendingOne":
    "Offline – 1 change pending. It is saved on this computer and will be sent later.",
  "welcome.joinHint": "Your band already uses Centerstage? Paste the invitation you received.",
  "sync.offlinePending":
    "Offline – {n} changes pending. They are saved on this computer and will be sent later.",
  "sync.localStorage":
    "The band library on this computer cannot be written (disk full or blocked). Your data is safe; free some space and try again.",
  "sync.attention.sign_in_required": "Sign in again to {host} to synchronize",
  "sync.attention.access_removed": "You no longer have access to the band library",
  "sync.attention.read_only":
    "This band library needs a newer version of Centerstage. You can read it but not change it.",
  "sync.attention.needs_review": "Changes from the band need a review before they are applied",
  "sync.attention.server_limit":
    "The server refused the upload (too large). Your changes are kept.",
  "sync.attention.busy": "Another synchronization is running. Try again in a moment.",
  "sync.attention.tls":
    "The connection to {host} is not secure (its certificate was refused). Nothing was sent.",
  "sync.attention.other":
    "Synchronizing stopped. Your data is safe on this computer; details are in Settings → Diagnostics.",

  // Settings → Accounts
  "accounts.title": "Accounts for sharing",
  "accounts.intro":
    "Bands are shared through an account on a server, for example your band's own server. You sign in in your browser; Centerstage never sees your password.",
  "accounts.loading": "Loading…",
  "accounts.none": "Not signed in on this computer.",
  "accounts.listLabel": "Signed-in accounts",
  "accounts.item": "{login} on {host}",
  "accounts.token": "signed in with an access token",
  "accounts.usedBy": "Used by: {bands}",
  "accounts.unused": "Not used by a band yet",
  "accounts.signIn": "Sign in…",
  "accounts.signOut": "Sign out",
  "accounts.signOutLabel": "Sign out {login} on {host}",
  "accounts.signedOut":
    "Signed out of {host}. Everything stays on this computer; {bands} pause synchronizing until you sign in again.",
  "accounts.signedOutNone": "Signed out of {host}. Everything stays on this computer.",
  "accounts.withdraw": "Withdraw access on {host}…",
  "accounts.withdrawHint":
    "Remove Centerstage on the server's Applications page to withdraw its access completely.",
  "accounts.sessionOnly":
    "This computer has no password store available. You stay signed in only until Centerstage closes.",

  // Sign-in
  "signin.title": "Sign in to a server",
  "signin.server": "Server",
  "signin.own": "Our own server",
  "signin.fixedHost": "Server: {host}",
  "signin.address": "Server address",
  "signin.addressHint": "For example music.example.org",
  "signin.clientId": "Client ID",
  "signin.clientIdHint": "Your server's administrator gives you this once.",
  "signin.adminText": "Text for your server's administrator",
  "signin.adminMessage":
    "Please register an application named Centerstage on our server (Settings → Applications → create an OAuth2 application, not confidential, redirect address {redirect}) and send me its client ID.",
  "signin.copy": "Copy text",
  "signin.start": "Sign in with the browser",
  "signin.waiting":
    "Continue in your browser: sign in there and allow Centerstage access, then come back here.",
  "signin.copyLink": "Copy sign-in link",
  "signin.copyLinkHint":
    "Signed in to the wrong account? Copy the link into another browser or a private window.",
  "signin.linkCopied": "Link copied.",
  "signin.waitingLimit": "Centerstage waits up to 5 minutes.",
  "signin.cancel": "Cancel sign-in",
  "signin.cancelled": "Sign-in cancelled.",
  "signin.done": "Signed in to {host} as {login}.",
  "signin.other": "Other ways to sign in",
  "signin.tokenIntro": "Create an access token on the server and paste it here.",
  "signin.tokenOpen": "Open the access token page",
  "signin.tokenPermissions": "Tick these permissions:",
  "signin.token": "Access token",
  "signin.tokenStart": "Sign in with the token",
  "signin.close": "Close",

  // Share this band
  "share.title": "Share with your band",
  "share.intro":
    "Share this band so that every member has the same songs, sets and shows on their computer.",
  "share.button": "Share this band…",
  "share.shared": "Shared through {host} as {login}.",
  "share.signInAgain": "Sign in again to {host} to synchronize.",
  "share.openWebsite": "Open on the server website",
  "share.interrupted": "Sharing was not finished (last step: {step}).",
  "share.continue": "Continue sharing",
  "share.cancelSetup": "Cancel sharing",
  "share.dialogTitle": "Share “{band}”",
  "share.account": "Share with this account",
  "share.noAccount": "Sign in to the server your band will use.",
  "share.residency":
    "The band's songs and files will be stored on {host}, with whoever runs that server. They are not encrypted there.",
  "share.drafts": "{n} pages are still drafts and stay on this computer until you save them.",
  "share.draftsOne": "1 page is still a draft and stays on this computer until you save it.",
  "share.resumeHint": "If sharing stops, it continues where it stopped the next time.",
  "share.start": "Share now",
  "share.stop": "Stop",
  "share.stopping": "Stopping after the current step…",
  "share.progressLabel": "Progress",
  "share.step.signed_in": "Account checked",
  "share.step.name_chosen": "Name for the band library chosen",
  "share.step.created": "Private band library created",
  "share.step.protected": "Protection against overwriting set up",
  "share.step.member_ready": "You are in the band as its administrator",
  "share.step.uploaded": "Songs and files uploaded",
  "share.step.downloaded": "Band library downloaded",
  "share.step.linked": "Done",
  "share.done": "“{band}” is shared. Invite your band members on the Members page.",
  "share.protectedNo":
    "The server offers no protection against overwriting; Centerstage watches for unexpected changes itself.",
  "share.cancelled": "Sharing was cancelled. The band stays on this computer, unchanged.",
  "share.leftOnHost": "An empty band library was left on {host}; you can delete it on the website.",
  "share.toMembers": "Go to Members",
  "share.close": "Close",

  // Join a band
  "join.title": "Join a band",
  "join.paste": "Invitation",
  "join.pasteHint": "Paste the whole message you received, or just the link.",
  "join.read": "Read invitation",
  "join.code":
    "This is a band's short code ({code}). Centerstage looks for the band among those your account on the server may use.",
  "join.fact.band": "Band",
  "join.fact.from": "Invited by",
  "join.fact.host": "Server",
  "join.fact.login": "For the account",
  "join.fact.issued": "Made on",
  "join.old": "This invitation is {days} days old. If joining does not work, ask for a new one.",
  "join.unknownHost":
    "This invitation leads to {host}, a server Centerstage does not know. Only continue if {from} told you to use this server.",
  "join.unknownHostConfirm": "{from} told me to use {host}",
  "join.linked": "This band is already on this computer.",
  "join.local":
    "This band is already in your library on this computer but not shared. Joining it this way is not possible yet.",
  "join.resume": "Joining this band stopped earlier. It continues where it stopped.",
  "join.account": "Join with this account",
  "join.as": "You join as {login} on {host}.",
  "join.signInFirst": "Sign in to {host} with the account {login}.",
  "join.start": "Join “{band}”",
  "join.continue": "Continue joining “{band}”",
  "join.running": "Joining “{band}”…",
  "join.step.signed_in": "Account checked",
  "join.step.downloaded": "Band library downloaded",
  "join.step.linked": "Done",
  "join.who": "Who are you in “{band}”?",
  "join.whoNew": "I am new in the band",
  "join.whoContinue": "Continue",
  "join.done": "Welcome to “{band}”! The band is now on this computer.",
  "join.open": "Open the band",
  "join.cancelled":
    "Joining was stopped. Start it again with the same invitation; it continues where it stopped.",
  "join.large.title": "Large download",
  "join.large.text":
    "The band library is {size} MB. Downloading it may take a long time and use a lot of space. Continue?",
  "join.large.confirm": "Download {size} MB",
  "join.large.cancel": "Do not download",
  "join.verify.host": "Server address",
  "join.verify.library": "Band library",
  "join.verify.unchecked":
    "Sign in to see who owns this band library. Join only if your band leader sent you this invitation and this server is the one your band uses.",
  "join.verify.checking": "Asking the server about this band library…",
  "join.verify.failed":
    "The server could not be asked, so the owner is not checked. Join only if your band leader sent you this invitation.",
  "join.verify.owner": "Owner",
  "join.verify.visibility": "Visibility",
  "join.verify.private": "Private",
  "join.verify.public": "Public",
  "join.verify.unknown": "Unknown",
  "join.verify.access": "Your access",
  "join.verify.access.visible": "You can see it",
  "join.verify.access.invitation_pending": "Invitation waiting",
  "join.verify.access.invitation_expired": "Invitation expired",
  "join.verify.access.not_visible": "Not visible to you",
  "join.warn.public":
    "This band library is public: anyone can read it. Your band's library should be private. Join only if you are sure.",
  "join.warn.notLeader":
    "{owner} is not a band leader that this computer knows for this band. Join only if your band leader confirms this owner.",
  "join.warn.notVisible":
    "The server does not show you this band library. You may be signed in with the wrong account, the link may be wrong, or you were not invited.",
  "join.warn.expired":
    "Your invitation to this band library has expired. Ask your band leader to invite you again.",
  "join.info.pending":
    "The server holds an invitation for you. Joining accepts it and gives you access to this band library.",
  "sync.stop": "Stop",
  "sync.stopLabel": "Stop synchronizing “{band}”",
  "sync.stopped": "Stopped. Everything is saved; the next synchronization continues.",
  "join.stop": "Stop",
  "join.close": "Close",
  "join.codeAccount": "Look for the band with this account",
  "join.codeSignIn": "Sign in to the server your band uses; then Centerstage looks for the band.",
  "join.codeFind": "Find the band",
  "join.codeFinding": "Looking for the band…",
  "join.stopped":
    "Joining “{band}” was stopped. What was already copied to this computer is kept; joining continues where it stopped.",
  "join.discard": "Discard…",
  "join.discardTitle": "Discard joining “{band}”?",
  "join.discardText":
    "The partial download is removed from this computer only. Nothing changes for the band or on {host}. You can join again later with the invitation.",
  "join.discardTextKept":
    "The band stays on this computer but is no longer kept in sync with the band. You can join again later.",
  "join.discardConfirm": "Discard",
  "join.discardKeep": "Keep",
  "join.discarded": "Joining was discarded on this computer.",
  "join.discardedKept":
    "Joining was discarded. The band stays on this computer and is not synchronized; join again with the invitation to connect it.",
  "share.joinStopped":
    "Joining this band was stopped. Continue with the invitation, or discard it.",
  "share.joinContinue": "Continue joining…",

  // Invite (members screen)
  "invite.newMember": "Invite a member…",
  "invite.titleNew": "Invite a member",
  "invite.title": "Invite “{name}”",
  "invite.button": "Invite…",
  "invite.buttonLabel": "Invite “{name}”…",
  "invite.again": "Send the invite again",
  "invite.againLabel": "Send the invite to “{name}” again",
  "invite.name": "Name in the band",
  "invite.login": "Their user name on {host}",
  "invite.loginHint": "No account yet? They can create a free account on {host} first.",
  "invite.check": "Check",
  "invite.found": "{fullName} ({login}) on {host}. Is that them?",
  "invite.foundNoName": "{login} on {host}. Is that them?",
  "invite.notFound":
    "{host} does not show an account “{login}”. It may be hidden. Only continue if you are sure the user name is right.",
  "invite.yes": "Yes, invite them",
  "invite.anyway": "Invite anyway",
  "invite.change": "Change",
  "invite.busy": "Please wait…",
  "invite.sendThis": "Send this message to {name}, for example in your band chat:",
  "invite.messageLabel": "Invitation message",
  "invite.copyMessage": "Copy message",
  "invite.link": "Link",
  "invite.copyLink": "Copy link",
  "invite.codeLabel": "Short code",
  "invite.copyCode": "Copy code",
  "invite.copied": "Copied.",
  "invite.copyFailed": "Could not copy. Select the text and copy it yourself.",
  "invite.mustAccept": "{login} must accept the invitation on {host} first.",
  "invite.notSynced": "The new member reaches the band with the next synchronization.",
  "invite.message.hello": "Hi {name},",
  "invite.message.how":
    "join “{band}” in Centerstage: open Centerstage, choose “Join a band…” and paste this whole message.",
  "invite.message.code": "Code: {code}",
  "invite.close": "Close",
  "members.hostAccount": "Account: {login} on {host}",
  "members.notInvited": "Not invited yet: no account on {host}",

  // Stop messages of the share, join and sign-in steps (no technical details)
  "stop.not_private":
    "The server created a public band library, so nothing was uploaded. Ask the server's administrator to allow private libraries.",
  "stop.no_free_name":
    "No free name for the band library was found on {host}. Rename the band or ask the server's administrator.",
  "stop.name_taken": "This name is already taken on {host}.",
  "stop.offline":
    "No connection to {host}. Nothing is lost: try again when you are online – it continues where it stopped.",
  "stop.sign_in_required": "Sign in again to {host} to continue.",
  "stop.account_mismatch":
    "This was started with another account. Sign in with that account, or cancel and start again.",
  "stop.host_mismatch": "This needs an account on another server.",
  "stop.server_limit":
    "The server refused the upload because it is too large. Your data is kept; ask the server's administrator to raise the limit.",
  "stop.local_storage":
    "Centerstage cannot write on this computer (disk full or a file is blocked). Free some space and try again.",
  "stop.access_removed": "You no longer have access to this band library.",
  "stop.no_access":
    "This account has no access to the band library. Check that you signed in with the invited account, or ask for a new invitation.",
  "stop.repository_replaced":
    "The band library on {host} was replaced by another one. Nothing was uploaded; ask your band leader.",
  "stop.already_linked": "This band is already on this computer.",
  "stop.band_already_local":
    "This band is already in your library on this computer but not shared. Joining it this way is not possible yet.",
  "stop.read_only": "This band library needs a newer version of Centerstage.",
  "stop.needs_review": "Changes from the band need a review first.",
  "stop.busy": "Something else is being synchronized. Please wait a moment and try again.",
  "stop.tls":
    "The connection to {host} is not secure (its certificate was refused). Nothing was sent.",
  "stop.not_a_host": "This is not a server Centerstage can use. Check the address.",
  "stop.unsupported_host":
    "This server does not offer the sign-in Centerstage needs. Ask its administrator.",
  "stop.invalid_address":
    "Enter the server address, for example music.example.org (secure connections only).",
  "stop.client_id_required": "Enter the client ID from your server's administrator.",
  "stop.invalid_token": "This does not look like an access token. Copy it again from the server.",
  "stop.sign_in_timed_out": "The browser did not come back within 5 minutes. Try again.",
  "stop.sign_in_denied": "Access was not allowed in the browser.",
  "stop.scope_conflict":
    "The server has an older permission for Centerstage. Remove Centerstage on the server's Applications page, then sign in again.",
  "stop.credential_store":
    "The password store of this computer could not be used. Try again, or restart the computer.",
  "stop.browser_failed": "The browser could not be opened.",
  "stop.invalid_invite":
    "This is not a valid invitation. Copy the whole message again, or ask for a new invitation.",
  "stop.invite_too_new": "This invitation needs a newer version of Centerstage.",
  "stop.code_not_found":
    "No band with this code was found for your account. Check that you are signed in with the invited account, or ask for the whole invitation message.",
  "stop.code_ambiguous":
    "Several bands have this code. Ask for the whole invitation message with the link.",
  "stop.unknown_host_user": "{host} has no account with this user name.",
  "stop.host_refused": "The server refused this. Check that your account may do it.",
  "stop.not_found_on_host": "The server does not know this. Check the spelling.",
  "stop.setup_conflict": "Something else is being set up for this band. Finish or cancel it first.",
  "stop.member_taken":
    "This member is already linked to another account on this server. Ask your band leader for your own invitation.",
  "stop.member_inactive":
    "This member has left the band. Ask your band leader if this is a mistake.",
  "stop.download_too_large":
    "Stopped: the band library is much larger than expected. Nothing was changed on this computer beyond what was already copied.",
  "stop.other":
    "This did not work. Your data is safe on this computer; details are in Settings → Diagnostics.",
  "stop.wrong_account": "This invitation is for {login}, you are signed in as {actual}.",
  "stop.wrong_account.hint": "Sign in with the invited account.",

  // Settings → Diagnostics
  "diag.title": "Diagnostics",
  "diag.intro":
    "Technical details for help with problems. No passwords or access tokens are shown.",
  "diag.version": "App version",
  "diag.formats": "Data formats",
  "diag.store": "Password store",
  "diag.store.os": "Operating system",
  "diag.store.session_only": "Not available – signed in for this session only",
  "diag.store.test": "Test server",
  "diag.accounts": "Accounts",
  "diag.accountItem": "{login} on {host} ({kind})",
  "diag.kind.oauth": "browser sign-in",
  "diag.kind.pat": "access token",
  "diag.serverVersion": "server version {version}",
  "diag.bands": "Bands",
  "diag.col.band": "Band",
  "diag.col.host": "Server",
  "diag.col.library": "Band library",
  "diag.col.lastSync": "Last synchronized",
  "diag.col.lastAttempt": "Last attempt",
  "diag.col.problem": "Last problem",
  "diag.col.pending": "Pending changes",
  "diag.col.setup": "Setup step",
  "diag.none": "–",
  "diag.refresh": "Refresh",
  "diag.failures": "{n} times in a row",
  "remove.button": "Remove…",
  "remove.buttonLabel": "Remove “{name}” from the band…",
  "remove.title": "Remove “{name}” from the band?",
  "remove.text": "{login} loses access to the band's songs on {host}.",
  "remove.keep":
    "“{name}” stays in the list as having left the band; their own versions are kept. Nothing is deleted.",
  "remove.confirm": "Remove from the band",
  "remove.cancel": "Cancel",
  "remove.done": "“{name}” no longer has access to the band.",
  "remove.notSynced": "The change reaches the band with the next synchronization.",
};

type SharingKey = keyof typeof sharingEnBase;

export const sharingEn = {
  ...sharingEnBase,
  ...errorTexts({
    signIn: "Signing in did not work.",
    host: "The server refused this.",
    offline: "No connection to the server.",
    invite: "This invitation cannot be used.",
    setup: "Sharing or joining cannot continue.",
    sync: "Synchronizing stopped.",
    storage: "Centerstage cannot write on this computer.",
  }),
};

export const sharingDe: Record<SharingKey | keyof ErrorKeys, string> = {
  ...errorTexts({
    signIn: "Die Anmeldung hat nicht geklappt.",
    host: "Der Server hat das abgelehnt.",
    offline: "Keine Verbindung zum Server.",
    invite: "Diese Einladung kann nicht verwendet werden.",
    setup: "Teilen oder Beitreten kann nicht weitergehen.",
    sync: "Die Synchronisierung wurde angehalten.",
    storage: "Centerstage kann auf diesem Computer nicht schreiben.",
  }),
  "join.menu": "Einer Band beitreten…",

  "sync.label": "Synchronisierung von „{band}“",
  "sync.now": "Jetzt synchronisieren",
  "sync.nowLabel": "„{band}“ jetzt synchronisieren",
  "sync.notShared": "Nur auf diesem Computer",
  "sync.notYet": "Noch nicht synchronisiert",
  "sync.running": "Wird synchronisiert…",
  "sync.uploading": "{done} von {total} MB hochgeladen",
  "sync.uploadingFiles": "Dateien werden hochgeladen: {done} von {total}",
  "sync.upToDate": "Aktuell · zuletzt synchronisiert {time}",
  "sync.upToDateNow": "Aktuell",
  "sync.pending": "{n} Änderungen ausstehend",
  "sync.pendingOne": "1 Änderung ausstehend",
  "sync.offline": "Offline – alles ist auf diesem Computer gespeichert.",
  "sync.offlinePendingOne":
    "Offline – 1 Änderung ausstehend. Sie ist auf diesem Computer gespeichert und wird später gesendet.",
  "welcome.joinHint":
    "Deine Band nutzt Centerstage schon? Füge die Einladung ein, die du bekommen hast.",
  "sync.offlinePending":
    "Offline – {n} Änderungen ausstehend. Sie sind auf diesem Computer gespeichert und werden später gesendet.",
  "sync.localStorage":
    "Die Bandbibliothek auf diesem Computer kann nicht geschrieben werden (Speicher voll oder blockiert). Deine Daten sind sicher; schaffe Platz und versuche es erneut.",
  "sync.attention.sign_in_required": "Melde dich erneut bei {host} an, um zu synchronisieren",
  "sync.attention.access_removed": "Du hast keinen Zugriff mehr auf die Bandbibliothek",
  "sync.attention.read_only":
    "Diese Bandbibliothek braucht eine neuere Version von Centerstage. Du kannst sie lesen, aber nicht ändern.",
  "sync.attention.needs_review":
    "Änderungen aus der Band müssen geprüft werden, bevor sie übernommen werden",
  "sync.attention.server_limit":
    "Der Server hat das Hochladen abgelehnt (zu groß). Deine Änderungen bleiben erhalten.",
  "sync.attention.busy": "Eine andere Synchronisierung läuft. Versuche es gleich noch einmal.",
  "sync.attention.tls":
    "Die Verbindung zu {host} ist nicht sicher (Zertifikat abgelehnt). Es wurde nichts gesendet.",
  "sync.attention.other":
    "Die Synchronisierung wurde angehalten. Deine Daten sind auf diesem Computer sicher; Details unter Einstellungen → Diagnose.",

  "accounts.title": "Konten zum Teilen",
  "accounts.intro":
    "Bands werden über ein Konto auf einem Server geteilt, zum Beispiel dem eigenen Server deiner Band. Die Anmeldung erfolgt im Browser; Centerstage sieht dein Passwort nie.",
  "accounts.loading": "Wird geladen…",
  "accounts.none": "Auf diesem Computer nicht angemeldet.",
  "accounts.listLabel": "Angemeldete Konten",
  "accounts.item": "{login} auf {host}",
  "accounts.token": "mit einem Zugriffstoken angemeldet",
  "accounts.usedBy": "Verwendet von: {bands}",
  "accounts.unused": "Noch von keiner Band verwendet",
  "accounts.signIn": "Anmelden…",
  "accounts.signOut": "Abmelden",
  "accounts.signOutLabel": "{login} auf {host} abmelden",
  "accounts.signedOut":
    "Von {host} abgemeldet. Alles bleibt auf diesem Computer; {bands} synchronisieren erst wieder nach der nächsten Anmeldung.",
  "accounts.signedOutNone": "Von {host} abgemeldet. Alles bleibt auf diesem Computer.",
  "accounts.withdraw": "Zugriff auf {host} entziehen…",
  "accounts.withdrawHint":
    "Entferne Centerstage auf der Seite „Anwendungen“ des Servers, um den Zugriff ganz zu entziehen.",
  "accounts.sessionOnly":
    "Auf diesem Computer ist kein Passwortspeicher verfügbar. Du bleibst nur angemeldet, bis Centerstage geschlossen wird.",

  "signin.title": "Bei einem Server anmelden",
  "signin.server": "Server",
  "signin.own": "Unser eigener Server",
  "signin.fixedHost": "Server: {host}",
  "signin.address": "Serveradresse",
  "signin.addressHint": "Zum Beispiel music.example.org",
  "signin.clientId": "Client-ID",
  "signin.clientIdHint": "Die bekommst du einmalig vom Administrator deines Servers.",
  "signin.adminText": "Text für den Administrator deines Servers",
  "signin.adminMessage":
    "Bitte registriere auf unserem Server eine Anwendung namens Centerstage (Einstellungen → Anwendungen → OAuth2-Anwendung anlegen, nicht vertraulich, Weiterleitungsadresse {redirect}) und schicke mir ihre Client-ID.",
  "signin.copy": "Text kopieren",
  "signin.start": "Im Browser anmelden",
  "signin.waiting":
    "Weiter im Browser: Melde dich dort an und erlaube Centerstage den Zugriff, dann komm hierher zurück.",
  "signin.copyLink": "Anmeldelink kopieren",
  "signin.copyLinkHint":
    "Beim falschen Konto angemeldet? Kopieren Sie den Link in einen anderen Browser oder ein privates Fenster.",
  "signin.linkCopied": "Link kopiert.",
  "signin.waitingLimit": "Centerstage wartet bis zu 5 Minuten.",
  "signin.cancel": "Anmeldung abbrechen",
  "signin.cancelled": "Anmeldung abgebrochen.",
  "signin.done": "Bei {host} als {login} angemeldet.",
  "signin.other": "Andere Anmeldewege",
  "signin.tokenIntro": "Erstelle auf dem Server ein Zugriffstoken und füge es hier ein.",
  "signin.tokenOpen": "Seite für Zugriffstokens öffnen",
  "signin.tokenPermissions": "Diese Berechtigungen ankreuzen:",
  "signin.token": "Zugriffstoken",
  "signin.tokenStart": "Mit dem Token anmelden",
  "signin.close": "Schließen",

  "share.title": "Mit deiner Band teilen",
  "share.intro":
    "Teile diese Band, damit jedes Mitglied dieselben Songs, Sets und Shows auf seinem Computer hat.",
  "share.button": "Diese Band teilen…",
  "share.shared": "Geteilt über {host} als {login}.",
  "share.signInAgain": "Melde dich erneut bei {host} an, um zu synchronisieren.",
  "share.openWebsite": "Auf der Website des Servers öffnen",
  "share.interrupted": "Das Teilen wurde nicht abgeschlossen (letzter Schritt: {step}).",
  "share.continue": "Teilen fortsetzen",
  "share.cancelSetup": "Teilen abbrechen",
  "share.dialogTitle": "„{band}“ teilen",
  "share.account": "Mit diesem Konto teilen",
  "share.noAccount": "Melde dich bei dem Server an, den deine Band verwenden wird.",
  "share.residency":
    "Die Songs und Dateien der Band werden auf {host} gespeichert, bei dem, der diesen Server betreibt. Sie sind dort nicht verschlüsselt.",
  "share.drafts":
    "{n} Seiten sind noch Entwürfe und bleiben auf diesem Computer, bis du sie speicherst.",
  "share.draftsOne":
    "1 Seite ist noch ein Entwurf und bleibt auf diesem Computer, bis du sie speicherst.",
  "share.resumeHint": "Wenn das Teilen stoppt, geht es beim nächsten Mal dort weiter.",
  "share.start": "Jetzt teilen",
  "share.stop": "Anhalten",
  "share.stopping": "Wird nach dem aktuellen Schritt angehalten…",
  "share.progressLabel": "Fortschritt",
  "share.step.signed_in": "Konto geprüft",
  "share.step.name_chosen": "Name für die Bandbibliothek gewählt",
  "share.step.created": "Private Bandbibliothek angelegt",
  "share.step.protected": "Schutz vor Überschreiben eingerichtet",
  "share.step.member_ready": "Du bist als Administrator in der Band",
  "share.step.uploaded": "Songs und Dateien hochgeladen",
  "share.step.downloaded": "Bandbibliothek heruntergeladen",
  "share.step.linked": "Fertig",
  "share.done": "„{band}“ ist geteilt. Lade deine Bandmitglieder auf der Seite Mitglieder ein.",
  "share.protectedNo":
    "Der Server bietet keinen Schutz vor Überschreiben; Centerstage achtet selbst auf unerwartete Änderungen.",
  "share.cancelled":
    "Das Teilen wurde abgebrochen. Die Band bleibt unverändert auf diesem Computer.",
  "share.leftOnHost":
    "Auf {host} ist eine leere Bandbibliothek geblieben; du kannst sie auf der Website löschen.",
  "share.toMembers": "Zu den Mitgliedern",
  "share.close": "Schließen",

  "join.title": "Einer Band beitreten",
  "join.paste": "Einladung",
  "join.pasteHint": "Füge die ganze Nachricht ein, die du bekommen hast, oder nur den Link.",
  "join.read": "Einladung lesen",
  "join.code":
    "Das ist der Kurzcode einer Band ({code}). Centerstage sucht die Band unter denen, die dein Konto auf dem Server verwenden darf.",
  "join.fact.band": "Band",
  "join.fact.from": "Eingeladen von",
  "join.fact.host": "Server",
  "join.fact.login": "Für das Konto",
  "join.fact.issued": "Erstellt am",
  "join.old":
    "Diese Einladung ist {days} Tage alt. Wenn das Beitreten nicht klappt, bitte um eine neue.",
  "join.unknownHost":
    "Diese Einladung führt zu {host}, einem Server, den Centerstage nicht kennt. Mach nur weiter, wenn {from} dir gesagt hat, diesen Server zu verwenden.",
  "join.unknownHostConfirm": "{from} hat mir gesagt, {host} zu verwenden",
  "join.linked": "Diese Band ist schon auf diesem Computer.",
  "join.local":
    "Diese Band ist schon in deiner Bibliothek auf diesem Computer, aber nicht geteilt. So beizutreten ist noch nicht möglich.",
  "join.resume": "Das Beitreten zu dieser Band wurde vorher angehalten. Es geht dort weiter.",
  "join.account": "Mit diesem Konto beitreten",
  "join.as": "Du trittst als {login} auf {host} bei.",
  "join.signInFirst": "Melde dich bei {host} mit dem Konto {login} an.",
  "join.start": "„{band}“ beitreten",
  "join.continue": "Beitreten zu „{band}“ fortsetzen",
  "join.running": "Beitreten zu „{band}“…",
  "join.step.signed_in": "Konto geprüft",
  "join.step.downloaded": "Bandbibliothek heruntergeladen",
  "join.step.linked": "Fertig",
  "join.who": "Wer bist du in „{band}“?",
  "join.whoNew": "Ich bin neu in der Band",
  "join.whoContinue": "Weiter",
  "join.done": "Willkommen bei „{band}“! Die Band ist jetzt auf diesem Computer.",
  "join.open": "Band öffnen",
  "join.cancelled":
    "Das Beitreten wurde angehalten. Starte es mit derselben Einladung erneut; es geht dort weiter, wo es aufgehört hat.",
  "join.large.title": "Großer Download",
  "join.large.text":
    "Die Bandbibliothek ist {size} MB groß. Das Herunterladen kann lange dauern und viel Platz belegen. Fortfahren?",
  "join.large.confirm": "{size} MB herunterladen",
  "join.large.cancel": "Nicht herunterladen",
  "join.verify.host": "Serveradresse",
  "join.verify.library": "Bandbibliothek",
  "join.verify.unchecked":
    "Melde dich an, um zu sehen, wem diese Bandbibliothek gehört. Tritt nur bei, wenn dein Bandleiter dir diese Einladung geschickt hat und dies der Server deiner Band ist.",
  "join.verify.checking": "Der Server wird zu dieser Bandbibliothek befragt…",
  "join.verify.failed":
    "Der Server konnte nicht befragt werden, der Besitzer ist daher nicht geprüft. Tritt nur bei, wenn dein Bandleiter dir diese Einladung geschickt hat.",
  "join.verify.owner": "Besitzer",
  "join.verify.visibility": "Sichtbarkeit",
  "join.verify.private": "Privat",
  "join.verify.public": "Öffentlich",
  "join.verify.unknown": "Unbekannt",
  "join.verify.access": "Dein Zugriff",
  "join.verify.access.visible": "Du kannst sie sehen",
  "join.verify.access.invitation_pending": "Einladung wartet",
  "join.verify.access.invitation_expired": "Einladung abgelaufen",
  "join.verify.access.not_visible": "Für dich nicht sichtbar",
  "join.warn.public":
    "Diese Bandbibliothek ist öffentlich: Jeder kann sie lesen. Die Bibliothek deiner Band sollte privat sein. Tritt nur bei, wenn du dir sicher bist.",
  "join.warn.notLeader":
    "{owner} ist kein Bandleiter, den dieser Computer für diese Band kennt. Tritt nur bei, wenn dein Bandleiter diesen Besitzer bestätigt.",
  "join.warn.notVisible":
    "Der Server zeigt dir diese Bandbibliothek nicht. Vielleicht bist du mit dem falschen Konto angemeldet, der Link ist falsch oder du wurdest nicht eingeladen.",
  "join.warn.expired":
    "Deine Einladung zu dieser Bandbibliothek ist abgelaufen. Bitte deinen Bandleiter, dich erneut einzuladen.",
  "join.info.pending":
    "Der Server hat eine Einladung für dich. Mit dem Beitritt nimmst du sie an und erhältst Zugriff auf diese Bandbibliothek.",
  "sync.stop": "Stopp",
  "sync.stopLabel": "Synchronisierung von „{band}“ stoppen",
  "sync.stopped": "Gestoppt. Alles ist gespeichert; die nächste Synchronisierung macht weiter.",
  "join.stop": "Anhalten",
  "join.close": "Schließen",
  "join.codeAccount": "Mit diesem Konto nach der Band suchen",
  "join.codeSignIn": "Melde dich auf dem Server deiner Band an; dann sucht Centerstage die Band.",
  "join.codeFind": "Band suchen",
  "join.codeFinding": "Band wird gesucht…",
  "join.stopped":
    "Das Beitreten zu „{band}“ wurde angehalten. Was schon auf diesen Computer kopiert wurde, bleibt erhalten; das Beitreten geht dort weiter, wo es aufgehört hat.",
  "join.discard": "Verwerfen…",
  "join.discardTitle": "Beitreten zu „{band}“ verwerfen?",
  "join.discardText":
    "Der begonnene Download wird nur von diesem Computer entfernt. Für die Band und auf {host} ändert sich nichts. Du kannst später mit der Einladung erneut beitreten.",
  "join.discardTextKept":
    "Die Band bleibt auf diesem Computer, wird aber nicht mehr mit der Band synchron gehalten. Du kannst später erneut beitreten.",
  "join.discardConfirm": "Verwerfen",
  "join.discardKeep": "Behalten",
  "join.discarded": "Das Beitreten wurde auf diesem Computer verworfen.",
  "join.discardedKept":
    "Das Beitreten wurde verworfen. Die Band bleibt auf diesem Computer und wird nicht synchronisiert; tritt mit der Einladung erneut bei, um sie zu verbinden.",
  "share.joinStopped":
    "Das Beitreten zu dieser Band wurde angehalten. Mach mit der Einladung weiter oder verwirf es.",
  "share.joinContinue": "Beitreten fortsetzen…",

  "invite.newMember": "Mitglied einladen…",
  "invite.titleNew": "Mitglied einladen",
  "invite.title": "„{name}“ einladen",
  "invite.button": "Einladen…",
  "invite.buttonLabel": "„{name}“ einladen…",
  "invite.again": "Einladung erneut senden",
  "invite.againLabel": "Einladung an „{name}“ erneut senden",
  "invite.name": "Name in der Band",
  "invite.login": "Benutzername auf {host}",
  "invite.loginHint": "Noch kein Konto? Man kann vorher ein kostenloses Konto auf {host} anlegen.",
  "invite.check": "Prüfen",
  "invite.found": "{fullName} ({login}) auf {host}. Ist das die richtige Person?",
  "invite.foundNoName": "{login} auf {host}. Ist das die richtige Person?",
  "invite.notFound":
    "{host} zeigt kein Konto „{login}“. Es kann verborgen sein. Mach nur weiter, wenn der Benutzername sicher stimmt.",
  "invite.yes": "Ja, einladen",
  "invite.anyway": "Trotzdem einladen",
  "invite.change": "Ändern",
  "invite.busy": "Bitte warten…",
  "invite.sendThis": "Schicke diese Nachricht an {name}, zum Beispiel im Band-Chat:",
  "invite.messageLabel": "Einladungsnachricht",
  "invite.copyMessage": "Nachricht kopieren",
  "invite.link": "Link",
  "invite.copyLink": "Link kopieren",
  "invite.codeLabel": "Kurzcode",
  "invite.copyCode": "Code kopieren",
  "invite.copied": "Kopiert.",
  "invite.copyFailed": "Kopieren nicht möglich. Markiere den Text und kopiere ihn selbst.",
  "invite.mustAccept": "{login} muss die Einladung zuerst auf {host} annehmen.",
  "invite.notSynced": "Das neue Mitglied erreicht die Band mit der nächsten Synchronisierung.",
  "invite.message.hello": "Hallo {name},",
  "invite.message.how":
    "tritt „{band}“ in Centerstage bei: Öffne Centerstage, wähle „Einer Band beitreten…“ und füge diese ganze Nachricht ein.",
  "invite.message.code": "Code: {code}",
  "invite.close": "Schließen",
  "members.hostAccount": "Konto: {login} auf {host}",
  "members.notInvited": "Noch nicht eingeladen: kein Konto auf {host}",

  "stop.not_private":
    "Der Server hat eine öffentliche Bandbibliothek angelegt, deshalb wurde nichts hochgeladen. Bitte den Administrator des Servers, private Bibliotheken zu erlauben.",
  "stop.no_free_name":
    "Auf {host} wurde kein freier Name für die Bandbibliothek gefunden. Benenne die Band um oder frage den Administrator des Servers.",
  "stop.name_taken": "Dieser Name ist auf {host} schon vergeben.",
  "stop.offline":
    "Keine Verbindung zu {host}. Nichts geht verloren: Versuche es wieder, wenn du online bist – es geht dort weiter, wo es stoppte.",
  "stop.sign_in_required": "Melde dich erneut bei {host} an, um weiterzumachen.",
  "stop.account_mismatch":
    "Das wurde mit einem anderen Konto begonnen. Melde dich mit diesem Konto an oder brich ab und beginne neu.",
  "stop.host_mismatch": "Dafür braucht es ein Konto auf einem anderen Server.",
  "stop.server_limit":
    "Der Server hat das Hochladen abgelehnt, weil es zu groß ist. Deine Daten bleiben erhalten; bitte den Administrator, die Grenze zu erhöhen.",
  "stop.local_storage":
    "Centerstage kann auf diesem Computer nicht schreiben (Speicher voll oder eine Datei ist blockiert). Schaffe Platz und versuche es erneut.",
  "stop.access_removed": "Du hast keinen Zugriff mehr auf diese Bandbibliothek.",
  "stop.no_access":
    "Dieses Konto hat keinen Zugriff auf die Bandbibliothek. Prüfe, ob du mit dem eingeladenen Konto angemeldet bist, oder bitte um eine neue Einladung.",
  "stop.repository_replaced":
    "Die Bandbibliothek auf {host} wurde durch eine andere ersetzt. Es wurde nichts hochgeladen; frage deine Bandleitung.",
  "stop.already_linked": "Diese Band ist schon auf diesem Computer.",
  "stop.band_already_local":
    "Diese Band ist schon in deiner Bibliothek auf diesem Computer, aber nicht geteilt. So beizutreten ist noch nicht möglich.",
  "stop.read_only": "Diese Bandbibliothek braucht eine neuere Version von Centerstage.",
  "stop.needs_review": "Änderungen aus der Band müssen zuerst geprüft werden.",
  "stop.busy": "Gerade wird etwas anderes synchronisiert. Warte kurz und versuche es erneut.",
  "stop.tls":
    "Die Verbindung zu {host} ist nicht sicher (das Zertifikat wurde abgelehnt). Es wurde nichts gesendet.",
  "stop.not_a_host": "Das ist kein Server, den Centerstage verwenden kann. Prüfe die Adresse.",
  "stop.unsupported_host":
    "Dieser Server bietet die Anmeldung nicht, die Centerstage braucht. Frage seinen Administrator.",
  "stop.invalid_address":
    "Gib die Serveradresse ein, zum Beispiel music.example.org (nur sichere Verbindungen).",
  "stop.client_id_required": "Gib die Client-ID vom Administrator deines Servers ein.",
  "stop.invalid_token":
    "Das sieht nicht wie ein Zugriffstoken aus. Kopiere es noch einmal vom Server.",
  "stop.sign_in_timed_out":
    "Der Browser ist nicht innerhalb von 5 Minuten zurückgekommen. Versuche es erneut.",
  "stop.sign_in_denied": "Der Zugriff wurde im Browser nicht erlaubt.",
  "stop.scope_conflict":
    "Der Server hat eine ältere Berechtigung für Centerstage. Entferne Centerstage auf der Seite „Anwendungen“ des Servers und melde dich dann erneut an.",
  "stop.credential_store":
    "Der Passwortspeicher dieses Computers konnte nicht verwendet werden. Versuche es erneut oder starte den Computer neu.",
  "stop.browser_failed": "Der Browser konnte nicht geöffnet werden.",
  "stop.invalid_invite":
    "Das ist keine gültige Einladung. Kopiere die ganze Nachricht noch einmal oder bitte um eine neue Einladung.",
  "stop.invite_too_new": "Diese Einladung braucht eine neuere Version von Centerstage.",
  "stop.code_not_found":
    "Für dein Konto wurde keine Band mit diesem Code gefunden. Prüfe, ob du mit dem eingeladenen Konto angemeldet bist, oder bitte um die ganze Einladungsnachricht.",
  "stop.code_ambiguous":
    "Mehrere Bands haben diesen Code. Bitte um die ganze Einladungsnachricht mit dem Link.",
  "stop.unknown_host_user": "{host} hat kein Konto mit diesem Benutzernamen.",
  "stop.host_refused": "Der Server hat das abgelehnt. Prüfe, ob dein Konto das darf.",
  "stop.not_found_on_host": "Der Server kennt das nicht. Prüfe die Schreibweise.",
  "stop.setup_conflict":
    "Für diese Band wird gerade etwas anderes eingerichtet. Schließe das zuerst ab oder brich es ab.",
  "stop.member_taken":
    "Dieses Mitglied ist auf diesem Server bereits mit einem anderen Konto verbunden. Bitte den Bandleiter um eine eigene Einladung.",
  "stop.member_inactive":
    "Dieses Mitglied hat die Band verlassen. Frag den Bandleiter, falls das ein Irrtum ist.",
  "stop.download_too_large":
    "Angehalten: Die Bandbibliothek ist viel größer als erwartet. Auf diesem Computer wurde nichts über das bereits Kopierte hinaus verändert.",
  "stop.other":
    "Das hat nicht geklappt. Deine Daten sind auf diesem Computer sicher; Details unter Einstellungen → Diagnose.",
  "stop.wrong_account": "Diese Einladung ist für {login}, du bist als {actual} angemeldet.",
  "stop.wrong_account.hint": "Melde dich mit dem eingeladenen Konto an.",

  "diag.title": "Diagnose",
  "diag.intro":
    "Technische Angaben für Hilfe bei Problemen. Passwörter und Zugriffstokens werden nicht angezeigt.",
  "diag.version": "App-Version",
  "diag.formats": "Datenformate",
  "diag.store": "Passwortspeicher",
  "diag.store.os": "Betriebssystem",
  "diag.store.session_only": "Nicht verfügbar – nur für diese Sitzung angemeldet",
  "diag.store.test": "Testserver",
  "diag.accounts": "Konten",
  "diag.accountItem": "{login} auf {host} ({kind})",
  "diag.kind.oauth": "Anmeldung im Browser",
  "diag.kind.pat": "Zugriffstoken",
  "diag.serverVersion": "Serverversion {version}",
  "diag.bands": "Bands",
  "diag.col.band": "Band",
  "diag.col.host": "Server",
  "diag.col.library": "Bandbibliothek",
  "diag.col.lastSync": "Zuletzt synchronisiert",
  "diag.col.lastAttempt": "Letzter Versuch",
  "diag.col.problem": "Letztes Problem",
  "diag.col.pending": "Ausstehende Änderungen",
  "diag.col.setup": "Einrichtungsschritt",
  "diag.none": "–",
  "diag.refresh": "Aktualisieren",
  "diag.failures": "{n}-mal nacheinander",
  "remove.button": "Entfernen…",
  "remove.buttonLabel": "„{name}“ aus der Band entfernen…",
  "remove.title": "„{name}“ aus der Band entfernen?",
  "remove.text": "{login} verliert den Zugriff auf die Songs der Band auf {host}.",
  "remove.keep":
    "„{name}“ bleibt in der Liste als „hat die Band verlassen“; eigene Fassungen bleiben erhalten. Nichts wird gelöscht.",
  "remove.confirm": "Aus der Band entfernen",
  "remove.cancel": "Abbrechen",
  "remove.done": "„{name}“ hat keinen Zugriff mehr auf die Band.",
  "remove.notSynced": "Die Änderung erreicht die Band mit der nächsten Synchronisierung.",
};

export const sharingFr: Record<SharingKey | keyof ErrorKeys, string> = {
  ...errorTexts({
    signIn: "La connexion n’a pas abouti.",
    host: "Le serveur a refusé.",
    offline: "Pas de connexion au serveur.",
    invite: "Cette invitation ne peut pas être utilisée.",
    setup: "Le partage ou l’adhésion ne peut pas continuer.",
    sync: "La synchronisation s’est arrêtée.",
    storage: "Centerstage ne peut pas écrire sur cet ordinateur.",
  }),
  "join.menu": "Rejoindre un groupe…",

  "sync.label": "Synchronisation de « {band} »",
  "sync.now": "Synchroniser maintenant",
  "sync.nowLabel": "Synchroniser « {band} » maintenant",
  "sync.notShared": "Uniquement sur cet ordinateur",
  "sync.notYet": "Pas encore synchronisé",
  "sync.running": "Synchronisation…",
  "sync.uploading": "Envoi de {done} sur {total} Mo",
  "sync.uploadingFiles": "Envoi des fichiers : {done} sur {total}",
  "sync.upToDate": "À jour · dernière synchronisation {time}",
  "sync.upToDateNow": "À jour",
  "sync.pending": "{n} modifications en attente",
  "sync.pendingOne": "1 modification en attente",
  "sync.offline": "Hors ligne – tout est enregistré sur cet ordinateur.",
  "sync.offlinePendingOne":
    "Hors ligne – 1 modification en attente. Elle est enregistrée sur cet ordinateur et sera envoyée plus tard.",
  "welcome.joinHint":
    "Votre groupe utilise déjà Centerstage ? Collez l’invitation que vous avez reçue.",
  "sync.offlinePending":
    "Hors ligne – {n} modifications en attente. Elles sont enregistrées sur cet ordinateur et seront envoyées plus tard.",
  "sync.localStorage":
    "La bibliothèque du groupe ne peut pas être écrite sur cet ordinateur (disque plein ou bloqué). Vos données sont en sécurité ; libérez de la place et réessayez.",
  "sync.attention.sign_in_required": "Reconnectez-vous à {host} pour synchroniser",
  "sync.attention.access_removed": "Vous n’avez plus accès à la bibliothèque du groupe",
  "sync.attention.read_only":
    "Cette bibliothèque du groupe nécessite une version plus récente de Centerstage. Vous pouvez la lire mais pas la modifier.",
  "sync.attention.needs_review":
    "Des modifications du groupe doivent être vérifiées avant d’être appliquées",
  "sync.attention.server_limit":
    "Le serveur a refusé l’envoi (trop volumineux). Vos modifications sont conservées.",
  "sync.attention.busy": "Une autre synchronisation est en cours. Réessayez dans un instant.",
  "sync.attention.tls":
    "La connexion à {host} n’est pas sûre (certificat refusé). Rien n’a été envoyé.",
  "sync.attention.other":
    "La synchronisation s’est arrêtée. Vos données sont en sécurité sur cet ordinateur ; détails dans Réglages → Diagnostic.",

  "accounts.title": "Comptes pour le partage",
  "accounts.intro":
    "Les groupes sont partagés via un compte sur un serveur, par exemple le serveur de votre groupe. La connexion se fait dans votre navigateur ; Centerstage ne voit jamais votre mot de passe.",
  "accounts.loading": "Chargement…",
  "accounts.none": "Non connecté sur cet ordinateur.",
  "accounts.listLabel": "Comptes connectés",
  "accounts.item": "{login} sur {host}",
  "accounts.token": "connecté avec un jeton d’accès",
  "accounts.usedBy": "Utilisé par : {bands}",
  "accounts.unused": "Pas encore utilisé par un groupe",
  "accounts.signIn": "Se connecter…",
  "accounts.signOut": "Se déconnecter",
  "accounts.signOutLabel": "Déconnecter {login} sur {host}",
  "accounts.signedOut":
    "Déconnecté de {host}. Tout reste sur cet ordinateur ; {bands} ne se synchronisent plus jusqu’à la prochaine connexion.",
  "accounts.signedOutNone": "Déconnecté de {host}. Tout reste sur cet ordinateur.",
  "accounts.withdraw": "Retirer l’accès sur {host}…",
  "accounts.withdrawHint":
    "Supprimez Centerstage sur la page Applications du serveur pour retirer complètement son accès.",
  "accounts.sessionOnly":
    "Aucun gestionnaire de mots de passe n’est disponible sur cet ordinateur. Vous restez connecté seulement jusqu’à la fermeture de Centerstage.",

  "signin.title": "Se connecter à un serveur",
  "signin.server": "Serveur",
  "signin.own": "Notre propre serveur",
  "signin.fixedHost": "Serveur : {host}",
  "signin.address": "Adresse du serveur",
  "signin.addressHint": "Par exemple music.example.org",
  "signin.clientId": "Identifiant client",
  "signin.clientIdHint": "L’administrateur de votre serveur vous le donne une fois.",
  "signin.adminText": "Texte pour l’administrateur de votre serveur",
  "signin.adminMessage":
    "Merci d’enregistrer sur notre serveur une application nommée Centerstage (Réglages → Applications → créer une application OAuth2, non confidentielle, adresse de redirection {redirect}) et de m’envoyer son identifiant client.",
  "signin.copy": "Copier le texte",
  "signin.start": "Se connecter dans le navigateur",
  "signin.waiting":
    "Continuez dans votre navigateur : connectez-vous et autorisez Centerstage, puis revenez ici.",
  "signin.copyLink": "Copier le lien de connexion",
  "signin.copyLinkHint":
    "Connecté au mauvais compte ? Copiez le lien dans un autre navigateur ou une fenêtre privée.",
  "signin.linkCopied": "Lien copié.",
  "signin.waitingLimit": "Centerstage attend jusqu’à 5 minutes.",
  "signin.cancel": "Annuler la connexion",
  "signin.cancelled": "Connexion annulée.",
  "signin.done": "Connecté à {host} en tant que {login}.",
  "signin.other": "Autres façons de se connecter",
  "signin.tokenIntro": "Créez un jeton d’accès sur le serveur et collez-le ici.",
  "signin.tokenOpen": "Ouvrir la page des jetons d’accès",
  "signin.tokenPermissions": "Cochez ces autorisations :",
  "signin.token": "Jeton d’accès",
  "signin.tokenStart": "Se connecter avec le jeton",
  "signin.close": "Fermer",

  "share.title": "Partager avec votre groupe",
  "share.intro":
    "Partagez ce groupe pour que chaque membre ait les mêmes morceaux, sets et concerts sur son ordinateur.",
  "share.button": "Partager ce groupe…",
  "share.shared": "Partagé via {host} en tant que {login}.",
  "share.signInAgain": "Reconnectez-vous à {host} pour synchroniser.",
  "share.openWebsite": "Ouvrir sur le site du serveur",
  "share.interrupted": "Le partage n’a pas été terminé (dernière étape : {step}).",
  "share.continue": "Continuer le partage",
  "share.cancelSetup": "Annuler le partage",
  "share.dialogTitle": "Partager « {band} »",
  "share.account": "Partager avec ce compte",
  "share.noAccount": "Connectez-vous au serveur que votre groupe va utiliser.",
  "share.residency":
    "Les morceaux et fichiers du groupe seront stockés sur {host}, chez la personne qui gère ce serveur. Ils n’y sont pas chiffrés.",
  "share.drafts":
    "{n} pages sont encore des brouillons et restent sur cet ordinateur jusqu’à leur enregistrement.",
  "share.draftsOne":
    "1 page est encore un brouillon et reste sur cet ordinateur jusqu’à son enregistrement.",
  "share.resumeHint": "Si le partage s’arrête, il reprend là où il s’est arrêté la prochaine fois.",
  "share.start": "Partager maintenant",
  "share.stop": "Arrêter",
  "share.stopping": "Arrêt après l’étape en cours…",
  "share.progressLabel": "Progression",
  "share.step.signed_in": "Compte vérifié",
  "share.step.name_chosen": "Nom de la bibliothèque du groupe choisi",
  "share.step.created": "Bibliothèque privée du groupe créée",
  "share.step.protected": "Protection contre l’écrasement mise en place",
  "share.step.member_ready": "Vous êtes dans le groupe en tant qu’administrateur",
  "share.step.uploaded": "Morceaux et fichiers envoyés",
  "share.step.downloaded": "Bibliothèque du groupe téléchargée",
  "share.step.linked": "Terminé",
  "share.done": "« {band} » est partagé. Invitez les membres du groupe depuis la page Membres.",
  "share.protectedNo":
    "Le serveur n’offre pas de protection contre l’écrasement ; Centerstage surveille lui-même les changements inattendus.",
  "share.cancelled": "Le partage a été annulé. Le groupe reste inchangé sur cet ordinateur.",
  "share.leftOnHost":
    "Une bibliothèque de groupe vide est restée sur {host} ; vous pouvez la supprimer sur le site.",
  "share.toMembers": "Aller aux membres",
  "share.close": "Fermer",

  "join.title": "Rejoindre un groupe",
  "join.paste": "Invitation",
  "join.pasteHint": "Collez tout le message reçu, ou seulement le lien.",
  "join.read": "Lire l’invitation",
  "join.code":
    "Ceci est le code court d’un groupe ({code}). Centerstage cherche le groupe parmi ceux que votre compte sur le serveur peut utiliser.",
  "join.fact.band": "Groupe",
  "join.fact.from": "Invité par",
  "join.fact.host": "Serveur",
  "join.fact.login": "Pour le compte",
  "join.fact.issued": "Créée le",
  "join.old":
    "Cette invitation date de {days} jours. Si l’adhésion ne fonctionne pas, demandez-en une nouvelle.",
  "join.unknownHost":
    "Cette invitation mène à {host}, un serveur que Centerstage ne connaît pas. Ne continuez que si {from} vous a dit d’utiliser ce serveur.",
  "join.unknownHostConfirm": "{from} m’a dit d’utiliser {host}",
  "join.linked": "Ce groupe est déjà sur cet ordinateur.",
  "join.local":
    "Ce groupe est déjà dans votre bibliothèque sur cet ordinateur, mais n’est pas partagé. Le rejoindre ainsi n’est pas encore possible.",
  "join.resume":
    "L’adhésion à ce groupe s’est arrêtée plus tôt. Elle reprend là où elle s’est arrêtée.",
  "join.account": "Rejoindre avec ce compte",
  "join.as": "Vous rejoignez en tant que {login} sur {host}.",
  "join.signInFirst": "Connectez-vous à {host} avec le compte {login}.",
  "join.start": "Rejoindre « {band} »",
  "join.continue": "Continuer à rejoindre « {band} »",
  "join.running": "Adhésion à « {band} »…",
  "join.step.signed_in": "Compte vérifié",
  "join.step.downloaded": "Bibliothèque du groupe téléchargée",
  "join.step.linked": "Terminé",
  "join.who": "Qui êtes-vous dans « {band} » ?",
  "join.whoNew": "Je suis nouveau dans le groupe",
  "join.whoContinue": "Continuer",
  "join.done": "Bienvenue dans « {band} » ! Le groupe est maintenant sur cet ordinateur.",
  "join.open": "Ouvrir le groupe",
  "join.cancelled":
    "L’adhésion a été arrêtée. Relancez-la avec la même invitation ; elle reprend là où elle s’est arrêtée.",
  "join.large.title": "Téléchargement volumineux",
  "join.large.text":
    "La bibliothèque du groupe fait {size} Mo. Le téléchargement peut être long et occuper beaucoup d’espace. Continuer ?",
  "join.large.confirm": "Télécharger {size} Mo",
  "join.large.cancel": "Ne pas télécharger",
  "join.verify.host": "Adresse du serveur",
  "join.verify.library": "Bibliothèque du groupe",
  "join.verify.unchecked":
    "Connectez-vous pour voir à qui appartient cette bibliothèque du groupe. Ne rejoignez que si le chef du groupe vous a envoyé cette invitation et que ce serveur est celui de votre groupe.",
  "join.verify.checking": "Interrogation du serveur sur cette bibliothèque du groupe…",
  "join.verify.failed":
    "Le serveur n’a pas pu être interrogé : le propriétaire n’est pas vérifié. Ne rejoignez que si le chef du groupe vous a envoyé cette invitation.",
  "join.verify.owner": "Propriétaire",
  "join.verify.visibility": "Visibilité",
  "join.verify.private": "Privée",
  "join.verify.public": "Publique",
  "join.verify.unknown": "Inconnu",
  "join.verify.access": "Votre accès",
  "join.verify.access.visible": "Vous pouvez la voir",
  "join.verify.access.invitation_pending": "Invitation en attente",
  "join.verify.access.invitation_expired": "Invitation expirée",
  "join.verify.access.not_visible": "Non visible pour vous",
  "join.warn.public":
    "Cette bibliothèque du groupe est publique : tout le monde peut la lire. Celle de votre groupe devrait être privée. Ne rejoignez que si vous en êtes sûr.",
  "join.warn.notLeader":
    "{owner} n’est pas un chef de groupe connu de cet ordinateur pour ce groupe. Ne rejoignez que si le chef du groupe confirme ce propriétaire.",
  "join.warn.notVisible":
    "Le serveur ne vous montre pas cette bibliothèque du groupe. Vous êtes peut-être connecté avec le mauvais compte, le lien est faux ou vous n’avez pas été invité.",
  "join.warn.expired":
    "Votre invitation à cette bibliothèque du groupe a expiré. Demandez au chef du groupe de vous réinviter.",
  "join.info.pending":
    "Le serveur détient une invitation pour vous. En rejoignant, vous l’acceptez et obtenez l’accès à cette bibliothèque du groupe.",
  "sync.stop": "Arrêter",
  "sync.stopLabel": "Arrêter la synchronisation de « {band} »",
  "sync.stopped": "Arrêtée. Tout est enregistré ; la prochaine synchronisation reprend.",
  "join.stop": "Arrêter",
  "join.close": "Fermer",
  "join.codeAccount": "Chercher le groupe avec ce compte",
  "join.codeSignIn":
    "Connectez-vous au serveur de votre groupe ; Centerstage cherche ensuite le groupe.",
  "join.codeFind": "Trouver le groupe",
  "join.codeFinding": "Recherche du groupe…",
  "join.stopped":
    "L’adhésion à « {band} » a été arrêtée. Ce qui a déjà été copié sur cet ordinateur est conservé ; l’adhésion reprend là où elle s’est arrêtée.",
  "join.discard": "Abandonner…",
  "join.discardTitle": "Abandonner l’adhésion à « {band} » ?",
  "join.discardText":
    "Le téléchargement partiel est supprimé de cet ordinateur uniquement. Rien ne change pour le groupe ni sur {host}. Vous pourrez rejoindre plus tard avec l’invitation.",
  "join.discardTextKept":
    "Le groupe reste sur cet ordinateur mais n’est plus synchronisé avec le groupe. Vous pourrez rejoindre plus tard.",
  "join.discardConfirm": "Abandonner",
  "join.discardKeep": "Conserver",
  "join.discarded": "L’adhésion a été abandonnée sur cet ordinateur.",
  "join.discardedKept":
    "L’adhésion a été abandonnée. Le groupe reste sur cet ordinateur sans synchronisation ; rejoignez-le à nouveau avec l’invitation pour le relier.",
  "share.joinStopped":
    "L’adhésion à ce groupe a été arrêtée. Continuez avec l’invitation, ou abandonnez-la.",
  "share.joinContinue": "Continuer l’adhésion…",

  "invite.newMember": "Inviter un membre…",
  "invite.titleNew": "Inviter un membre",
  "invite.title": "Inviter « {name} »",
  "invite.button": "Inviter…",
  "invite.buttonLabel": "Inviter « {name} »…",
  "invite.again": "Renvoyer l’invitation",
  "invite.againLabel": "Renvoyer l’invitation à « {name} »",
  "invite.name": "Nom dans le groupe",
  "invite.login": "Son nom d’utilisateur sur {host}",
  "invite.loginHint": "Pas encore de compte ? On peut d’abord créer un compte gratuit sur {host}.",
  "invite.check": "Vérifier",
  "invite.found": "{fullName} ({login}) sur {host}. Est-ce bien cette personne ?",
  "invite.foundNoName": "{login} sur {host}. Est-ce bien cette personne ?",
  "invite.notFound":
    "{host} n’affiche pas de compte « {login} ». Il est peut-être masqué. Ne continuez que si vous êtes sûr du nom d’utilisateur.",
  "invite.yes": "Oui, inviter",
  "invite.anyway": "Inviter quand même",
  "invite.change": "Modifier",
  "invite.busy": "Veuillez patienter…",
  "invite.sendThis": "Envoyez ce message à {name}, par exemple dans le chat du groupe :",
  "invite.messageLabel": "Message d’invitation",
  "invite.copyMessage": "Copier le message",
  "invite.link": "Lien",
  "invite.copyLink": "Copier le lien",
  "invite.codeLabel": "Code court",
  "invite.copyCode": "Copier le code",
  "invite.copied": "Copié.",
  "invite.copyFailed": "Impossible de copier. Sélectionnez le texte et copiez-le vous-même.",
  "invite.mustAccept": "{login} doit d’abord accepter l’invitation sur {host}.",
  "invite.notSynced": "Le nouveau membre rejoindra le groupe à la prochaine synchronisation.",
  "invite.message.hello": "Bonjour {name},",
  "invite.message.how":
    "rejoins « {band} » dans Centerstage : ouvre Centerstage, choisis « Rejoindre un groupe… » et colle tout ce message.",
  "invite.message.code": "Code : {code}",
  "invite.close": "Fermer",
  "members.hostAccount": "Compte : {login} sur {host}",
  "members.notInvited": "Pas encore invité : aucun compte sur {host}",

  "stop.not_private":
    "Le serveur a créé une bibliothèque publique, rien n’a donc été envoyé. Demandez à l’administrateur du serveur d’autoriser les bibliothèques privées.",
  "stop.no_free_name":
    "Aucun nom libre pour la bibliothèque du groupe sur {host}. Renommez le groupe ou demandez à l’administrateur du serveur.",
  "stop.name_taken": "Ce nom est déjà pris sur {host}.",
  "stop.offline":
    "Pas de connexion à {host}. Rien n’est perdu : réessayez une fois en ligne – cela reprend là où ça s’est arrêté.",
  "stop.sign_in_required": "Reconnectez-vous à {host} pour continuer.",
  "stop.account_mismatch":
    "Cela a été commencé avec un autre compte. Connectez-vous avec ce compte, ou annulez et recommencez.",
  "stop.host_mismatch": "Il faut pour cela un compte sur un autre serveur.",
  "stop.server_limit":
    "Le serveur a refusé l’envoi car il est trop volumineux. Vos données sont conservées ; demandez à l’administrateur d’augmenter la limite.",
  "stop.local_storage":
    "Centerstage ne peut pas écrire sur cet ordinateur (disque plein ou fichier bloqué). Libérez de la place et réessayez.",
  "stop.access_removed": "Vous n’avez plus accès à cette bibliothèque du groupe.",
  "stop.no_access":
    "Ce compte n’a pas accès à la bibliothèque du groupe. Vérifiez que vous êtes connecté avec le compte invité, ou demandez une nouvelle invitation.",
  "stop.repository_replaced":
    "La bibliothèque du groupe sur {host} a été remplacée par une autre. Rien n’a été envoyé ; demandez au responsable du groupe.",
  "stop.already_linked": "Ce groupe est déjà sur cet ordinateur.",
  "stop.band_already_local":
    "Ce groupe est déjà dans votre bibliothèque sur cet ordinateur, mais n’est pas partagé. Le rejoindre ainsi n’est pas encore possible.",
  "stop.read_only":
    "Cette bibliothèque du groupe nécessite une version plus récente de Centerstage.",
  "stop.needs_review": "Des modifications du groupe doivent d’abord être vérifiées.",
  "stop.busy": "Autre chose est en cours de synchronisation. Patientez un instant et réessayez.",
  "stop.tls":
    "La connexion à {host} n’est pas sûre (son certificat a été refusé). Rien n’a été envoyé.",
  "stop.not_a_host": "Ce n’est pas un serveur utilisable par Centerstage. Vérifiez l’adresse.",
  "stop.unsupported_host":
    "Ce serveur n’offre pas la connexion dont Centerstage a besoin. Demandez à son administrateur.",
  "stop.invalid_address":
    "Saisissez l’adresse du serveur, par exemple music.example.org (connexions sécurisées uniquement).",
  "stop.client_id_required":
    "Saisissez l’identifiant client fourni par l’administrateur du serveur.",
  "stop.invalid_token":
    "Cela ne ressemble pas à un jeton d’accès. Copiez-le de nouveau depuis le serveur.",
  "stop.sign_in_timed_out": "Le navigateur n’est pas revenu dans les 5 minutes. Réessayez.",
  "stop.sign_in_denied": "L’accès n’a pas été autorisé dans le navigateur.",
  "stop.scope_conflict":
    "Le serveur a une ancienne autorisation pour Centerstage. Supprimez Centerstage sur la page Applications du serveur, puis reconnectez-vous.",
  "stop.credential_store":
    "Le gestionnaire de mots de passe de cet ordinateur n’a pas pu être utilisé. Réessayez ou redémarrez l’ordinateur.",
  "stop.browser_failed": "Le navigateur n’a pas pu être ouvert.",
  "stop.invalid_invite":
    "Ce n’est pas une invitation valide. Copiez de nouveau tout le message, ou demandez une nouvelle invitation.",
  "stop.invite_too_new": "Cette invitation nécessite une version plus récente de Centerstage.",
  "stop.code_not_found":
    "Aucun groupe avec ce code n’a été trouvé pour votre compte. Vérifiez que vous êtes connecté avec le compte invité, ou demandez le message d’invitation complet.",
  "stop.code_ambiguous":
    "Plusieurs groupes ont ce code. Demandez le message d’invitation complet avec le lien.",
  "stop.unknown_host_user": "{host} n’a pas de compte avec ce nom d’utilisateur.",
  "stop.host_refused": "Le serveur a refusé. Vérifiez que votre compte en a le droit.",
  "stop.not_found_on_host": "Le serveur ne connaît pas cela. Vérifiez l’orthographe.",
  "stop.setup_conflict":
    "Autre chose est en cours de configuration pour ce groupe. Terminez-le ou annulez-le d’abord.",
  "stop.member_taken":
    "Ce membre est déjà lié à un autre compte sur ce serveur. Demandez votre propre invitation au chef du groupe.",
  "stop.member_inactive":
    "Ce membre a quitté le groupe. Demandez au chef du groupe s’il s’agit d’une erreur.",
  "stop.download_too_large":
    "Arrêté : la bibliothèque du groupe est bien plus grande que prévu. Rien n’a été modifié sur cet ordinateur au-delà de ce qui était déjà copié.",
  "stop.other":
    "Cela n’a pas fonctionné. Vos données sont en sécurité sur cet ordinateur ; détails dans Réglages → Diagnostic.",
  "stop.wrong_account":
    "Cette invitation est pour {login}, vous êtes connecté en tant que {actual}.",
  "stop.wrong_account.hint": "Connectez-vous avec le compte invité.",

  "diag.title": "Diagnostic",
  "diag.intro":
    "Informations techniques pour l’aide en cas de problème. Aucun mot de passe ni jeton d’accès n’est affiché.",
  "diag.version": "Version de l’application",
  "diag.formats": "Formats de données",
  "diag.store": "Gestionnaire de mots de passe",
  "diag.store.os": "Système d’exploitation",
  "diag.store.session_only": "Non disponible – connecté pour cette session uniquement",
  "diag.store.test": "Serveur de test",
  "diag.accounts": "Comptes",
  "diag.accountItem": "{login} sur {host} ({kind})",
  "diag.kind.oauth": "connexion dans le navigateur",
  "diag.kind.pat": "jeton d’accès",
  "diag.serverVersion": "version du serveur {version}",
  "diag.bands": "Groupes",
  "diag.col.band": "Groupe",
  "diag.col.host": "Serveur",
  "diag.col.library": "Bibliothèque du groupe",
  "diag.col.lastSync": "Dernière synchronisation",
  "diag.col.lastAttempt": "Dernière tentative",
  "diag.col.problem": "Dernier problème",
  "diag.col.pending": "Modifications en attente",
  "diag.col.setup": "Étape de configuration",
  "diag.none": "–",
  "diag.refresh": "Actualiser",
  "diag.failures": "{n} fois de suite",
  "remove.button": "Retirer…",
  "remove.buttonLabel": "Retirer « {name} » du groupe…",
  "remove.title": "Retirer « {name} » du groupe ?",
  "remove.text": "{login} perd l’accès aux morceaux du groupe sur {host}.",
  "remove.keep":
    "« {name} » reste dans la liste comme ayant quitté le groupe ; ses propres versions sont conservées. Rien n’est supprimé.",
  "remove.confirm": "Retirer du groupe",
  "remove.cancel": "Annuler",
  "remove.done": "« {name} » n’a plus accès au groupe.",
  "remove.notSynced": "La modification parviendra au groupe à la prochaine synchronisation.",
};

export const sharingIt: Record<SharingKey | keyof ErrorKeys, string> = {
  ...errorTexts({
    signIn: "L’accesso non è riuscito.",
    host: "Il server ha rifiutato.",
    offline: "Nessuna connessione al server.",
    invite: "Questo invito non può essere usato.",
    setup: "La condivisione o l’adesione non può continuare.",
    sync: "La sincronizzazione si è fermata.",
    storage: "Centerstage non può scrivere su questo computer.",
  }),
  "join.menu": "Unisciti a una band…",

  "sync.label": "Sincronizzazione di «{band}»",
  "sync.now": "Sincronizza ora",
  "sync.nowLabel": "Sincronizza «{band}» ora",
  "sync.notShared": "Solo su questo computer",
  "sync.notYet": "Non ancora sincronizzato",
  "sync.running": "Sincronizzazione…",
  "sync.uploading": "Caricamento di {done} su {total} MB",
  "sync.uploadingFiles": "Caricamento dei file: {done} su {total}",
  "sync.upToDate": "Aggiornato · ultima sincronizzazione {time}",
  "sync.upToDateNow": "Aggiornato",
  "sync.pending": "{n} modifiche in attesa",
  "sync.pendingOne": "1 modifica in attesa",
  "sync.offline": "Offline – tutto è salvato su questo computer.",
  "sync.offlinePendingOne":
    "Offline – 1 modifica in attesa. È salvata su questo computer e verrà inviata più tardi.",
  "welcome.joinHint": "La tua band usa già Centerstage? Incolla l’invito che hai ricevuto.",
  "sync.offlinePending":
    "Offline – {n} modifiche in attesa. Sono salvate su questo computer e verranno inviate più tardi.",
  "sync.localStorage":
    "La libreria della band su questo computer non può essere scritta (disco pieno o bloccato). I tuoi dati sono al sicuro; libera spazio e riprova.",
  "sync.attention.sign_in_required": "Accedi di nuovo a {host} per sincronizzare",
  "sync.attention.access_removed": "Non hai più accesso alla libreria della band",
  "sync.attention.read_only":
    "Questa libreria della band richiede una versione più recente di Centerstage. Puoi leggerla ma non modificarla.",
  "sync.attention.needs_review":
    "Le modifiche della band devono essere controllate prima di essere applicate",
  "sync.attention.server_limit":
    "Il server ha rifiutato il caricamento (troppo grande). Le tue modifiche sono conservate.",
  "sync.attention.busy": "È in corso un’altra sincronizzazione. Riprova tra un momento.",
  "sync.attention.tls":
    "La connessione a {host} non è sicura (certificato rifiutato). Non è stato inviato nulla.",
  "sync.attention.other":
    "La sincronizzazione si è fermata. I tuoi dati sono al sicuro su questo computer; dettagli in Impostazioni → Diagnostica.",

  "accounts.title": "Account per la condivisione",
  "accounts.intro":
    "Le band vengono condivise tramite un account su un server, per esempio il server della tua band. L’accesso avviene nel browser; Centerstage non vede mai la tua password.",
  "accounts.loading": "Caricamento…",
  "accounts.none": "Nessun accesso su questo computer.",
  "accounts.listLabel": "Account collegati",
  "accounts.item": "{login} su {host}",
  "accounts.token": "accesso con un token di accesso",
  "accounts.usedBy": "Usato da: {bands}",
  "accounts.unused": "Non ancora usato da una band",
  "accounts.signIn": "Accedi…",
  "accounts.signOut": "Esci",
  "accounts.signOutLabel": "Disconnetti {login} su {host}",
  "accounts.signedOut":
    "Disconnesso da {host}. Tutto resta su questo computer; {bands} non si sincronizzano finché non accedi di nuovo.",
  "accounts.signedOutNone": "Disconnesso da {host}. Tutto resta su questo computer.",
  "accounts.withdraw": "Revoca l’accesso su {host}…",
  "accounts.withdrawHint":
    "Rimuovi Centerstage nella pagina Applicazioni del server per revocarne completamente l’accesso.",
  "accounts.sessionOnly":
    "Su questo computer non è disponibile un archivio delle password. Resti connesso solo finché Centerstage è aperto.",

  "signin.title": "Accedi a un server",
  "signin.server": "Server",
  "signin.own": "Il nostro server",
  "signin.fixedHost": "Server: {host}",
  "signin.address": "Indirizzo del server",
  "signin.addressHint": "Per esempio music.example.org",
  "signin.clientId": "ID client",
  "signin.clientIdHint": "Te lo fornisce una volta l’amministratore del tuo server.",
  "signin.adminText": "Testo per l’amministratore del tuo server",
  "signin.adminMessage":
    "Per favore registra sul nostro server un’applicazione chiamata Centerstage (Impostazioni → Applicazioni → crea un’applicazione OAuth2, non confidenziale, indirizzo di reindirizzamento {redirect}) e mandami il suo ID client.",
  "signin.copy": "Copia il testo",
  "signin.start": "Accedi nel browser",
  "signin.waiting":
    "Continua nel browser: accedi lì e consenti l’accesso a Centerstage, poi torna qui.",
  "signin.copyLink": "Copia il link di accesso",
  "signin.copyLinkHint":
    "Hai effettuato l’accesso all’account sbagliato? Copia il link in un altro browser o in una finestra privata.",
  "signin.linkCopied": "Link copiato.",
  "signin.waitingLimit": "Centerstage attende fino a 5 minuti.",
  "signin.cancel": "Annulla l’accesso",
  "signin.cancelled": "Accesso annullato.",
  "signin.done": "Accesso a {host} come {login}.",
  "signin.other": "Altri modi per accedere",
  "signin.tokenIntro": "Crea un token di accesso sul server e incollalo qui.",
  "signin.tokenOpen": "Apri la pagina dei token di accesso",
  "signin.tokenPermissions": "Seleziona questi permessi:",
  "signin.token": "Token di accesso",
  "signin.tokenStart": "Accedi con il token",
  "signin.close": "Chiudi",

  "share.title": "Condividi con la tua band",
  "share.intro":
    "Condividi questa band perché ogni membro abbia gli stessi brani, set e concerti sul proprio computer.",
  "share.button": "Condividi questa band…",
  "share.shared": "Condivisa tramite {host} come {login}.",
  "share.signInAgain": "Accedi di nuovo a {host} per sincronizzare.",
  "share.openWebsite": "Apri sul sito del server",
  "share.interrupted": "La condivisione non è stata completata (ultimo passo: {step}).",
  "share.continue": "Continua la condivisione",
  "share.cancelSetup": "Annulla la condivisione",
  "share.dialogTitle": "Condividi «{band}»",
  "share.account": "Condividi con questo account",
  "share.noAccount": "Accedi al server che la tua band userà.",
  "share.residency":
    "I brani e i file della band saranno salvati su {host}, presso chi gestisce quel server. Lì non sono cifrati.",
  "share.drafts": "{n} pagine sono ancora bozze e restano su questo computer finché non le salvi.",
  "share.draftsOne": "1 pagina è ancora una bozza e resta su questo computer finché non la salvi.",
  "share.resumeHint":
    "Se la condivisione si ferma, la prossima volta riprende da dove si è fermata.",
  "share.start": "Condividi ora",
  "share.stop": "Ferma",
  "share.stopping": "Arresto dopo il passo in corso…",
  "share.progressLabel": "Avanzamento",
  "share.step.signed_in": "Account verificato",
  "share.step.name_chosen": "Nome della libreria della band scelto",
  "share.step.created": "Libreria privata della band creata",
  "share.step.protected": "Protezione dalla sovrascrittura impostata",
  "share.step.member_ready": "Sei nella band come amministratore",
  "share.step.uploaded": "Brani e file caricati",
  "share.step.downloaded": "Libreria della band scaricata",
  "share.step.linked": "Fatto",
  "share.done": "«{band}» è condivisa. Invita i membri della band dalla pagina Membri.",
  "share.protectedNo":
    "Il server non offre protezione dalla sovrascrittura; Centerstage controlla da solo le modifiche inattese.",
  "share.cancelled":
    "La condivisione è stata annullata. La band resta invariata su questo computer.",
  "share.leftOnHost":
    "Su {host} è rimasta una libreria della band vuota; puoi eliminarla sul sito.",
  "share.toMembers": "Vai ai membri",
  "share.close": "Chiudi",

  "join.title": "Unisciti a una band",
  "join.paste": "Invito",
  "join.pasteHint": "Incolla tutto il messaggio ricevuto, o solo il link.",
  "join.read": "Leggi l’invito",
  "join.code":
    "Questo è il codice breve di una band ({code}). Centerstage cerca la band tra quelle che il tuo account sul server può usare.",
  "join.fact.band": "Band",
  "join.fact.from": "Invitato da",
  "join.fact.host": "Server",
  "join.fact.login": "Per l’account",
  "join.fact.issued": "Creato il",
  "join.old": "Questo invito ha {days} giorni. Se l’adesione non funziona, chiedine uno nuovo.",
  "join.unknownHost":
    "Questo invito porta a {host}, un server che Centerstage non conosce. Continua solo se {from} ti ha detto di usare questo server.",
  "join.unknownHostConfirm": "{from} mi ha detto di usare {host}",
  "join.linked": "Questa band è già su questo computer.",
  "join.local":
    "Questa band è già nella tua libreria su questo computer, ma non è condivisa. Unirsi così non è ancora possibile.",
  "join.resume": "L’adesione a questa band si era fermata. Riprende da dove si era fermata.",
  "join.account": "Unisciti con questo account",
  "join.as": "Ti unisci come {login} su {host}.",
  "join.signInFirst": "Accedi a {host} con l’account {login}.",
  "join.start": "Unisciti a «{band}»",
  "join.continue": "Continua l’adesione a «{band}»",
  "join.running": "Adesione a «{band}»…",
  "join.step.signed_in": "Account verificato",
  "join.step.downloaded": "Libreria della band scaricata",
  "join.step.linked": "Fatto",
  "join.who": "Chi sei in «{band}»?",
  "join.whoNew": "Sono nuovo nella band",
  "join.whoContinue": "Continua",
  "join.done": "Benvenuto in «{band}»! La band ora è su questo computer.",
  "join.open": "Apri la band",
  "join.cancelled":
    "L’adesione è stata fermata. Riavviala con lo stesso invito; riprende da dove si è fermata.",
  "join.large.title": "Download di grandi dimensioni",
  "join.large.text":
    "La libreria della band è di {size} MB. Scaricarla può richiedere molto tempo e molto spazio. Continuare?",
  "join.large.confirm": "Scarica {size} MB",
  "join.large.cancel": "Non scaricare",
  "join.verify.host": "Indirizzo del server",
  "join.verify.library": "Libreria della band",
  "join.verify.unchecked":
    "Accedi per vedere a chi appartiene questa libreria della band. Unisciti solo se il capo della band ti ha inviato questo invito e questo è il server della tua band.",
  "join.verify.checking": "Interrogazione del server su questa libreria della band…",
  "join.verify.failed":
    "Non è stato possibile interrogare il server, quindi il proprietario non è verificato. Unisciti solo se il capo della band ti ha inviato questo invito.",
  "join.verify.owner": "Proprietario",
  "join.verify.visibility": "Visibilità",
  "join.verify.private": "Privata",
  "join.verify.public": "Pubblica",
  "join.verify.unknown": "Sconosciuto",
  "join.verify.access": "Il tuo accesso",
  "join.verify.access.visible": "Puoi vederla",
  "join.verify.access.invitation_pending": "Invito in attesa",
  "join.verify.access.invitation_expired": "Invito scaduto",
  "join.verify.access.not_visible": "Non visibile per te",
  "join.warn.public":
    "Questa libreria della band è pubblica: chiunque può leggerla. Quella della tua band dovrebbe essere privata. Unisciti solo se ne sei sicuro.",
  "join.warn.notLeader":
    "{owner} non è un capo della band noto a questo computer per questa band. Unisciti solo se il capo della band conferma questo proprietario.",
  "join.warn.notVisible":
    "Il server non ti mostra questa libreria della band. Forse hai effettuato l’accesso con l’account sbagliato, il link è errato o non sei stato invitato.",
  "join.warn.expired":
    "Il tuo invito a questa libreria della band è scaduto. Chiedi al capo della band di invitarti di nuovo.",
  "join.info.pending":
    "Il server ha un invito per te. Unendoti lo accetti e ottieni l’accesso a questa libreria della band.",
  "sync.stop": "Interrompi",
  "sync.stopLabel": "Interrompi la sincronizzazione di «{band}»",
  "sync.stopped": "Interrotta. Tutto è salvato; la prossima sincronizzazione continua.",
  "join.stop": "Ferma",
  "join.close": "Chiudi",
  "join.codeAccount": "Cerca la band con questo account",
  "join.codeSignIn": "Accedi al server della tua band; poi Centerstage cerca la band.",
  "join.codeFind": "Trova la band",
  "join.codeFinding": "Ricerca della band…",
  "join.stopped":
    "L’adesione a «{band}» è stata fermata. Ciò che è già stato copiato su questo computer resta; l’adesione riprende da dove si è fermata.",
  "join.discard": "Scarta…",
  "join.discardTitle": "Scartare l’adesione a «{band}»?",
  "join.discardText":
    "Il download parziale viene rimosso solo da questo computer. Per la band e su {host} non cambia nulla. Potrai unirti di nuovo più tardi con l’invito.",
  "join.discardTextKept":
    "La band resta su questo computer ma non viene più mantenuta sincronizzata con la band. Potrai unirti di nuovo più tardi.",
  "join.discardConfirm": "Scarta",
  "join.discardKeep": "Mantieni",
  "join.discarded": "L’adesione è stata scartata su questo computer.",
  "join.discardedKept":
    "L’adesione è stata scartata. La band resta su questo computer senza sincronizzazione; unisciti di nuovo con l’invito per collegarla.",
  "share.joinStopped":
    "L’adesione a questa band è stata fermata. Continua con l’invito, oppure scartala.",
  "share.joinContinue": "Continua l’adesione…",

  "invite.newMember": "Invita un membro…",
  "invite.titleNew": "Invita un membro",
  "invite.title": "Invita «{name}»",
  "invite.button": "Invita…",
  "invite.buttonLabel": "Invita «{name}»…",
  "invite.again": "Invia di nuovo l’invito",
  "invite.againLabel": "Invia di nuovo l’invito a «{name}»",
  "invite.name": "Nome nella band",
  "invite.login": "Il suo nome utente su {host}",
  "invite.loginHint": "Non ha ancora un account? Può prima crearne uno gratuito su {host}.",
  "invite.check": "Verifica",
  "invite.found": "{fullName} ({login}) su {host}. È la persona giusta?",
  "invite.foundNoName": "{login} su {host}. È la persona giusta?",
  "invite.notFound":
    "{host} non mostra un account «{login}». Potrebbe essere nascosto. Continua solo se sei sicuro del nome utente.",
  "invite.yes": "Sì, invita",
  "invite.anyway": "Invita comunque",
  "invite.change": "Modifica",
  "invite.busy": "Attendi…",
  "invite.sendThis": "Invia questo messaggio a {name}, per esempio nella chat della band:",
  "invite.messageLabel": "Messaggio d’invito",
  "invite.copyMessage": "Copia il messaggio",
  "invite.link": "Link",
  "invite.copyLink": "Copia il link",
  "invite.codeLabel": "Codice breve",
  "invite.copyCode": "Copia il codice",
  "invite.copied": "Copiato.",
  "invite.copyFailed": "Impossibile copiare. Seleziona il testo e copialo tu.",
  "invite.mustAccept": "{login} deve prima accettare l’invito su {host}.",
  "invite.notSynced": "Il nuovo membro arriverà alla band con la prossima sincronizzazione.",
  "invite.message.hello": "Ciao {name},",
  "invite.message.how":
    "unisciti a «{band}» in Centerstage: apri Centerstage, scegli «Unisciti a una band…» e incolla tutto questo messaggio.",
  "invite.message.code": "Codice: {code}",
  "invite.close": "Chiudi",
  "members.hostAccount": "Account: {login} su {host}",
  "members.notInvited": "Non ancora invitato: nessun account su {host}",

  "stop.not_private":
    "Il server ha creato una libreria pubblica, quindi non è stato caricato nulla. Chiedi all’amministratore del server di consentire le librerie private.",
  "stop.no_free_name":
    "Su {host} non è stato trovato un nome libero per la libreria della band. Rinomina la band o chiedi all’amministratore del server.",
  "stop.name_taken": "Questo nome è già usato su {host}.",
  "stop.offline":
    "Nessuna connessione a {host}. Non si perde nulla: riprova quando sei online – riprende da dove si è fermato.",
  "stop.sign_in_required": "Accedi di nuovo a {host} per continuare.",
  "stop.account_mismatch":
    "È stato avviato con un altro account. Accedi con quell’account, oppure annulla e ricomincia.",
  "stop.host_mismatch": "Serve un account su un altro server.",
  "stop.server_limit":
    "Il server ha rifiutato il caricamento perché è troppo grande. I tuoi dati sono conservati; chiedi all’amministratore di aumentare il limite.",
  "stop.local_storage":
    "Centerstage non può scrivere su questo computer (disco pieno o un file è bloccato). Libera spazio e riprova.",
  "stop.access_removed": "Non hai più accesso a questa libreria della band.",
  "stop.no_access":
    "Questo account non ha accesso alla libreria della band. Verifica di aver effettuato l’accesso con l’account invitato, o chiedi un nuovo invito.",
  "stop.repository_replaced":
    "La libreria della band su {host} è stata sostituita da un’altra. Non è stato caricato nulla; chiedi al leader della band.",
  "stop.already_linked": "Questa band è già su questo computer.",
  "stop.band_already_local":
    "Questa band è già nella tua libreria su questo computer, ma non è condivisa. Unirsi così non è ancora possibile.",
  "stop.read_only": "Questa libreria della band richiede una versione più recente di Centerstage.",
  "stop.needs_review": "Le modifiche della band devono prima essere controllate.",
  "stop.busy": "È in corso un’altra sincronizzazione. Attendi un momento e riprova.",
  "stop.tls":
    "La connessione a {host} non è sicura (il certificato è stato rifiutato). Non è stato inviato nulla.",
  "stop.not_a_host": "Questo non è un server utilizzabile da Centerstage. Controlla l’indirizzo.",
  "stop.unsupported_host":
    "Questo server non offre l’accesso di cui Centerstage ha bisogno. Chiedi al suo amministratore.",
  "stop.invalid_address":
    "Inserisci l’indirizzo del server, per esempio music.example.org (solo connessioni sicure).",
  "stop.client_id_required": "Inserisci l’ID client fornito dall’amministratore del server.",
  "stop.invalid_token": "Non sembra un token di accesso. Copialo di nuovo dal server.",
  "stop.sign_in_timed_out": "Il browser non è tornato entro 5 minuti. Riprova.",
  "stop.sign_in_denied": "L’accesso non è stato consentito nel browser.",
  "stop.scope_conflict":
    "Il server ha un permesso precedente per Centerstage. Rimuovi Centerstage nella pagina Applicazioni del server, poi accedi di nuovo.",
  "stop.credential_store":
    "Non è stato possibile usare l’archivio delle password di questo computer. Riprova o riavvia il computer.",
  "stop.browser_failed": "Non è stato possibile aprire il browser.",
  "stop.invalid_invite":
    "Questo non è un invito valido. Copia di nuovo tutto il messaggio, o chiedi un nuovo invito.",
  "stop.invite_too_new": "Questo invito richiede una versione più recente di Centerstage.",
  "stop.code_not_found":
    "Nessuna band con questo codice è stata trovata per il tuo account. Controlla di aver effettuato l’accesso con l’account invitato, oppure chiedi il messaggio d’invito completo.",
  "stop.code_ambiguous":
    "Più band hanno questo codice. Chiedi il messaggio d’invito completo con il link.",
  "stop.unknown_host_user": "{host} non ha un account con questo nome utente.",
  "stop.host_refused": "Il server ha rifiutato. Verifica che il tuo account possa farlo.",
  "stop.not_found_on_host": "Il server non conosce questo. Controlla come è scritto.",
  "stop.setup_conflict":
    "Per questa band è in corso un’altra configurazione. Completala o annullala prima.",
  "stop.member_taken":
    "Questo membro è già collegato a un altro account su questo server. Chiedi al capo della band il tuo invito personale.",
  "stop.member_inactive":
    "Questo membro ha lasciato la band. Chiedi al capo della band se è un errore.",
  "stop.download_too_large":
    "Interrotto: la libreria della band è molto più grande del previsto. Su questo computer non è stato modificato nulla oltre a quanto già copiato.",
  "stop.other":
    "Non ha funzionato. I tuoi dati sono al sicuro su questo computer; dettagli in Impostazioni → Diagnostica.",
  "stop.wrong_account": "Questo invito è per {login}, hai effettuato l’accesso come {actual}.",
  "stop.wrong_account.hint": "Accedi con l’account invitato.",

  "diag.title": "Diagnostica",
  "diag.intro":
    "Dettagli tecnici per l’assistenza in caso di problemi. Password e token di accesso non vengono mostrati.",
  "diag.version": "Versione dell’app",
  "diag.formats": "Formati dei dati",
  "diag.store": "Archivio delle password",
  "diag.store.os": "Sistema operativo",
  "diag.store.session_only": "Non disponibile – accesso solo per questa sessione",
  "diag.store.test": "Server di prova",
  "diag.accounts": "Account",
  "diag.accountItem": "{login} su {host} ({kind})",
  "diag.kind.oauth": "accesso nel browser",
  "diag.kind.pat": "token di accesso",
  "diag.serverVersion": "versione del server {version}",
  "diag.bands": "Band",
  "diag.col.band": "Band",
  "diag.col.host": "Server",
  "diag.col.library": "Libreria della band",
  "diag.col.lastSync": "Ultima sincronizzazione",
  "diag.col.lastAttempt": "Ultimo tentativo",
  "diag.col.problem": "Ultimo problema",
  "diag.col.pending": "Modifiche in attesa",
  "diag.col.setup": "Passo di configurazione",
  "diag.none": "–",
  "diag.refresh": "Aggiorna",
  "diag.failures": "{n} volte di seguito",
  "remove.button": "Rimuovi…",
  "remove.buttonLabel": "Rimuovi «{name}» dalla band…",
  "remove.title": "Rimuovere «{name}» dalla band?",
  "remove.text": "{login} perde l’accesso ai brani della band su {host}.",
  "remove.keep":
    "«{name}» resta nell’elenco come uscito dalla band; le sue versioni restano. Non viene eliminato nulla.",
  "remove.confirm": "Rimuovi dalla band",
  "remove.cancel": "Annulla",
  "remove.done": "«{name}» non ha più accesso alla band.",
  "remove.notSynced": "La modifica raggiunge la band con la prossima sincronizzazione.",
};

export const sharingEs: Record<SharingKey | keyof ErrorKeys, string> = {
  ...errorTexts({
    signIn: "No se pudo iniciar sesión.",
    host: "El servidor lo ha rechazado.",
    offline: "Sin conexión con el servidor.",
    invite: "Esta invitación no se puede usar.",
    setup: "No se puede continuar compartiendo o uniéndose.",
    sync: "La sincronización se ha detenido.",
    storage: "Centerstage no puede escribir en este ordenador.",
  }),
  "join.menu": "Unirse a una banda…",

  "sync.label": "Sincronización de «{band}»",
  "sync.now": "Sincronizar ahora",
  "sync.nowLabel": "Sincronizar «{band}» ahora",
  "sync.notShared": "Solo en este ordenador",
  "sync.notYet": "Aún no sincronizado",
  "sync.running": "Sincronizando…",
  "sync.uploading": "Subiendo {done} de {total} MB",
  "sync.uploadingFiles": "Subiendo archivos: {done} de {total}",
  "sync.upToDate": "Al día · última sincronización {time}",
  "sync.upToDateNow": "Al día",
  "sync.pending": "{n} cambios pendientes",
  "sync.pendingOne": "1 cambio pendiente",
  "sync.offline": "Sin conexión – todo está guardado en este ordenador.",
  "sync.offlinePendingOne":
    "Sin conexión – 1 cambio pendiente. Está guardado en este ordenador y se enviará más tarde.",
  "welcome.joinHint": "¿Tu banda ya usa Centerstage? Pega la invitación que recibiste.",
  "sync.offlinePending":
    "Sin conexión – {n} cambios pendientes. Están guardados en este ordenador y se enviarán más tarde.",
  "sync.localStorage":
    "No se puede escribir la biblioteca de la banda en este ordenador (disco lleno o bloqueado). Tus datos están a salvo; libera espacio e inténtalo de nuevo.",
  "sync.attention.sign_in_required": "Vuelve a iniciar sesión en {host} para sincronizar",
  "sync.attention.access_removed": "Ya no tienes acceso a la biblioteca de la banda",
  "sync.attention.read_only":
    "Esta biblioteca de la banda necesita una versión más reciente de Centerstage. Puedes leerla pero no cambiarla.",
  "sync.attention.needs_review":
    "Los cambios de la banda necesitan una revisión antes de aplicarse",
  "sync.attention.server_limit":
    "El servidor rechazó la subida (demasiado grande). Tus cambios se conservan.",
  "sync.attention.busy": "Hay otra sincronización en curso. Inténtalo de nuevo en un momento.",
  "sync.attention.tls":
    "La conexión con {host} no es segura (certificado rechazado). No se envió nada.",
  "sync.attention.other":
    "La sincronización se ha detenido. Tus datos están a salvo en este ordenador; detalles en Ajustes → Diagnóstico.",

  "accounts.title": "Cuentas para compartir",
  "accounts.intro":
    "Las bandas se comparten mediante una cuenta en un servidor, por ejemplo el servidor de tu banda. Inicias sesión en el navegador; Centerstage nunca ve tu contraseña.",
  "accounts.loading": "Cargando…",
  "accounts.none": "Sin sesión iniciada en este ordenador.",
  "accounts.listLabel": "Cuentas con sesión iniciada",
  "accounts.item": "{login} en {host}",
  "accounts.token": "sesión iniciada con un token de acceso",
  "accounts.usedBy": "Usada por: {bands}",
  "accounts.unused": "Aún no la usa ninguna banda",
  "accounts.signIn": "Iniciar sesión…",
  "accounts.signOut": "Cerrar sesión",
  "accounts.signOutLabel": "Cerrar la sesión de {login} en {host}",
  "accounts.signedOut":
    "Sesión cerrada en {host}. Todo queda en este ordenador; {bands} dejan de sincronizarse hasta que vuelvas a iniciar sesión.",
  "accounts.signedOutNone": "Sesión cerrada en {host}. Todo queda en este ordenador.",
  "accounts.withdraw": "Retirar el acceso en {host}…",
  "accounts.withdrawHint":
    "Elimina Centerstage en la página Aplicaciones del servidor para retirar su acceso por completo.",
  "accounts.sessionOnly":
    "Este ordenador no tiene un almacén de contraseñas disponible. La sesión dura solo hasta que se cierre Centerstage.",

  "signin.title": "Iniciar sesión en un servidor",
  "signin.server": "Servidor",
  "signin.own": "Nuestro propio servidor",
  "signin.fixedHost": "Servidor: {host}",
  "signin.address": "Dirección del servidor",
  "signin.addressHint": "Por ejemplo music.example.org",
  "signin.clientId": "ID de cliente",
  "signin.clientIdHint": "Te lo da una vez el administrador de tu servidor.",
  "signin.adminText": "Texto para el administrador de tu servidor",
  "signin.adminMessage":
    "Por favor, registra en nuestro servidor una aplicación llamada Centerstage (Ajustes → Aplicaciones → crear una aplicación OAuth2, no confidencial, dirección de redirección {redirect}) y envíame su ID de cliente.",
  "signin.copy": "Copiar el texto",
  "signin.start": "Iniciar sesión en el navegador",
  "signin.waiting":
    "Continúa en el navegador: inicia sesión allí y permite el acceso a Centerstage; después vuelve aquí.",
  "signin.copyLink": "Copiar el enlace de inicio de sesión",
  "signin.copyLinkHint":
    "¿Has iniciado sesión en la cuenta equivocada? Copia el enlace en otro navegador o en una ventana privada.",
  "signin.linkCopied": "Enlace copiado.",
  "signin.waitingLimit": "Centerstage espera hasta 5 minutos.",
  "signin.cancel": "Cancelar el inicio de sesión",
  "signin.cancelled": "Inicio de sesión cancelado.",
  "signin.done": "Sesión iniciada en {host} como {login}.",
  "signin.other": "Otras formas de iniciar sesión",
  "signin.tokenIntro": "Crea un token de acceso en el servidor y pégalo aquí.",
  "signin.tokenOpen": "Abrir la página de tokens de acceso",
  "signin.tokenPermissions": "Marca estos permisos:",
  "signin.token": "Token de acceso",
  "signin.tokenStart": "Iniciar sesión con el token",
  "signin.close": "Cerrar",

  "share.title": "Compartir con tu banda",
  "share.intro":
    "Comparte esta banda para que cada miembro tenga las mismas canciones, sets y conciertos en su ordenador.",
  "share.button": "Compartir esta banda…",
  "share.shared": "Compartida mediante {host} como {login}.",
  "share.signInAgain": "Vuelve a iniciar sesión en {host} para sincronizar.",
  "share.openWebsite": "Abrir en la web del servidor",
  "share.interrupted": "No se terminó de compartir (último paso: {step}).",
  "share.continue": "Seguir compartiendo",
  "share.cancelSetup": "Cancelar compartir",
  "share.dialogTitle": "Compartir «{band}»",
  "share.account": "Compartir con esta cuenta",
  "share.noAccount": "Inicia sesión en el servidor que usará tu banda.",
  "share.residency":
    "Las canciones y archivos de la banda se guardarán en {host}, con quien gestione ese servidor. Allí no están cifrados.",
  "share.drafts":
    "{n} páginas siguen siendo borradores y se quedan en este ordenador hasta que las guardes.",
  "share.draftsOne":
    "1 página sigue siendo un borrador y se queda en este ordenador hasta que la guardes.",
  "share.resumeHint": "Si se detiene, la próxima vez continúa donde se quedó.",
  "share.start": "Compartir ahora",
  "share.stop": "Detener",
  "share.stopping": "Deteniendo tras el paso actual…",
  "share.progressLabel": "Progreso",
  "share.step.signed_in": "Cuenta comprobada",
  "share.step.name_chosen": "Nombre de la biblioteca de la banda elegido",
  "share.step.created": "Biblioteca privada de la banda creada",
  "share.step.protected": "Protección contra sobrescritura configurada",
  "share.step.member_ready": "Estás en la banda como administrador",
  "share.step.uploaded": "Canciones y archivos subidos",
  "share.step.downloaded": "Biblioteca de la banda descargada",
  "share.step.linked": "Hecho",
  "share.done":
    "«{band}» está compartida. Invita a los miembros de la banda desde la página Miembros.",
  "share.protectedNo":
    "El servidor no ofrece protección contra sobrescritura; Centerstage vigila por sí mismo los cambios inesperados.",
  "share.cancelled": "Se canceló compartir. La banda sigue sin cambios en este ordenador.",
  "share.leftOnHost":
    "Quedó una biblioteca de la banda vacía en {host}; puedes eliminarla en la web.",
  "share.toMembers": "Ir a Miembros",
  "share.close": "Cerrar",

  "join.title": "Unirse a una banda",
  "join.paste": "Invitación",
  "join.pasteHint": "Pega el mensaje completo que recibiste, o solo el enlace.",
  "join.read": "Leer la invitación",
  "join.code":
    "Este es el código corto de una banda ({code}). Centerstage busca la banda entre las que tu cuenta en el servidor puede usar.",
  "join.fact.band": "Banda",
  "join.fact.from": "Invitación de",
  "join.fact.host": "Servidor",
  "join.fact.login": "Para la cuenta",
  "join.fact.issued": "Creada el",
  "join.old": "Esta invitación tiene {days} días. Si no funciona, pide una nueva.",
  "join.unknownHost":
    "Esta invitación lleva a {host}, un servidor que Centerstage no conoce. Continúa solo si {from} te dijo que usaras este servidor.",
  "join.unknownHostConfirm": "{from} me dijo que usara {host}",
  "join.linked": "Esta banda ya está en este ordenador.",
  "join.local":
    "Esta banda ya está en tu biblioteca en este ordenador, pero no está compartida. Aún no es posible unirse así.",
  "join.resume": "Unirse a esta banda se detuvo antes. Continúa donde se quedó.",
  "join.account": "Unirse con esta cuenta",
  "join.as": "Te unes como {login} en {host}.",
  "join.signInFirst": "Inicia sesión en {host} con la cuenta {login}.",
  "join.start": "Unirse a «{band}»",
  "join.continue": "Seguir uniéndose a «{band}»",
  "join.running": "Uniéndose a «{band}»…",
  "join.step.signed_in": "Cuenta comprobada",
  "join.step.downloaded": "Biblioteca de la banda descargada",
  "join.step.linked": "Hecho",
  "join.who": "¿Quién eres en «{band}»?",
  "join.whoNew": "Soy nuevo en la banda",
  "join.whoContinue": "Continuar",
  "join.done": "¡Bienvenido a «{band}»! La banda ya está en este ordenador.",
  "join.open": "Abrir la banda",
  "join.cancelled":
    "Se detuvo la unión a la banda. Vuelve a iniciarla con la misma invitación; continúa donde se quedó.",
  "join.large.title": "Descarga grande",
  "join.large.text":
    "La biblioteca de la banda ocupa {size} MB. Descargarla puede tardar mucho y ocupar bastante espacio. ¿Continuar?",
  "join.large.confirm": "Descargar {size} MB",
  "join.large.cancel": "No descargar",
  "join.verify.host": "Dirección del servidor",
  "join.verify.library": "Biblioteca de la banda",
  "join.verify.unchecked":
    "Inicia sesión para ver a quién pertenece esta biblioteca de la banda. Únete solo si quien dirige la banda te envió esta invitación y este es el servidor de tu banda.",
  "join.verify.checking": "Consultando al servidor sobre esta biblioteca de la banda…",
  "join.verify.failed":
    "No se pudo consultar al servidor, así que el propietario no está comprobado. Únete solo si quien dirige la banda te envió esta invitación.",
  "join.verify.owner": "Propietario",
  "join.verify.visibility": "Visibilidad",
  "join.verify.private": "Privada",
  "join.verify.public": "Pública",
  "join.verify.unknown": "Desconocido",
  "join.verify.access": "Tu acceso",
  "join.verify.access.visible": "Puedes verla",
  "join.verify.access.invitation_pending": "Invitación en espera",
  "join.verify.access.invitation_expired": "Invitación caducada",
  "join.verify.access.not_visible": "No visible para ti",
  "join.warn.public":
    "Esta biblioteca de la banda es pública: cualquiera puede leerla. La de tu banda debería ser privada. Únete solo si estás seguro.",
  "join.warn.notLeader":
    "{owner} no es un líder de la banda que este ordenador conozca para esta banda. Únete solo si quien dirige la banda confirma a este propietario.",
  "join.warn.notVisible":
    "El servidor no te muestra esta biblioteca de la banda. Quizá iniciaste sesión con otra cuenta, el enlace es incorrecto o no te invitaron.",
  "join.warn.expired":
    "Tu invitación a esta biblioteca de la banda ha caducado. Pide a quien dirige la banda que te invite de nuevo.",
  "join.info.pending":
    "El servidor tiene una invitación para ti. Al unirte la aceptas y obtienes acceso a esta biblioteca de la banda.",
  "sync.stop": "Detener",
  "sync.stopLabel": "Detener la sincronización de «{band}»",
  "sync.stopped": "Detenida. Todo está guardado; la próxima sincronización continúa.",
  "join.stop": "Detener",
  "join.close": "Cerrar",
  "join.codeAccount": "Buscar la banda con esta cuenta",
  "join.codeSignIn":
    "Inicia sesión en el servidor de tu banda; después Centerstage busca la banda.",
  "join.codeFind": "Buscar la banda",
  "join.codeFinding": "Buscando la banda…",
  "join.stopped":
    "La unión a «{band}» se detuvo. Lo que ya se copió a este ordenador se conserva; la unión continúa donde se detuvo.",
  "join.discard": "Descartar…",
  "join.discardTitle": "¿Descartar la unión a «{band}»?",
  "join.discardText":
    "La descarga parcial se elimina solo de este ordenador. No cambia nada para la banda ni en {host}. Puedes unirte de nuevo más tarde con la invitación.",
  "join.discardTextKept":
    "La banda se queda en este ordenador, pero ya no se mantiene sincronizada con la banda. Puedes unirte de nuevo más tarde.",
  "join.discardConfirm": "Descartar",
  "join.discardKeep": "Conservar",
  "join.discarded": "La unión se descartó en este ordenador.",
  "join.discardedKept":
    "La unión se descartó. La banda se queda en este ordenador sin sincronizar; únete de nuevo con la invitación para conectarla.",
  "share.joinStopped": "La unión a esta banda se detuvo. Continúa con la invitación, o descártala.",
  "share.joinContinue": "Continuar la unión…",

  "invite.newMember": "Invitar a un miembro…",
  "invite.titleNew": "Invitar a un miembro",
  "invite.title": "Invitar a «{name}»",
  "invite.button": "Invitar…",
  "invite.buttonLabel": "Invitar a «{name}»…",
  "invite.again": "Enviar la invitación de nuevo",
  "invite.againLabel": "Enviar de nuevo la invitación a «{name}»",
  "invite.name": "Nombre en la banda",
  "invite.login": "Su nombre de usuario en {host}",
  "invite.loginHint": "¿Aún no tiene cuenta? Puede crear antes una cuenta gratuita en {host}.",
  "invite.check": "Comprobar",
  "invite.found": "{fullName} ({login}) en {host}. ¿Es esa persona?",
  "invite.foundNoName": "{login} en {host}. ¿Es esa persona?",
  "invite.notFound":
    "{host} no muestra una cuenta «{login}». Puede estar oculta. Continúa solo si estás seguro del nombre de usuario.",
  "invite.yes": "Sí, invitar",
  "invite.anyway": "Invitar de todos modos",
  "invite.change": "Cambiar",
  "invite.busy": "Espera…",
  "invite.sendThis": "Envía este mensaje a {name}, por ejemplo en el chat de la banda:",
  "invite.messageLabel": "Mensaje de invitación",
  "invite.copyMessage": "Copiar el mensaje",
  "invite.link": "Enlace",
  "invite.copyLink": "Copiar el enlace",
  "invite.codeLabel": "Código corto",
  "invite.copyCode": "Copiar el código",
  "invite.copied": "Copiado.",
  "invite.copyFailed": "No se pudo copiar. Selecciona el texto y cópialo tú.",
  "invite.mustAccept": "{login} debe aceptar primero la invitación en {host}.",
  "invite.notSynced": "El nuevo miembro llegará a la banda con la próxima sincronización.",
  "invite.message.hello": "Hola, {name}:",
  "invite.message.how":
    "únete a «{band}» en Centerstage: abre Centerstage, elige «Unirse a una banda…» y pega este mensaje completo.",
  "invite.message.code": "Código: {code}",
  "invite.close": "Cerrar",
  "members.hostAccount": "Cuenta: {login} en {host}",
  "members.notInvited": "Aún sin invitar: ninguna cuenta en {host}",

  "stop.not_private":
    "El servidor creó una biblioteca pública, así que no se subió nada. Pide al administrador del servidor que permita bibliotecas privadas.",
  "stop.no_free_name":
    "No se encontró un nombre libre para la biblioteca de la banda en {host}. Cambia el nombre de la banda o pregunta al administrador del servidor.",
  "stop.name_taken": "Este nombre ya está en uso en {host}.",
  "stop.offline":
    "Sin conexión con {host}. No se pierde nada: inténtalo de nuevo cuando estés en línea – continúa donde se quedó.",
  "stop.sign_in_required": "Vuelve a iniciar sesión en {host} para continuar.",
  "stop.account_mismatch":
    "Esto se empezó con otra cuenta. Inicia sesión con esa cuenta, o cancela y empieza de nuevo.",
  "stop.host_mismatch": "Para esto hace falta una cuenta en otro servidor.",
  "stop.server_limit":
    "El servidor rechazó la subida por ser demasiado grande. Tus datos se conservan; pide al administrador que aumente el límite.",
  "stop.local_storage":
    "Centerstage no puede escribir en este ordenador (disco lleno o un archivo bloqueado). Libera espacio e inténtalo de nuevo.",
  "stop.access_removed": "Ya no tienes acceso a esta biblioteca de la banda.",
  "stop.no_access":
    "Esta cuenta no tiene acceso a la biblioteca de la banda. Comprueba que iniciaste sesión con la cuenta invitada, o pide una nueva invitación.",
  "stop.repository_replaced":
    "La biblioteca de la banda en {host} fue sustituida por otra. No se subió nada; pregunta a quien dirige la banda.",
  "stop.already_linked": "Esta banda ya está en este ordenador.",
  "stop.band_already_local":
    "Esta banda ya está en tu biblioteca en este ordenador, pero no está compartida. Aún no es posible unirse así.",
  "stop.read_only": "Esta biblioteca de la banda necesita una versión más reciente de Centerstage.",
  "stop.needs_review": "Primero hay que revisar cambios de la banda.",
  "stop.busy": "Se está sincronizando otra cosa. Espera un momento e inténtalo de nuevo.",
  "stop.tls": "La conexión con {host} no es segura (se rechazó su certificado). No se envió nada.",
  "stop.not_a_host": "Este no es un servidor que Centerstage pueda usar. Comprueba la dirección.",
  "stop.unsupported_host":
    "Este servidor no ofrece el inicio de sesión que necesita Centerstage. Pregunta a su administrador.",
  "stop.invalid_address":
    "Escribe la dirección del servidor, por ejemplo music.example.org (solo conexiones seguras).",
  "stop.client_id_required": "Escribe el ID de cliente que te dio el administrador del servidor.",
  "stop.invalid_token": "Esto no parece un token de acceso. Cópialo de nuevo desde el servidor.",
  "stop.sign_in_timed_out": "El navegador no volvió en 5 minutos. Inténtalo de nuevo.",
  "stop.sign_in_denied": "No se permitió el acceso en el navegador.",
  "stop.scope_conflict":
    "El servidor tiene un permiso antiguo para Centerstage. Elimina Centerstage en la página Aplicaciones del servidor y vuelve a iniciar sesión.",
  "stop.credential_store":
    "No se pudo usar el almacén de contraseñas de este ordenador. Inténtalo de nuevo o reinicia el ordenador.",
  "stop.browser_failed": "No se pudo abrir el navegador.",
  "stop.invalid_invite":
    "Esta no es una invitación válida. Copia de nuevo el mensaje completo, o pide una nueva invitación.",
  "stop.invite_too_new": "Esta invitación necesita una versión más reciente de Centerstage.",
  "stop.code_not_found":
    "No se encontró ninguna banda con este código para tu cuenta. Comprueba que has iniciado sesión con la cuenta invitada, o pide el mensaje de invitación completo.",
  "stop.code_ambiguous":
    "Varias bandas tienen este código. Pide el mensaje de invitación completo con el enlace.",
  "stop.unknown_host_user": "{host} no tiene ninguna cuenta con este nombre de usuario.",
  "stop.host_refused": "El servidor lo ha rechazado. Comprueba que tu cuenta tenga permiso.",
  "stop.not_found_on_host": "El servidor no lo conoce. Comprueba cómo está escrito.",
  "stop.setup_conflict":
    "Se está configurando otra cosa para esta banda. Termínala o cancélala primero.",
  "stop.member_taken":
    "Este miembro ya está vinculado a otra cuenta en este servidor. Pide a la persona que dirige la banda tu propia invitación.",
  "stop.member_inactive":
    "Este miembro dejó la banda. Pregunta a quien dirige la banda si es un error.",
  "stop.download_too_large":
    "Detenido: la biblioteca de la banda es mucho mayor de lo esperado. En este ordenador no se cambió nada más allá de lo ya copiado.",
  "stop.other":
    "No ha funcionado. Tus datos están a salvo en este ordenador; detalles en Ajustes → Diagnóstico.",
  "stop.wrong_account": "Esta invitación es para {login}, has iniciado sesión como {actual}.",
  "stop.wrong_account.hint": "Inicia sesión con la cuenta invitada.",

  "diag.title": "Diagnóstico",
  "diag.intro":
    "Detalles técnicos para ayudar con problemas. No se muestran contraseñas ni tokens de acceso.",
  "diag.version": "Versión de la app",
  "diag.formats": "Formatos de datos",
  "diag.store": "Almacén de contraseñas",
  "diag.store.os": "Sistema operativo",
  "diag.store.session_only": "No disponible – sesión solo para esta ejecución",
  "diag.store.test": "Servidor de prueba",
  "diag.accounts": "Cuentas",
  "diag.accountItem": "{login} en {host} ({kind})",
  "diag.kind.oauth": "inicio de sesión en el navegador",
  "diag.kind.pat": "token de acceso",
  "diag.serverVersion": "versión del servidor {version}",
  "diag.bands": "Bandas",
  "diag.col.band": "Banda",
  "diag.col.host": "Servidor",
  "diag.col.library": "Biblioteca de la banda",
  "diag.col.lastSync": "Última sincronización",
  "diag.col.lastAttempt": "Último intento",
  "diag.col.problem": "Último problema",
  "diag.col.pending": "Cambios pendientes",
  "diag.col.setup": "Paso de configuración",
  "diag.none": "–",
  "diag.refresh": "Actualizar",
  "diag.failures": "{n} veces seguidas",
  "remove.button": "Quitar…",
  "remove.buttonLabel": "Quitar a «{name}» de la banda…",
  "remove.title": "¿Quitar a «{name}» de la banda?",
  "remove.text": "{login} pierde el acceso a las canciones de la banda en {host}.",
  "remove.keep":
    "«{name}» sigue en la lista como que dejó la banda; sus propias versiones se conservan. No se borra nada.",
  "remove.confirm": "Quitar de la banda",
  "remove.cancel": "Cancelar",
  "remove.done": "«{name}» ya no tiene acceso a la banda.",
  "remove.notSynced": "El cambio llega a la banda con la próxima sincronización.",
};
