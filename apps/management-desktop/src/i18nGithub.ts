// UI strings of the GitHub sign-in and invitations (M4.9b, ADR-0019 §1.2): the device flow
// screen (code in large type, copy and open, countdown, denied / expired / slow network), the
// "invitation pending / expired" marks of the members screen, "Join" on GitHub (the short code
// alone finds nothing until the invitation is accepted) and the links to GitHub's app pages.
// "GitHub" is a product name. Merged into the tables of i18n.ts; every locale is typed against
// the `en` keys. fr/it/es: drafts – native-speaker review required before release (ADR-0016).

export const githubEn = {
  "github.notConfigured":
    "GitHub sign-in is not set up in this version yet. Please use another server for now.",
  "github.intro":
    "GitHub shows you a short code. You type it on GitHub's page and allow Centerstage access.",
  "github.start": "Get a code from GitHub",
  "github.starting": "Asking GitHub for a code…",
  "github.codeLabel": "Your code",
  "github.warning": "Only enter a code that this app is showing you right now.",
  "github.copyOpen": "Copy code and open GitHub",
  "github.copied": "Code copied. Paste it on the GitHub page that opened in your browser.",
  "github.copyFailed": "The code could not be copied. Please type it by hand.",
  "github.page": "Page: {page}",
  "github.expiresIn": "The code works for another {time}.",
  "github.expiredNow": "The code has expired. Cancel and get a new one.",
  "github.slow":
    "If GitHub says you are done but nothing happens here, wait a moment. The connection may be slow; Centerstage keeps trying until the code expires.",
  "github.cancel": "Cancel",
  "github.denied":
    "Access was not allowed on GitHub. Nothing was changed. You can get a new code and try again.",
  "github.expired": "The code expired before it was used. Get a new code and try again.",
  "github.offline":
    "Centerstage cannot reach GitHub (no connection, or too slow). Check the network, then get a new code.",
  "github.manage": "Manage app access",
  "github.manageLabel": "Manage Centerstage's access on {host}",
  "github.install": "Install the app",
  "github.installLabel": "Install the Centerstage app on {host}",
  "github.installHint":
    "Band leaders install the Centerstage app once on their GitHub account, so that it may create and manage band libraries there.",
  "github.invitePending": "Invitation sent, not accepted yet on {host}",
  "github.inviteExpired": "Invitation expired on {host}",
  "github.inviteAgain": "Invite again",
  "github.inviteAgainLabel": "Invite {name} again",
  "github.joinLinkNeeded":
    "On GitHub, a short code finds nothing until you have accepted the invitation. Paste the whole invitation link instead: Centerstage then accepts the invitation for you.",
  "github.joinLink": "Paste the link",
  "stop.not_configured": "GitHub sign-in is not set up in this version yet.",
  "stop.invitation_expired":
    "The invitation has expired. Ask your band leader to invite you again.",
} as const;

export type GithubKey = keyof typeof githubEn;

export const githubDe: Record<GithubKey, string> = {
  "github.notConfigured":
    "Die Anmeldung bei GitHub ist in dieser Version noch nicht eingerichtet. Bitte nutze vorerst einen anderen Server.",
  "github.intro":
    "GitHub zeigt dir einen kurzen Code. Du gibst ihn auf der Seite von GitHub ein und erlaubst Centerstage den Zugriff.",
  "github.start": "Code von GitHub holen",
  "github.starting": "Code wird bei GitHub angefordert…",
  "github.codeLabel": "Dein Code",
  "github.warning": "Gib nur einen Code ein, den diese App dir gerade anzeigt.",
  "github.copyOpen": "Code kopieren und GitHub öffnen",
  "github.copied":
    "Code kopiert. Füge ihn auf der GitHub-Seite ein, die sich im Browser geöffnet hat.",
  "github.copyFailed": "Der Code konnte nicht kopiert werden. Bitte tippe ihn von Hand ein.",
  "github.page": "Seite: {page}",
  "github.expiresIn": "Der Code gilt noch {time}.",
  "github.expiredNow": "Der Code ist abgelaufen. Brich ab und hole einen neuen.",
  "github.slow":
    "Wenn GitHub meldet, dass du fertig bist, hier aber nichts passiert, warte einen Moment. Die Verbindung ist vielleicht langsam; Centerstage versucht es weiter, bis der Code abläuft.",
  "github.cancel": "Abbrechen",
  "github.denied":
    "Der Zugriff wurde bei GitHub nicht erlaubt. Es wurde nichts geändert. Du kannst einen neuen Code holen und es erneut versuchen.",
  "github.expired":
    "Der Code ist abgelaufen, bevor er benutzt wurde. Hole einen neuen Code und versuche es erneut.",
  "github.offline":
    "Centerstage erreicht GitHub nicht (keine Verbindung oder zu langsam). Prüfe das Netzwerk und hole dann einen neuen Code.",
  "github.manage": "App-Zugriff verwalten",
  "github.manageLabel": "Zugriff von Centerstage auf {host} verwalten",
  "github.install": "App installieren",
  "github.installLabel": "Die Centerstage-App auf {host} installieren",
  "github.installHint":
    "Bandleiter installieren die Centerstage-App einmal in ihrem GitHub-Konto, damit sie dort Bandbibliotheken anlegen und verwalten darf.",
  "github.invitePending": "Einladung gesendet, auf {host} noch nicht angenommen",
  "github.inviteExpired": "Einladung auf {host} abgelaufen",
  "github.inviteAgain": "Erneut einladen",
  "github.inviteAgainLabel": "{name} erneut einladen",
  "github.joinLinkNeeded":
    "Bei GitHub findet der kurze Code nichts, solange du die Einladung nicht angenommen hast. Füge stattdessen den ganzen Einladungslink ein: Centerstage nimmt die Einladung dann für dich an.",
  "github.joinLink": "Link einfügen",
  "stop.not_configured": "Die Anmeldung bei GitHub ist in dieser Version noch nicht eingerichtet.",
  "stop.invitation_expired":
    "Die Einladung ist abgelaufen. Bitte deinen Bandleiter, dich erneut einzuladen.",
};

