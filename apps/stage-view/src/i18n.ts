// Localization layer for the stage view and the local admin page (ADR-0016: en, de, fr, it, es).
// The stage grid is almost text-free; only operator markers need words there (locale = band
// locale from the snapshot, see `stageLocale`). The admin page picks its locale from `?lang=` or
// the browser language.
//
// Every locale table is typed against the `en` keys, so a missing translation fails the type
// check. Stage markers (`paused`, `offline`) must stay very short: they sit in fixed boxes of
// the 1920×1080 layout (checked for every locale by `npm run visual`).

/** UI locales (ADR-0016). Wider than the band locale of the current domain contract (en/de). */
export type Locale = "en" | "de" | "fr" | "it" | "es";

export const LOCALES: readonly Locale[] = ["en", "de", "fr", "it", "es"];

const en = {
  // Stage view markers
  paused: "PAUSED",
  offline: "OFFLINE",

  // Admin: page and sections
  "admin.title": "Centerstage – local admin",
  "admin.status": "Status",
  "admin.shows": "Load show",
  "admin.navigation": "Navigation",
  "admin.goto": "Go to",
  "admin.show": "Show",
  "admin.message": "Last message",

  // Admin: status fields
  "status.connection": "Connection",
  "status.phase": "Phase",
  "status.revision": "Revision",
  "status.set": "Set",
  "status.song": "Song",
  "status.page": "Page",
  "status.blackout": "Blackout",
  "status.footSwitch": "Foot switch",
  "status.recovery": "Recovery",
  "status.pageValue": "{page} / {count}",
  "status.none": "–",
  yes: "yes",
  no: "no",
  "footSwitch.attached": "attached (browser pedal keys ignored)",
  "footSwitch.detached": "not attached",
  "recovery.reason": "Show not restored – please load it again. Reason: {reason}",

  // Connection states
  "connection.connected": "connected",
  "connection.connecting": "connecting…",
  "connection.disconnected": "disconnected – reconnecting",

  // Phases
  "phase.idle": "idle (no show loaded)",
  "phase.prepared": "prepared (show loaded, not started)",
  "phase.live": "live",
  "phase.paused": "paused",
  "phase.ended": "ended",

  // Show list
  "shows.load": "Load",
  "shows.sets": "{count} sets",
  "shows.empty": "No shows on this stage box.",
  "shows.failed": "Could not read the show list.",
  "shows.refresh": "Refresh list",
  "shows.onlyIdle": "A show can only be loaded before it starts or after it ended.",

  // Navigation actions
  "action.start": "Start show",
  "action.prev_page": "◀ Previous page",
  "action.next_page": "Next page ▶",
  "action.prev_song": "◀◀ Previous song",
  "action.next_song": "Next song ▶▶",
  "action.pause": "Pause",
  "action.resume": "Resume",
  "action.blackout_on": "Blackout on",
  "action.blackout_off": "Blackout off",
  "action.end_show": "End show…",
  "action.end_confirm": "Really end the show?",
  "action.end_yes": "Yes, end the show",
  "action.cancel": "Cancel",
  "action.goto": "Go to",
  "action.start_set": "Start set",
  "goto.set": "Set",
  "goto.song": "Song",
  "goto.page": "Page",
  "goto.emptySet": "(empty set)",
  "goto.noShow": "Load a show to choose a position.",
  "goto.blockedBlackout": "Switch blackout off first.",

  // Outcomes
  "outcome.accepted": "Done: {action}.",
  "outcome.duplicate": "Already done earlier: {action}.",
  "reason.boundary": "Not possible: already at the start or end of the show. Nothing changed.",
  "reason.stale":
    "Not done: the position changed at the same moment. Check the screen and try again.",
  "reason.session_mismatch": "Not done: a different show session is active. Check and try again.",
  "reason.invalid": "Not possible right now (show phase or blackout). Nothing changed.",
  "load.ok": "Show loaded.",
  "load.failed": "Could not load the show: {error}",
  "error.busy": "Still waiting for the previous action – try again.",
  "error.internal": "The stage server could not save the change. Nothing changed. ({message})",
  "error.other": "Server message: {message}",
  dropped: "Connection lost before the stage server answered. Check the current position.",
  timeout: "No answer from the stage server. Check the current position.",
} as const;

export type MessageKey = keyof typeof en;

const de: Record<MessageKey, string> = {
  paused: "PAUSE",
  offline: "OFFLINE",

  "admin.title": "Centerstage – lokale Bedienung",
  "admin.status": "Status",
  "admin.shows": "Show laden",
  "admin.navigation": "Navigation",
  "admin.goto": "Springen zu",
  "admin.show": "Show",
  "admin.message": "Letzte Meldung",

  "status.connection": "Verbindung",
  "status.phase": "Phase",
  "status.revision": "Revision",
  "status.set": "Set",
  "status.song": "Song",
  "status.page": "Seite",
  "status.blackout": "Blackout",
  "status.footSwitch": "Fußschalter",
  "status.recovery": "Wiederherstellung",
  "status.pageValue": "{page} / {count}",
  "status.none": "–",
  yes: "ja",
  no: "nein",
  "footSwitch.attached": "angeschlossen (Pedaltasten im Browser werden ignoriert)",
  "footSwitch.detached": "nicht angeschlossen",
  "recovery.reason": "Show nicht wiederhergestellt – bitte neu laden. Grund: {reason}",

  "connection.connected": "verbunden",
  "connection.connecting": "verbinde…",
  "connection.disconnected": "getrennt – verbinde neu",

  "phase.idle": "bereit (keine Show geladen)",
  "phase.prepared": "vorbereitet (Show geladen, nicht gestartet)",
  "phase.live": "live",
  "phase.paused": "pausiert",
  "phase.ended": "beendet",

  "shows.load": "Laden",
  "shows.sets": "{count} Sets",
  "shows.empty": "Keine Shows auf dieser Stage-Box.",
  "shows.failed": "Die Showliste konnte nicht gelesen werden.",
  "shows.refresh": "Liste aktualisieren",
  "shows.onlyIdle": "Eine Show kann nur vor dem Start oder nach dem Ende geladen werden.",

  "action.start": "Show starten",
  "action.prev_page": "◀ Vorige Seite",
  "action.next_page": "Nächste Seite ▶",
  "action.prev_song": "◀◀ Voriger Song",
  "action.next_song": "Nächster Song ▶▶",
  "action.pause": "Pause",
  "action.resume": "Fortsetzen",
  "action.blackout_on": "Blackout an",
  "action.blackout_off": "Blackout aus",
  "action.end_show": "Show beenden…",
  "action.end_confirm": "Show wirklich beenden?",
  "action.end_yes": "Ja, Show beenden",
  "action.cancel": "Abbrechen",
  "action.goto": "Springen",
  "action.start_set": "Set starten",
  "goto.set": "Set",
  "goto.song": "Song",
  "goto.page": "Seite",
  "goto.emptySet": "(leeres Set)",
  "goto.noShow": "Show laden, um eine Position zu wählen.",
  "goto.blockedBlackout": "Zuerst Blackout ausschalten.",

  "outcome.accepted": "Erledigt: {action}.",
  "outcome.duplicate": "Bereits vorher erledigt: {action}.",
  "reason.boundary": "Nicht möglich: schon am Anfang oder Ende der Show. Nichts geändert.",
  "reason.stale":
    "Nicht ausgeführt: die Position hat sich gleichzeitig geändert. Bildschirm prüfen und erneut versuchen.",
  "reason.session_mismatch":
    "Nicht ausgeführt: eine andere Show-Sitzung ist aktiv. Prüfen und erneut versuchen.",
  "reason.invalid": "Gerade nicht möglich (Show-Phase oder Blackout). Nichts geändert.",
  "load.ok": "Show geladen.",
  "load.failed": "Show konnte nicht geladen werden: {error}",
  "error.busy": "Die vorige Aktion ist noch nicht bestätigt – bitte erneut versuchen.",
  "error.internal":
    "Der Stage-Server konnte die Änderung nicht speichern. Nichts geändert. ({message})",
  "error.other": "Server-Meldung: {message}",
  dropped: "Verbindung vor der Antwort des Stage-Servers verloren. Aktuelle Position prüfen.",
  timeout: "Keine Antwort vom Stage-Server. Aktuelle Position prüfen.",
};