export const githubFr: Record<GithubKey, string> = {
  "github.notConfigured":
    "La connexion à GitHub n’est pas encore configurée dans cette version. Utilisez un autre serveur pour le moment.",
  "github.intro":
    "GitHub vous montre un code court. Vous le saisissez sur la page de GitHub et autorisez l’accès de Centerstage.",
  "github.start": "Obtenir un code de GitHub",
  "github.starting": "Demande d’un code à GitHub…",
  "github.codeLabel": "Votre code",
  "github.warning": "Ne saisissez qu’un code que cette application vous montre en ce moment.",
  "github.copyOpen": "Copier le code et ouvrir GitHub",
  "github.copied":
    "Code copié. Collez-le sur la page GitHub qui s’est ouverte dans votre navigateur.",
  "github.copyFailed": "Le code n’a pas pu être copié. Veuillez le saisir à la main.",
  "github.page": "Page : {page}",
  "github.expiresIn": "Le code est encore valable {time}.",
  "github.expiredNow": "Le code a expiré. Annulez et obtenez-en un nouveau.",
  "github.slow":
    "Si GitHub indique que c’est terminé mais que rien ne se passe ici, patientez un instant. La connexion est peut-être lente ; Centerstage réessaie jusqu’à l’expiration du code.",
  "github.cancel": "Annuler",
  "github.denied":
    "L’accès n’a pas été autorisé sur GitHub. Rien n’a été modifié. Vous pouvez obtenir un nouveau code et réessayer.",
  "github.expired": "Le code a expiré avant d’être utilisé. Obtenez un nouveau code et réessayez.",
  "github.offline":
    "Centerstage ne joint pas GitHub (pas de connexion, ou trop lente). Vérifiez le réseau, puis obtenez un nouveau code.",
  "github.manage": "Gérer l’accès de l’application",
  "github.manageLabel": "Gérer l’accès de Centerstage sur {host}",
  "github.install": "Installer l’application",
  "github.installLabel": "Installer l’application Centerstage sur {host}",
  "github.installHint":
    "Les responsables de groupe installent une fois l’application Centerstage sur leur compte GitHub, afin qu’elle puisse y créer et gérer les bibliothèques de groupe.",
  "github.invitePending": "Invitation envoyée, pas encore acceptée sur {host}",
  "github.inviteExpired": "Invitation expirée sur {host}",
  "github.inviteAgain": "Inviter à nouveau",
  "github.inviteAgainLabel": "Inviter {name} à nouveau",
  "github.joinLinkNeeded":
    "Sur GitHub, le code court ne trouve rien tant que vous n’avez pas accepté l’invitation. Collez plutôt le lien complet de l’invitation : Centerstage accepte alors l’invitation pour vous.",
  "github.joinLink": "Coller le lien",
  "stop.not_configured": "La connexion à GitHub n’est pas encore configurée dans cette version.",
  "stop.invitation_expired":
    "L’invitation a expiré. Demandez au responsable du groupe de vous inviter à nouveau.",
};