// fr: draft – native-speaker review required before release (ADR-0016).
const fr: Record<MessageKey, string> = {
  paused: "PAUSE",
  offline: "HORS LIGNE",

  "admin.title": "Centerstage – commande locale",
  "admin.status": "État",
  "admin.shows": "Charger un concert",
  "admin.navigation": "Navigation",
  "admin.goto": "Aller à",
  "admin.show": "Concert",
  "admin.message": "Dernier message",

  "status.connection": "Connexion",
  "status.phase": "Phase",
  "status.revision": "Révision",
  "status.set": "Set",
  "status.song": "Morceau",
  "status.page": "Page",
  "status.blackout": "Écran noir",
  "status.footSwitch": "Pédalier",
  "status.recovery": "Restauration",
  "status.pageValue": "{page} / {count}",
  "status.none": "–",
  yes: "oui",
  no: "non",
  "footSwitch.attached": "branché (touches de pédale du navigateur ignorées)",
  "footSwitch.detached": "non branché",
  "recovery.reason": "Concert non restauré – veuillez le recharger. Raison : {reason}",

  "connection.connected": "connecté",
  "connection.connecting": "connexion…",
  "connection.disconnected": "déconnecté – reconnexion",

  "phase.idle": "en attente (aucun concert chargé)",
  "phase.prepared": "prêt (concert chargé, pas commencé)",
  "phase.live": "en direct",
  "phase.paused": "en pause",
  "phase.ended": "terminé",

  "shows.load": "Charger",
  "shows.sets": "{count} sets",
  "shows.empty": "Aucun concert sur ce boîtier de scène.",
  "shows.failed": "Impossible de lire la liste des concerts.",
  "shows.refresh": "Actualiser la liste",
  "shows.onlyIdle": "Un concert ne peut être chargé qu’avant son début ou après sa fin.",

  "action.start": "Démarrer le concert",
  "action.prev_page": "◀ Page précédente",
  "action.next_page": "Page suivante ▶",
  "action.prev_song": "◀◀ Morceau précédent",
  "action.next_song": "Morceau suivant ▶▶",
  "action.pause": "Pause",
  "action.resume": "Reprendre",
  "action.blackout_on": "Activer l’écran noir",
  "action.blackout_off": "Désactiver l’écran noir",
  "action.end_show": "Terminer le concert…",
  "action.end_confirm": "Vraiment terminer le concert ?",
  "action.end_yes": "Oui, terminer le concert",
  "action.cancel": "Annuler",
  "action.goto": "Aller",
  "action.start_set": "Démarrer le set",
  "goto.set": "Set",
  "goto.song": "Morceau",
  "goto.page": "Page",
  "goto.emptySet": "(set vide)",
  "goto.noShow": "Chargez un concert pour choisir une position.",
  "goto.blockedBlackout": "Désactivez d’abord l’écran noir.",

  "outcome.accepted": "Fait : {action}.",
  "outcome.duplicate": "Déjà fait : {action}.",
  "reason.boundary": "Impossible : déjà au début ou à la fin du concert. Rien n’a changé.",
  "reason.stale":
    "Non exécuté : la position a changé au même moment. Vérifiez l’écran et réessayez.",
  "reason.session_mismatch":
    "Non exécuté : une autre session de concert est active. Vérifiez et réessayez.",
  "reason.invalid": "Impossible pour le moment (phase du concert ou écran noir). Rien n’a changé.",
  "load.ok": "Concert chargé.",
  "load.failed": "Impossible de charger le concert : {error}",
  "error.busy": "L’action précédente attend encore une réponse – réessayez.",
  "error.internal":
    "Le serveur de scène n’a pas pu enregistrer la modification. Rien n’a changé. ({message})",
  "error.other": "Message du serveur : {message}",
  dropped: "Connexion perdue avant la réponse du serveur de scène. Vérifiez la position actuelle.",
  timeout: "Pas de réponse du serveur de scène. Vérifiez la position actuelle.",
};

// it: draft – native-speaker review required before release (ADR-0016).
const it: Record<MessageKey, string> = {
  paused: "PAUSA",
  offline: "OFFLINE",

  "admin.title": "Centerstage – comando locale",
  "admin.status": "Stato",
  "admin.shows": "Carica concerto",
  "admin.navigation": "Navigazione",
  "admin.goto": "Vai a",
  "admin.show": "Concerto",
  "admin.message": "Ultimo messaggio",

  "status.connection": "Connessione",
  "status.phase": "Fase",
  "status.revision": "Revisione",
  "status.set": "Set",
  "status.song": "Brano",
  "status.page": "Pagina",
  "status.blackout": "Schermo nero",
  "status.footSwitch": "Pedaliera",
  "status.recovery": "Ripristino",
  "status.pageValue": "{page} / {count}",
  "status.none": "–",
  yes: "sì",
  no: "no",
  "footSwitch.attached": "collegata (tasti pedale del browser ignorati)",
  "footSwitch.detached": "non collegata",
  "recovery.reason": "Concerto non ripristinato – ricaricalo. Motivo: {reason}",

  "connection.connected": "connesso",
  "connection.connecting": "connessione…",
  "connection.disconnected": "disconnesso – riconnessione",

  "phase.idle": "in attesa (nessun concerto caricato)",
  "phase.prepared": "pronto (concerto caricato, non iniziato)",
  "phase.live": "dal vivo",
  "phase.paused": "in pausa",
  "phase.ended": "terminato",

  "shows.load": "Carica",
  "shows.sets": "{count} set",
  "shows.empty": "Nessun concerto su questo box di palco.",
  "shows.failed": "Impossibile leggere l’elenco dei concerti.",
  "shows.refresh": "Aggiorna elenco",
  "shows.onlyIdle": "Un concerto si può caricare solo prima dell’inizio o dopo la fine.",

  "action.start": "Avvia concerto",
  "action.prev_page": "◀ Pagina precedente",
  "action.next_page": "Pagina successiva ▶",
  "action.prev_song": "◀◀ Brano precedente",
  "action.next_song": "Brano successivo ▶▶",
  "action.pause": "Pausa",
  "action.resume": "Riprendi",
  "action.blackout_on": "Attiva schermo nero",
  "action.blackout_off": "Disattiva schermo nero",
  "action.end_show": "Termina concerto…",
  "action.end_confirm": "Terminare davvero il concerto?",
  "action.end_yes": "Sì, termina il concerto",
  "action.cancel": "Annulla",
  "action.goto": "Vai",
  "action.start_set": "Avvia set",
  "goto.set": "Set",
  "goto.song": "Brano",
  "goto.page": "Pagina",
  "goto.emptySet": "(set vuoto)",
  "goto.noShow": "Carica un concerto per scegliere una posizione.",
  "goto.blockedBlackout": "Prima disattiva lo schermo nero.",

  "outcome.accepted": "Fatto: {action}.",
  "outcome.duplicate": "Già fatto prima: {action}.",
  "reason.boundary": "Non possibile: già all’inizio o alla fine del concerto. Nessuna modifica.",
  "reason.stale":
    "Non eseguito: la posizione è cambiata nello stesso momento. Controlla lo schermo e riprova.",
  "reason.session_mismatch":
    "Non eseguito: è attiva un’altra sessione di concerto. Controlla e riprova.",
  "reason.invalid": "Non possibile ora (fase del concerto o schermo nero). Nessuna modifica.",
  "load.ok": "Concerto caricato.",
  "load.failed": "Impossibile caricare il concerto: {error}",
  "error.busy": "L’azione precedente attende ancora conferma – riprova.",
  "error.internal":
    "Il server di palco non ha potuto salvare la modifica. Nessuna modifica. ({message})",
  "error.other": "Messaggio del server: {message}",
  dropped:
    "Connessione persa prima della risposta del server di palco. Controlla la posizione attuale.",
  timeout: "Nessuna risposta dal server di palco. Controlla la posizione attuale.",
};