export const githubIt: Record<GithubKey, string> = {
  "github.notConfigured":
    "L’accesso a GitHub non è ancora configurato in questa versione. Per ora usa un altro server.",
  "github.intro":
    "GitHub ti mostra un codice breve. Lo inserisci nella pagina di GitHub e consenti l’accesso a Centerstage.",
  "github.start": "Ottieni un codice da GitHub",
  "github.starting": "Richiesta del codice a GitHub…",
  "github.codeLabel": "Il tuo codice",
  "github.warning": "Inserisci solo un codice che questa app ti sta mostrando in questo momento.",
  "github.copyOpen": "Copia il codice e apri GitHub",
  "github.copied": "Codice copiato. Incollalo nella pagina di GitHub aperta nel browser.",
  "github.copyFailed": "Non è stato possibile copiare il codice. Digitalo a mano.",
  "github.page": "Pagina: {page}",
  "github.expiresIn": "Il codice vale ancora {time}.",
  "github.expiredNow": "Il codice è scaduto. Annulla e ottienine uno nuovo.",
  "github.slow":
    "Se GitHub dice che hai finito ma qui non succede nulla, attendi un momento. La connessione potrebbe essere lenta; Centerstage continua a provare finché il codice non scade.",
  "github.cancel": "Annulla",
  "github.denied":
    "L’accesso non è stato consentito su GitHub. Non è cambiato nulla. Puoi ottenere un nuovo codice e riprovare.",
  "github.expired": "Il codice è scaduto prima di essere usato. Ottieni un nuovo codice e riprova.",
  "github.offline":
    "Centerstage non raggiunge GitHub (nessuna connessione o troppo lenta). Controlla la rete, poi ottieni un nuovo codice.",
  "github.manage": "Gestisci l’accesso dell’app",
  "github.manageLabel": "Gestisci l’accesso di Centerstage su {host}",
  "github.install": "Installa l’app",
  "github.installLabel": "Installa l’app Centerstage su {host}",
  "github.installHint":
    "I responsabili della band installano una volta l’app Centerstage nel proprio account GitHub, così può creare e gestire lì le librerie della band.",
  "github.invitePending": "Invito inviato, non ancora accettato su {host}",
  "github.inviteExpired": "Invito scaduto su {host}",
  "github.inviteAgain": "Invita di nuovo",
  "github.inviteAgainLabel": "Invita di nuovo {name}",
  "github.joinLinkNeeded":
    "Su GitHub il codice breve non trova nulla finché non hai accettato l’invito. Incolla invece il link completo dell’invito: Centerstage accetta l’invito per te.",
  "github.joinLink": "Incolla il link",
  "stop.not_configured": "L’accesso a GitHub non è ancora configurato in questa versione.",
  "stop.invitation_expired":
    "L’invito è scaduto. Chiedi al responsabile della band di invitarti di nuovo.",
};

export const githubEs: Record<GithubKey, string> = {
  "github.notConfigured":
    "El inicio de sesión en GitHub aún no está configurado en esta versión. Por ahora usa otro servidor.",
  "github.intro":
    "GitHub te muestra un código corto. Lo escribes en la página de GitHub y permites el acceso de Centerstage.",
  "github.start": "Obtener un código de GitHub",
  "github.starting": "Pidiendo un código a GitHub…",
  "github.codeLabel": "Tu código",
  "github.warning": "Escribe solo un código que esta aplicación te esté mostrando ahora mismo.",
  "github.copyOpen": "Copiar el código y abrir GitHub",
  "github.copied": "Código copiado. Pégalo en la página de GitHub que se abrió en tu navegador.",
  "github.copyFailed": "No se pudo copiar el código. Escríbelo a mano.",
  "github.page": "Página: {page}",
  "github.expiresIn": "El código sigue siendo válido {time}.",
  "github.expiredNow": "El código ha caducado. Cancela y obtén uno nuevo.",
  "github.slow":
    "Si GitHub dice que has terminado pero aquí no pasa nada, espera un momento. La conexión puede ser lenta; Centerstage sigue intentándolo hasta que el código caduque.",
  "github.cancel": "Cancelar",
  "github.denied":
    "No se permitió el acceso en GitHub. No se cambió nada. Puedes obtener un código nuevo e intentarlo de nuevo.",
  "github.expired": "El código caducó antes de usarse. Obtén un código nuevo e inténtalo de nuevo.",
  "github.offline":
    "Centerstage no llega a GitHub (sin conexión o demasiado lenta). Revisa la red y obtén un código nuevo.",
  "github.manage": "Gestionar el acceso de la aplicación",
  "github.manageLabel": "Gestionar el acceso de Centerstage en {host}",
  "github.install": "Instalar la aplicación",
  "github.installLabel": "Instalar la aplicación Centerstage en {host}",
  "github.installHint":
    "Los responsables de la banda instalan una vez la aplicación Centerstage en su cuenta de GitHub, para que pueda crear y gestionar allí las bibliotecas de la banda.",
  "github.invitePending": "Invitación enviada, aún no aceptada en {host}",
  "github.inviteExpired": "Invitación caducada en {host}",
  "github.inviteAgain": "Invitar de nuevo",
  "github.inviteAgainLabel": "Invitar de nuevo a {name}",
  "github.joinLinkNeeded":
    "En GitHub, el código corto no encuentra nada hasta que hayas aceptado la invitación. Pega en su lugar el enlace completo de la invitación: Centerstage acepta la invitación por ti.",
  "github.joinLink": "Pegar el enlace",
  "stop.not_configured": "El inicio de sesión en GitHub aún no está configurado en esta versión.",
  "stop.invitation_expired":
    "La invitación ha caducado. Pide al responsable de la banda que te invite de nuevo.",
};