// es: draft – native-speaker review required before release (ADR-0016).
const es: Record<MessageKey, string> = {
  paused: "PAUSA",
  offline: "SIN CONEXIÓN",

  "admin.title": "Centerstage – control local",
  "admin.status": "Estado",
  "admin.shows": "Cargar concierto",
  "admin.navigation": "Navegación",
  "admin.goto": "Ir a",
  "admin.show": "Concierto",
  "admin.message": "Último mensaje",

  "status.connection": "Conexión",
  "status.phase": "Fase",
  "status.revision": "Revisión",
  "status.set": "Set",
  "status.song": "Canción",
  "status.page": "Página",
  "status.blackout": "Pantalla negra",
  "status.footSwitch": "Pedal",
  "status.recovery": "Recuperación",
  "status.pageValue": "{page} / {count}",
  "status.none": "–",
  yes: "sí",
  no: "no",
  "footSwitch.attached": "conectado (teclas de pedal del navegador ignoradas)",
  "footSwitch.detached": "no conectado",
  "recovery.reason": "Concierto no restaurado – vuelve a cargarlo. Motivo: {reason}",

  "connection.connected": "conectado",
  "connection.connecting": "conectando…",
  "connection.disconnected": "desconectado – reconectando",

  "phase.idle": "en espera (ningún concierto cargado)",
  "phase.prepared": "preparado (concierto cargado, sin empezar)",
  "phase.live": "en directo",
  "phase.paused": "en pausa",
  "phase.ended": "terminado",

  "shows.load": "Cargar",
  "shows.sets": "{count} sets",
  "shows.empty": "No hay conciertos en este equipo de escenario.",
  "shows.failed": "No se ha podido leer la lista de conciertos.",
  "shows.refresh": "Actualizar lista",
  "shows.onlyIdle": "Un concierto solo se puede cargar antes de empezar o después de terminar.",

  "action.start": "Empezar concierto",
  "action.prev_page": "◀ Página anterior",
  "action.next_page": "Página siguiente ▶",
  "action.prev_song": "◀◀ Canción anterior",
  "action.next_song": "Canción siguiente ▶▶",
  "action.pause": "Pausa",
  "action.resume": "Reanudar",
  "action.blackout_on": "Activar pantalla negra",
  "action.blackout_off": "Desactivar pantalla negra",
  "action.end_show": "Terminar concierto…",
  "action.end_confirm": "¿Terminar el concierto de verdad?",
  "action.end_yes": "Sí, terminar el concierto",
  "action.cancel": "Cancelar",
  "action.goto": "Ir",
  "action.start_set": "Empezar set",
  "goto.set": "Set",
  "goto.song": "Canción",
  "goto.page": "Página",
  "goto.emptySet": "(set vacío)",
  "goto.noShow": "Carga un concierto para elegir una posición.",
  "goto.blockedBlackout": "Primero desactiva la pantalla negra.",

  "outcome.accepted": "Hecho: {action}.",
  "outcome.duplicate": "Ya hecho antes: {action}.",
  "reason.boundary":
    "No es posible: ya está al principio o al final del concierto. Nada ha cambiado.",
  "reason.stale":
    "No realizado: la posición cambió en ese mismo momento. Revisa la pantalla e inténtalo de nuevo.",
  "reason.session_mismatch":
    "No realizado: hay otra sesión de concierto activa. Revísalo e inténtalo de nuevo.",
  "reason.invalid": "No es posible ahora (fase del concierto o pantalla negra). Nada ha cambiado.",
  "load.ok": "Concierto cargado.",
  "load.failed": "No se ha podido cargar el concierto: {error}",
  "error.busy": "La acción anterior aún espera respuesta – inténtalo de nuevo.",
  "error.internal":
    "El servidor de escenario no pudo guardar el cambio. Nada ha cambiado. ({message})",
  "error.other": "Mensaje del servidor: {message}",
  dropped:
    "Conexión perdida antes de la respuesta del servidor de escenario. Revisa la posición actual.",
  timeout: "Sin respuesta del servidor de escenario. Revisa la posición actual.",
};

export const MESSAGES: Record<Locale, Record<MessageKey, string>> = { en, de, fr, it, es };

/** The message `key` in `locale`; `{name}` placeholders are replaced from `params`. */
export function t(
  locale: Locale,
  key: MessageKey,
  params?: Record<string, string | number>,
): string {
  const text = MESSAGES[locale][key];
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (m, name: string) =>
    name in params ? String(params[name]) : m,
  );
}

/** `value` if it is one of the UI locales, else `null`. */
export function asLocale(value: string | null | undefined): Locale | null {
  return (LOCALES as readonly string[]).includes(value ?? "") ? (value as Locale) : null;
}

/**
 * Locale of the stage markers: the band locale from the snapshot if it is a UI locale, else
 * English. Accepts fr/it/es already, before the domain contract offers them as band locales.
 */
export function stageLocale(bandLocale: string | null | undefined): Locale {
  return asLocale(bandLocale) ?? "en";
}

/**
 * Admin page locale: `?lang=<locale>` wins; else the first browser language if it is a UI
 * locale (`fr-CH` → `fr`); otherwise English.
 */
export function pickLocale(query: string | null, languages: readonly string[]): Locale {
  const chosen = asLocale(query);
  if (chosen) return chosen;
  return asLocale(languages[0]?.toLowerCase().split(/[-_]/)[0]) ?? "en";
}
