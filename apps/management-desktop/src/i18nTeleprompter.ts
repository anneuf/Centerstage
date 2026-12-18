// UI strings of the desktop teleprompter (M3.7c, ADR-0014 M3.7c amendment): the main window's
// entries (top bar, "Start teleprompter" on a show, the replace confirmation) and the
// teleprompter window (controls, hints, idle and recovery screens, the library check, closing a
// show), plus the song editor's "Export as ChordPro…" per arrangement (owner 2026-12-11); M3.7d: the
// song list (GO TO / START SET), END SHOW and the compact banners; M3.7e: "Show ended".
// Merged into the tables of i18n.ts. Every locale is typed against the `en` keys. fr/it/es:
// drafts – native-speaker review required before release (ADR-0016).

export const teleprompterEn = {
  // Main window
  "tp.menu": "Teleprompter",
  "tp.menuLabel": "Open the teleprompter window of this band",
  "tp.start": "Start teleprompter",
  "tp.startLabel": "Start “{show}” in the teleprompter",
  "tp.starting": "Opening the teleprompter…",
  "tp.started": "“{show}” is open in the teleprompter window.",
  "tp.continued": "The teleprompter window shows “{show}” where it was.",
  "tp.windowOpen": "The teleprompter window is open.",
  "tp.notLoadable":
    "“{show}” cannot be opened in the teleprompter: the stage would refuse it too. The stage check below says what to fix.",
  "error.show_not_loadable": "The show cannot be opened: the stage would refuse it too.",
  "tp.confirm.titleOther": "Replace the show in the teleprompter?",
  "tp.confirm.titleSame": "This show is already open",
  "tp.confirm.other":
    "“{current}” is {phase} in the teleprompter. Opening “{show}” ends it there; its position is not kept.",
  "tp.confirm.same":
    "“{show}” is {phase} in the teleprompter. Continue where it is, or start again from its first page?",
  "tp.confirm.open": "Open “{show}”",
  "tp.confirm.continue": "Continue where it is",
  "tp.confirm.restart": "Start from the first page",
  "tp.confirm.cancel": "Cancel",

  // Phases (in sentences and the status line)
  "tp.phase.idle": "no show open",
  "tp.phase.prepared": "ready",
  "tp.phase.live": "running",
  "tp.phase.paused": "paused",
  "tp.phase.ended": "ended",

  // Teleprompter window: controls
  "tp.title": "Teleprompter",
  "tp.controls": "Teleprompter controls",
  "tp.prevSong": "Song",
  "tp.prevSongLabel": "Previous song",
  "tp.prevPage": "Page",
  "tp.prevPageLabel": "Previous page",
  "tp.nextPage": "Page",
  "tp.nextPageLabel": "Next page",
  "tp.nextSong": "Song",
  "tp.nextSongLabel": "Next song",
  "tp.pause": "Pause",
  "tp.resume": "Resume",
  "tp.blackout": "Blackout",
  "tp.blackoutOff": "Screen on",
  "tp.fullscreen": "Fullscreen",
  "tp.fullscreenExit": "Exit fullscreen",
  "tp.fullscreenLabel": "Fullscreen on or off (F11)",
  "tp.closeShow": "Close show…",
  "tp.status": "{show} · {phase}",
  "tp.blackoutStatus": "Screen dark",
  "tp.keys":
    "PageDown or →: next page · PageUp or ←: previous page · hold the key for the next or previous song",

  // Hints after a step
  "tp.hint.lastPage": "Last page of the show",
  "tp.hint.firstPage": "First page of the show",
  "tp.hint.paused": "Paused – choose Resume to go on",
  "tp.hint.invalid": "Not possible right now",
  "tp.hint.stale": "The position changed meanwhile – try again",
  "tp.hint.failed": "The step was not saved. Try again.",

  // Idle and recovery
  "tp.loading": "Loading…",
  "tp.idle.title": "No show is open",
  "tp.idle.text": "Choose a show to open it in the teleprompter. It starts on its first page.",
  "tp.idle.noShows":
    "This band has no shows yet. Create one under Sets & Shows in the main window.",
  "tp.idle.open": "Open",
  "tp.idle.openLabel": "Open “{show}” in the teleprompter",
  "tp.recovery.title": "The last show could not be restored",
  "tp.recovery.snapshot_missing": "Its saved copy on this computer is missing.",
  "tp.recovery.snapshot_invalid": "Its saved copy on this computer is damaged.",
  "tp.recovery.state_invalid": "The saved position cannot be read.",
  "tp.recovery.other": "It cannot be used ({code}).",
  "tp.recovery.text":
    "Nothing was changed. Open the show again (it starts on its first page) or choose another one.",

  // The library check (on start, when the window gets the focus)
  "tp.changed.text":
    "“{show}” was changed in the library. The teleprompter still shows the version it opened ({version}).",
  "tp.changed.reload": "Load the new version",
  "tp.changed.later": "Not now",
  "tp.changed.short": "New version…",
  "tp.changed.shortLabel": "A newer version of the show is in the library: load it",
  "tp.notLoadableNow":
    "“{show}” in the library cannot be loaded now (the stage would refuse it). The teleprompter keeps the version it has open.",
  "tp.deleted":
    "“{show}” was deleted from the library. The teleprompter keeps the version it has open; close the show when you no longer need it.",
  "tp.reloaded": "The new version is open.",
  "tp.reloadedMoved":
    "The new version is open. The song or page was no longer there, so the position moved to the nearest page.",
  "tp.reloadSame": "The library has no other version: nothing changed.",
  "tp.adjusted": "The saved position was no longer valid and moved to the nearest page.",
  "tp.assets.intro": "Some files of this show cannot be shown; their pages show a placeholder:",
  "tp.assets.missing": "File {hash} is missing.",
  "tp.assets.damaged": "File {hash} is damaged.",
  "tp.assets.unreadable": "File {hash} cannot be read.",
  "tp.dismiss": "Hide",
  "tp.details": "Details",
  "tp.detailsHide": "Less",
  "tp.changed.summary": "A newer version of “{show}” is in the library.",
  "tp.notLoadable.summary": "The library version of “{show}” cannot be loaded; the open one stays.",
  "tp.deleted.summary": "“{show}” was deleted from the library; the open version stays.",
  "tp.assets.summary": "{count} files of this show cannot be shown.",
  "tp.assets.summaryOne": "1 file of this show cannot be shown.",

  // Song list (GO TO / START SET) and END SHOW (M3.7d)
  "tp.songs": "Songs…",
  "tp.songsLabel": "Go to a song or start a set",
  "tp.goto.title": "Go to a song",
  "tp.goto.intro": "Choose a song to show its first page. The current song is marked.",
  "tp.goto.blackout": "The screen is dark. Turn it on first, then choose a song.",
  "tp.goto.setFallback": "Set {number}",
  "tp.goto.startSet": "Start this set",
  "tp.goto.startSetLabel": "Start “{set}” from its first song",
  "tp.goto.songLabel": "Go to {number}. “{song}” ({set})",
  "tp.goto.current": "now",
  "tp.goto.emptySet": "No songs (empty page)",
  "tp.goto.close": "Close",
  "tp.endShow": "End show…",
  "tp.end.title": "End the show?",
  "tp.end.text":
    "“{show}” ends here and page steps stop. It stays open in the teleprompter; to play it again, open it again.",
  "tp.end.confirm": "End show",
  "tp.end.cancel": "Cancel",
  "tp.hint.blackout": "The screen is dark – turn it on first",
  "tp.hint.ended": "The show has ended",
  "tp.ended.title": "Show ended",
  "tp.ended.text":
    "“{show}” has ended. Close the show to open it or another one again; the library keeps it.",

  // Closing the show
  "tp.close.title": "Close the show?",
  "tp.close.text":
    "The teleprompter forgets “{show}” and its position. The show stays in the library.",
  "tp.close.confirm": "Close show",
  "tp.close.cancel": "Cancel",
  "tp.closed": "The show was closed.",
  "tp.opened": "“{show}” is open. The first Next starts it.",

  // Song editor (owner 2026-12-11): ChordPro export per arrangement
  "arrangements.exportChordProLabel": "Export “{name}” as ChordPro…",
} as const;

export type TeleprompterKey = keyof typeof teleprompterEn;

export const teleprompterDe: Record<TeleprompterKey, string> = {
  "tp.menu": "Teleprompter",
  "tp.menuLabel": "Teleprompter-Fenster dieser Band öffnen",
  "tp.start": "Teleprompter starten",
  "tp.startLabel": "„{show}“ im Teleprompter starten",
  "tp.starting": "Teleprompter wird geöffnet…",
  "tp.started": "„{show}“ ist im Teleprompter-Fenster geöffnet.",
  "tp.continued": "Das Teleprompter-Fenster zeigt „{show}“ an der bisherigen Stelle.",
  "tp.windowOpen": "Das Teleprompter-Fenster ist geöffnet.",
  "tp.notLoadable":
    "„{show}“ kann nicht im Teleprompter geöffnet werden: Auch die Bühne würde sie ablehnen. Die Bühnenprüfung unten zeigt, was zu korrigieren ist.",
  "error.show_not_loadable":
    "Die Show kann nicht geöffnet werden: Auch die Bühne würde sie ablehnen.",
  "tp.confirm.titleOther": "Show im Teleprompter ersetzen?",
  "tp.confirm.titleSame": "Diese Show ist schon geöffnet",
  "tp.confirm.other":
    "„{current}“ ist im Teleprompter {phase}. Wenn du „{show}“ öffnest, endet sie dort; ihre Position bleibt nicht erhalten.",
  "tp.confirm.same":
    "„{show}“ ist im Teleprompter {phase}. An der bisherigen Stelle weitermachen oder neu ab der ersten Seite beginnen?",
  "tp.confirm.open": "„{show}“ öffnen",
  "tp.confirm.continue": "An der Stelle weitermachen",
  "tp.confirm.restart": "Ab der ersten Seite beginnen",
  "tp.confirm.cancel": "Abbrechen",

  "tp.phase.idle": "keine Show geöffnet",
  "tp.phase.prepared": "bereit",
  "tp.phase.live": "läuft",
  "tp.phase.paused": "pausiert",
  "tp.phase.ended": "beendet",

  "tp.title": "Teleprompter",
  "tp.controls": "Teleprompter-Steuerung",
  "tp.prevSong": "Song",
  "tp.prevSongLabel": "Vorheriger Song",
  "tp.prevPage": "Seite",
  "tp.prevPageLabel": "Vorherige Seite",
  "tp.nextPage": "Seite",
  "tp.nextPageLabel": "Nächste Seite",
  "tp.nextSong": "Song",
  "tp.nextSongLabel": "Nächster Song",
  "tp.pause": "Pause",
  "tp.resume": "Weiter",
  "tp.blackout": "Schwarz",
  "tp.blackoutOff": "Bild an",
  "tp.fullscreen": "Vollbild",
  "tp.fullscreenExit": "Vollbild beenden",
  "tp.fullscreenLabel": "Vollbild ein oder aus (F11)",
  "tp.closeShow": "Show schließen…",
  "tp.status": "{show} · {phase}",
  "tp.blackoutStatus": "Bild schwarz",
  "tp.keys":
    "Bild ab oder →: nächste Seite · Bild auf oder ←: vorherige Seite · Taste halten für den nächsten oder vorherigen Song",

  "tp.hint.lastPage": "Letzte Seite der Show",
  "tp.hint.firstPage": "Erste Seite der Show",
  "tp.hint.paused": "Pausiert – mit „Weiter“ geht es weiter",
  "tp.hint.invalid": "Gerade nicht möglich",
  "tp.hint.stale": "Die Position hat sich inzwischen geändert – bitte noch einmal",
  "tp.hint.failed": "Der Schritt wurde nicht gespeichert. Bitte noch einmal.",

  "tp.loading": "Wird geladen…",
  "tp.idle.title": "Keine Show geöffnet",
  "tp.idle.text":
    "Wähle eine Show, um sie im Teleprompter zu öffnen. Sie beginnt auf ihrer ersten Seite.",
  "tp.idle.noShows":
    "Diese Band hat noch keine Shows. Lege eine unter „Sets & Shows“ im Hauptfenster an.",
  "tp.idle.open": "Öffnen",
  "tp.idle.openLabel": "„{show}“ im Teleprompter öffnen",
  "tp.recovery.title": "Die letzte Show konnte nicht wiederhergestellt werden",
  "tp.recovery.snapshot_missing": "Ihre gespeicherte Kopie auf diesem Computer fehlt.",
  "tp.recovery.snapshot_invalid": "Ihre gespeicherte Kopie auf diesem Computer ist beschädigt.",
  "tp.recovery.state_invalid": "Die gespeicherte Position kann nicht gelesen werden.",
  "tp.recovery.other": "Sie kann nicht verwendet werden ({code}).",
  "tp.recovery.text":
    "Es wurde nichts geändert. Öffne die Show noch einmal (sie beginnt auf ihrer ersten Seite) oder wähle eine andere.",

  "tp.changed.text":
    "„{show}“ wurde in der Bibliothek geändert. Der Teleprompter zeigt weiter die Fassung, die er geöffnet hat ({version}).",
  "tp.changed.reload": "Neue Fassung laden",
  "tp.changed.later": "Jetzt nicht",
  "tp.changed.short": "Neue Fassung…",
  "tp.changed.shortLabel": "In der Bibliothek gibt es eine neuere Fassung der Show: laden",
  "tp.notLoadableNow":
    "„{show}“ kann aus der Bibliothek gerade nicht geladen werden (die Bühne würde sie ablehnen). Der Teleprompter behält die geöffnete Fassung.",
  "tp.deleted":
    "„{show}“ wurde aus der Bibliothek gelöscht. Der Teleprompter behält die geöffnete Fassung; schließe die Show, wenn du sie nicht mehr brauchst.",
  "tp.reloaded": "Die neue Fassung ist geöffnet.",
  "tp.reloadedMoved":
    "Die neue Fassung ist geöffnet. Der Song oder die Seite war nicht mehr da, deshalb steht die Position jetzt auf der nächstgelegenen Seite.",
  "tp.reloadSame": "Die Bibliothek hat keine andere Fassung: Es hat sich nichts geändert.",
  "tp.adjusted":
    "Die gespeicherte Position war nicht mehr gültig und steht jetzt auf der nächstgelegenen Seite.",
  "tp.assets.intro":
    "Einige Dateien dieser Show können nicht angezeigt werden; ihre Seiten zeigen einen Platzhalter:",
  "tp.assets.missing": "Datei {hash} fehlt.",
  "tp.assets.damaged": "Datei {hash} ist beschädigt.",
  "tp.assets.unreadable": "Datei {hash} kann nicht gelesen werden.",
  "tp.dismiss": "Ausblenden",
  "tp.details": "Details",
  "tp.detailsHide": "Weniger",
  "tp.changed.summary": "In der Bibliothek gibt es eine neuere Fassung von „{show}“.",
  "tp.notLoadable.summary":
    "Die Fassung von „{show}“ in der Bibliothek lässt sich nicht laden; die geöffnete bleibt.",
  "tp.deleted.summary": "„{show}“ wurde aus der Bibliothek gelöscht; die geöffnete Fassung bleibt.",
  "tp.assets.summary": "{count} Dateien dieser Show können nicht angezeigt werden.",
  "tp.assets.summaryOne": "1 Datei dieser Show kann nicht angezeigt werden.",

  // Song list (GO TO / START SET) and END SHOW (M3.7d)
  "tp.songs": "Songs…",
  "tp.songsLabel": "Zu einem Song springen oder ein Set starten",
  "tp.goto.title": "Zu einem Song springen",
  "tp.goto.intro":
    "Wähle einen Song, um seine erste Seite zu zeigen. Der aktuelle Song ist markiert.",
  "tp.goto.blackout": "Der Bildschirm ist dunkel. Schalte ihn zuerst ein, dann wähle einen Song.",
  "tp.goto.setFallback": "Set {number}",
  "tp.goto.startSet": "Dieses Set starten",
  "tp.goto.startSetLabel": "„{set}“ ab dem ersten Song starten",
  "tp.goto.songLabel": "Zu {number}. „{song}“ springen ({set})",
  "tp.goto.current": "jetzt",
  "tp.goto.emptySet": "Keine Songs (leere Seite)",
  "tp.goto.close": "Schließen",
  "tp.endShow": "Show beenden…",
  "tp.end.title": "Show beenden?",
  "tp.end.text":
    "„{show}“ endet hier, Seitenschritte sind dann nicht mehr möglich. Sie bleibt im Teleprompter geöffnet; um sie erneut zu spielen, öffne sie neu.",
  "tp.end.confirm": "Show beenden",
  "tp.end.cancel": "Abbrechen",
  "tp.hint.blackout": "Der Bildschirm ist dunkel – zuerst einschalten",
  "tp.hint.ended": "Die Show ist beendet",
  "tp.ended.title": "Show beendet",
  "tp.ended.text":
    "„{show}“ ist beendet. Schließe die Show, um sie oder eine andere neu zu öffnen; die Bibliothek behält sie.",

  "tp.close.title": "Show schließen?",
  "tp.close.text":
    "Der Teleprompter vergisst „{show}“ und die Position. Die Show bleibt in der Bibliothek.",
  "tp.close.confirm": "Show schließen",
  "tp.close.cancel": "Abbrechen",
  "tp.closed": "Die Show wurde geschlossen.",
  "tp.opened": "„{show}“ ist geöffnet. Das erste „Weiter“ startet sie.",

  "arrangements.exportChordProLabel": "„{name}“ als ChordPro exportieren…",
};

export const teleprompterFr: Record<TeleprompterKey, string> = {
  // DRAFT – native-speaker review required before release (ADR-0016).
  "tp.menu": "Téléprompteur",
  "tp.menuLabel": "Ouvrir la fenêtre du téléprompteur de ce groupe",
  "tp.start": "Démarrer le téléprompteur",
  "tp.startLabel": "Démarrer « {show} » dans le téléprompteur",
  "tp.starting": "Ouverture du téléprompteur…",
  "tp.started": "« {show} » est ouvert dans la fenêtre du téléprompteur.",
  "tp.continued": "La fenêtre du téléprompteur montre « {show} » là où il en était.",
  "tp.windowOpen": "La fenêtre du téléprompteur est ouverte.",
  "tp.notLoadable":
    "« {show} » ne peut pas être ouvert dans le téléprompteur : la scène le refuserait aussi. La vérification ci-dessous indique ce qu’il faut corriger.",
  "error.show_not_loadable": "Le concert ne peut pas être ouvert : la scène le refuserait aussi.",
  "tp.confirm.titleOther": "Remplacer le concert dans le téléprompteur ?",
  "tp.confirm.titleSame": "Ce concert est déjà ouvert",
  "tp.confirm.other":
    "« {current} » est {phase} dans le téléprompteur. Ouvrir « {show} » le termine ; sa position n’est pas conservée.",
  "tp.confirm.same":
    "« {show} » est {phase} dans le téléprompteur. Continuer là où il en est, ou recommencer à la première page ?",
  "tp.confirm.open": "Ouvrir « {show} »",
  "tp.confirm.continue": "Continuer là où il en est",
  "tp.confirm.restart": "Recommencer à la première page",
  "tp.confirm.cancel": "Annuler",

  "tp.phase.idle": "aucun concert ouvert",
  "tp.phase.prepared": "prêt",
  "tp.phase.live": "en cours",
  "tp.phase.paused": "en pause",
  "tp.phase.ended": "terminé",

  "tp.title": "Téléprompteur",
  "tp.controls": "Commandes du téléprompteur",
  "tp.prevSong": "Morceau",
  "tp.prevSongLabel": "Morceau précédent",
  "tp.prevPage": "Page",
  "tp.prevPageLabel": "Page précédente",
  "tp.nextPage": "Page",
  "tp.nextPageLabel": "Page suivante",
  "tp.nextSong": "Morceau",
  "tp.nextSongLabel": "Morceau suivant",
  "tp.pause": "Pause",
  "tp.resume": "Reprendre",
  "tp.blackout": "Écran noir",
  "tp.blackoutOff": "Rallumer",
  "tp.fullscreen": "Plein écran",
  "tp.fullscreenExit": "Quitter le plein écran",
  "tp.fullscreenLabel": "Plein écran activé ou désactivé (F11)",
  "tp.closeShow": "Fermer le concert…",
  "tp.status": "{show} · {phase}",
  "tp.blackoutStatus": "Écran noir",
  "tp.keys":
    "Page suivante ou → : page suivante · Page précédente ou ← : page précédente · maintenir la touche pour le morceau suivant ou précédent",

  "tp.hint.lastPage": "Dernière page du concert",
  "tp.hint.firstPage": "Première page du concert",
  "tp.hint.paused": "En pause – choisissez Reprendre pour continuer",
  "tp.hint.invalid": "Impossible pour le moment",
  "tp.hint.stale": "La position a changé entre-temps – réessayez",
  "tp.hint.failed": "L’étape n’a pas été enregistrée. Réessayez.",

  "tp.loading": "Chargement…",
  "tp.idle.title": "Aucun concert ouvert",
  "tp.idle.text":
    "Choisissez un concert pour l’ouvrir dans le téléprompteur. Il commence à sa première page.",
  "tp.idle.noShows":
    "Ce groupe n’a pas encore de concert. Créez-en un sous Sets et concerts dans la fenêtre principale.",
  "tp.idle.open": "Ouvrir",
  "tp.idle.openLabel": "Ouvrir « {show} » dans le téléprompteur",
  "tp.recovery.title": "Le dernier concert n’a pas pu être restauré",
  "tp.recovery.snapshot_missing": "Sa copie enregistrée sur cet ordinateur est introuvable.",
  "tp.recovery.snapshot_invalid": "Sa copie enregistrée sur cet ordinateur est endommagée.",
  "tp.recovery.state_invalid": "La position enregistrée ne peut pas être lue.",
  "tp.recovery.other": "Il ne peut pas être utilisé ({code}).",
  "tp.recovery.text":
    "Rien n’a été modifié. Rouvrez le concert (il commence à sa première page) ou choisissez-en un autre.",

  "tp.changed.text":
    "« {show} » a été modifié dans la bibliothèque. Le téléprompteur montre toujours la version qu’il a ouverte ({version}).",
  "tp.changed.reload": "Charger la nouvelle version",
  "tp.changed.later": "Pas maintenant",
  "tp.changed.short": "Nouvelle version…",
  "tp.changed.shortLabel":
    "Une version plus récente du concert est dans la bibliothèque : la charger",
  "tp.notLoadableNow":
    "« {show} » ne peut pas être chargé depuis la bibliothèque pour le moment (la scène le refuserait). Le téléprompteur garde la version ouverte.",
  "tp.deleted":
    "« {show} » a été supprimé de la bibliothèque. Le téléprompteur garde la version ouverte ; fermez le concert quand vous n’en avez plus besoin.",
  "tp.reloaded": "La nouvelle version est ouverte.",
  "tp.reloadedMoved":
    "La nouvelle version est ouverte. Le morceau ou la page n’existait plus, la position est donc passée à la page la plus proche.",
  "tp.reloadSame": "La bibliothèque n’a pas d’autre version : rien n’a changé.",
  "tp.adjusted":
    "La position enregistrée n’était plus valide et est passée à la page la plus proche.",
  "tp.assets.intro":
    "Certains fichiers de ce concert ne peuvent pas être affichés ; leurs pages montrent un espace réservé :",
  "tp.assets.missing": "Le fichier {hash} est introuvable.",
  "tp.assets.damaged": "Le fichier {hash} est endommagé.",
  "tp.assets.unreadable": "Le fichier {hash} ne peut pas être lu.",
  "tp.dismiss": "Masquer",
  "tp.details": "Détails",
  "tp.detailsHide": "Moins",
  "tp.changed.summary": "Une version plus récente de « {show} » est dans la bibliothèque.",
  "tp.notLoadable.summary":
    "La version de « {show} » dans la bibliothèque ne peut pas être chargée ; celle ouverte reste.",
  "tp.deleted.summary": "« {show} » a été supprimé de la bibliothèque ; la version ouverte reste.",
  "tp.assets.summary": "{count} fichiers de ce concert ne peuvent pas être affichés.",
  "tp.assets.summaryOne": "1 fichier de ce concert ne peut pas être affiché.",

  // Song list (GO TO / START SET) and END SHOW (M3.7d)
  "tp.songs": "Morceaux…",
  "tp.songsLabel": "Aller à un morceau ou démarrer un set",
  "tp.goto.title": "Aller à un morceau",
  "tp.goto.intro":
    "Choisissez un morceau pour afficher sa première page. Le morceau actuel est marqué.",
  "tp.goto.blackout": "L’écran est noir. Rallumez-le d’abord, puis choisissez un morceau.",
  "tp.goto.setFallback": "Set {number}",
  "tp.goto.startSet": "Démarrer ce set",
  "tp.goto.startSetLabel": "Démarrer « {set} » à partir du premier morceau",
  "tp.goto.songLabel": "Aller à {number}. « {song} » ({set})",
  "tp.goto.current": "en cours",
  "tp.goto.emptySet": "Aucun morceau (page vide)",
  "tp.goto.close": "Fermer",
  "tp.endShow": "Terminer le concert…",
  "tp.end.title": "Terminer le concert ?",
  "tp.end.text":
    "« {show} » se termine ici et les changements de page s’arrêtent. Il reste ouvert dans le téléprompteur ; pour le rejouer, ouvrez-le à nouveau.",
  "tp.end.confirm": "Terminer le concert",
  "tp.end.cancel": "Annuler",
  "tp.hint.blackout": "L’écran est noir – rallumez-le d’abord",
  "tp.hint.ended": "Le concert est terminé",
  "tp.ended.title": "Concert terminé",
  "tp.ended.text":
    "« {show} » est terminé. Fermez le concert pour le rouvrir ou en ouvrir un autre ; la bibliothèque le conserve.",

  "tp.close.title": "Fermer le concert ?",
  "tp.close.text":
    "Le téléprompteur oublie « {show} » et sa position. Le concert reste dans la bibliothèque.",
  "tp.close.confirm": "Fermer le concert",
  "tp.close.cancel": "Annuler",
  "tp.closed": "Le concert a été fermé.",
  "tp.opened": "« {show} » est ouvert. Le premier « suivant » le démarre.",

  "arrangements.exportChordProLabel": "Exporter « {name} » en ChordPro…",
};

export const teleprompterIt: Record<TeleprompterKey, string> = {
  // DRAFT – native-speaker review required before release (ADR-0016).
  "tp.menu": "Gobbo elettronico",
  "tp.menuLabel": "Apri la finestra del gobbo elettronico di questa band",
  "tp.start": "Avvia il gobbo elettronico",
  "tp.startLabel": "Avvia «{show}» nel gobbo elettronico",
  "tp.starting": "Apertura del gobbo elettronico…",
  "tp.started": "«{show}» è aperto nella finestra del gobbo elettronico.",
  "tp.continued": "La finestra del gobbo mostra «{show}» dal punto in cui era.",
  "tp.windowOpen": "La finestra del gobbo elettronico è aperta.",
  "tp.notLoadable":
    "«{show}» non può essere aperto nel gobbo elettronico: anche il palco lo rifiuterebbe. Il controllo qui sotto indica cosa correggere.",
  "error.show_not_loadable": "Il concerto non può essere aperto: anche il palco lo rifiuterebbe.",
  "tp.confirm.titleOther": "Sostituire il concerto nel gobbo?",
  "tp.confirm.titleSame": "Questo concerto è già aperto",
  "tp.confirm.other":
    "«{current}» è {phase} nel gobbo elettronico. Aprendo «{show}» termina lì; la sua posizione non viene conservata.",
  "tp.confirm.same":
    "«{show}» è {phase} nel gobbo elettronico. Continuare da dove è, o ricominciare dalla prima pagina?",
  "tp.confirm.open": "Apri «{show}»",
  "tp.confirm.continue": "Continua da dove è",
  "tp.confirm.restart": "Ricomincia dalla prima pagina",
  "tp.confirm.cancel": "Annulla",

  "tp.phase.idle": "nessun concerto aperto",
  "tp.phase.prepared": "pronto",
  "tp.phase.live": "in corso",
  "tp.phase.paused": "in pausa",
  "tp.phase.ended": "terminato",

  "tp.title": "Gobbo elettronico",
  "tp.controls": "Comandi del gobbo elettronico",
  "tp.prevSong": "Brano",
  "tp.prevSongLabel": "Brano precedente",
  "tp.prevPage": "Pagina",
  "tp.prevPageLabel": "Pagina precedente",
  "tp.nextPage": "Pagina",
  "tp.nextPageLabel": "Pagina successiva",
  "tp.nextSong": "Brano",
  "tp.nextSongLabel": "Brano successivo",
  "tp.pause": "Pausa",
  "tp.resume": "Riprendi",
  "tp.blackout": "Schermo nero",
  "tp.blackoutOff": "Riaccendi",
  "tp.fullscreen": "Schermo intero",
  "tp.fullscreenExit": "Esci dallo schermo intero",
  "tp.fullscreenLabel": "Schermo intero sì o no (F11)",
  "tp.closeShow": "Chiudi il concerto…",
  "tp.status": "{show} · {phase}",
  "tp.blackoutStatus": "Schermo nero",
  "tp.keys":
    "Pagina giù o →: pagina successiva · Pagina su o ←: pagina precedente · tieni premuto per il brano successivo o precedente",

  "tp.hint.lastPage": "Ultima pagina del concerto",
  "tp.hint.firstPage": "Prima pagina del concerto",
  "tp.hint.paused": "In pausa – scegli Riprendi per continuare",
  "tp.hint.invalid": "Non possibile in questo momento",
  "tp.hint.stale": "Nel frattempo la posizione è cambiata – riprova",
  "tp.hint.failed": "Il passo non è stato salvato. Riprova.",

  "tp.loading": "Caricamento…",
  "tp.idle.title": "Nessun concerto aperto",
  "tp.idle.text":
    "Scegli un concerto da aprire nel gobbo elettronico. Inizia dalla sua prima pagina.",
  "tp.idle.noShows":
    "Questa band non ha ancora concerti. Creane uno in Set e concerti nella finestra principale.",
  "tp.idle.open": "Apri",
  "tp.idle.openLabel": "Apri «{show}» nel gobbo elettronico",
  "tp.recovery.title": "Non è stato possibile ripristinare l’ultimo concerto",
  "tp.recovery.snapshot_missing": "La sua copia salvata su questo computer manca.",
  "tp.recovery.snapshot_invalid": "La sua copia salvata su questo computer è danneggiata.",
  "tp.recovery.state_invalid": "La posizione salvata non può essere letta.",
  "tp.recovery.other": "Non può essere usato ({code}).",
  "tp.recovery.text":
    "Non è stato modificato nulla. Apri di nuovo il concerto (inizia dalla prima pagina) o scegline un altro.",

  "tp.changed.text":
    "«{show}» è stato modificato nella libreria. Il gobbo mostra ancora la versione che ha aperto ({version}).",
  "tp.changed.reload": "Carica la nuova versione",
  "tp.changed.later": "Non ora",
  "tp.changed.short": "Nuova versione…",
  "tp.changed.shortLabel": "Nella libreria c’è una versione più recente del concerto: caricala",
  "tp.notLoadableNow":
    "«{show}» non può essere caricato dalla libreria in questo momento (il palco lo rifiuterebbe). Il gobbo mantiene la versione aperta.",
  "tp.deleted":
    "«{show}» è stato eliminato dalla libreria. Il gobbo mantiene la versione aperta; chiudi il concerto quando non ti serve più.",
  "tp.reloaded": "La nuova versione è aperta.",
  "tp.reloadedMoved":
    "La nuova versione è aperta. Il brano o la pagina non c’era più, quindi la posizione è passata alla pagina più vicina.",
  "tp.reloadSame": "La libreria non ha un’altra versione: non è cambiato nulla.",
  "tp.adjusted": "La posizione salvata non era più valida ed è passata alla pagina più vicina.",
  "tp.assets.intro":
    "Alcuni file di questo concerto non possono essere mostrati; le loro pagine mostrano un segnaposto:",
  "tp.assets.missing": "Il file {hash} manca.",
  "tp.assets.damaged": "Il file {hash} è danneggiato.",
  "tp.assets.unreadable": "Il file {hash} non può essere letto.",
  "tp.dismiss": "Nascondi",
  "tp.details": "Dettagli",
  "tp.detailsHide": "Meno",
  "tp.changed.summary": "Nella libreria c’è una versione più recente di «{show}».",
  "tp.notLoadable.summary":
    "La versione di «{show}» nella libreria non si può caricare; resta quella aperta.",
  "tp.deleted.summary": "«{show}» è stato eliminato dalla libreria; resta la versione aperta.",
  "tp.assets.summary": "{count} file di questo concerto non si possono mostrare.",
  "tp.assets.summaryOne": "1 file di questo concerto non si può mostrare.",

  // Song list (GO TO / START SET) and END SHOW (M3.7d)
  "tp.songs": "Brani…",
  "tp.songsLabel": "Vai a un brano o avvia un set",
  "tp.goto.title": "Vai a un brano",
  "tp.goto.intro": "Scegli un brano per mostrarne la prima pagina. Il brano attuale è segnato.",
  "tp.goto.blackout": "Lo schermo è nero. Riaccendilo prima, poi scegli un brano.",
  "tp.goto.setFallback": "Set {number}",
  "tp.goto.startSet": "Avvia questo set",
  "tp.goto.startSetLabel": "Avvia «{set}» dal primo brano",
  "tp.goto.songLabel": "Vai a {number}. «{song}» ({set})",
  "tp.goto.current": "ora",
  "tp.goto.emptySet": "Nessun brano (pagina vuota)",
  "tp.goto.close": "Chiudi",
  "tp.endShow": "Termina il concerto…",
  "tp.end.title": "Terminare il concerto?",
  "tp.end.text":
    "«{show}» finisce qui e i cambi di pagina si fermano. Resta aperto nel gobbo elettronico; per suonarlo di nuovo, riaprilo.",
  "tp.end.confirm": "Termina il concerto",
  "tp.end.cancel": "Annulla",
  "tp.hint.blackout": "Lo schermo è nero – riaccendilo prima",
  "tp.hint.ended": "Il concerto è terminato",
  "tp.ended.title": "Concerto terminato",
  "tp.ended.text":
    "«{show}» è terminato. Chiudi il concerto per riaprirlo o aprirne un altro; la libreria lo conserva.",

  "tp.close.title": "Chiudere il concerto?",
  "tp.close.text":
    "Il gobbo dimentica «{show}» e la sua posizione. Il concerto resta nella libreria.",
  "tp.close.confirm": "Chiudi il concerto",
  "tp.close.cancel": "Annulla",
  "tp.closed": "Il concerto è stato chiuso.",
  "tp.opened": "«{show}» è aperto. Il primo «avanti» lo avvia.",

  "arrangements.exportChordProLabel": "Esporta «{name}» come ChordPro…",
};

export const teleprompterEs: Record<TeleprompterKey, string> = {
  // DRAFT – native-speaker review required before release (ADR-0016).
  "tp.menu": "Teleprompter",
  "tp.menuLabel": "Abrir la ventana del teleprompter de esta banda",
  "tp.start": "Iniciar teleprompter",
  "tp.startLabel": "Iniciar «{show}» en el teleprompter",
  "tp.starting": "Abriendo el teleprompter…",
  "tp.started": "«{show}» está abierto en la ventana del teleprompter.",
  "tp.continued": "La ventana del teleprompter muestra «{show}» donde estaba.",
  "tp.windowOpen": "La ventana del teleprompter está abierta.",
  "tp.notLoadable":
    "«{show}» no se puede abrir en el teleprompter: el escenario también lo rechazaría. La comprobación de abajo indica qué corregir.",
  "error.show_not_loadable": "El concierto no se puede abrir: el escenario también lo rechazaría.",
  "tp.confirm.titleOther": "¿Sustituir el concierto en el teleprompter?",
  "tp.confirm.titleSame": "Este concierto ya está abierto",
  "tp.confirm.other":
    "«{current}» está {phase} en el teleprompter. Al abrir «{show}» termina allí; su posición no se conserva.",
  "tp.confirm.same":
    "«{show}» está {phase} en el teleprompter. ¿Seguir donde está o empezar de nuevo desde su primera página?",
  "tp.confirm.open": "Abrir «{show}»",
  "tp.confirm.continue": "Seguir donde está",
  "tp.confirm.restart": "Empezar desde la primera página",
  "tp.confirm.cancel": "Cancelar",

  "tp.phase.idle": "ningún concierto abierto",
  "tp.phase.prepared": "listo",
  "tp.phase.live": "en curso",
  "tp.phase.paused": "en pausa",
  "tp.phase.ended": "terminado",

  "tp.title": "Teleprompter",
  "tp.controls": "Controles del teleprompter",
  "tp.prevSong": "Canción",
  "tp.prevSongLabel": "Canción anterior",
  "tp.prevPage": "Página",
  "tp.prevPageLabel": "Página anterior",
  "tp.nextPage": "Página",
  "tp.nextPageLabel": "Página siguiente",
  "tp.nextSong": "Canción",
  "tp.nextSongLabel": "Canción siguiente",
  "tp.pause": "Pausa",
  "tp.resume": "Continuar",
  "tp.blackout": "Pantalla negra",
  "tp.blackoutOff": "Encender",
  "tp.fullscreen": "Pantalla completa",
  "tp.fullscreenExit": "Salir de pantalla completa",
  "tp.fullscreenLabel": "Pantalla completa sí o no (F11)",
  "tp.closeShow": "Cerrar el concierto…",
  "tp.status": "{show} · {phase}",
  "tp.blackoutStatus": "Pantalla negra",
  "tp.keys":
    "Av Pág o →: página siguiente · Re Pág o ←: página anterior · mantener pulsada para la canción siguiente o anterior",

  "tp.hint.lastPage": "Última página del concierto",
  "tp.hint.firstPage": "Primera página del concierto",
  "tp.hint.paused": "En pausa – elige Continuar para seguir",
  "tp.hint.invalid": "No es posible ahora",
  "tp.hint.stale": "La posición cambió mientras tanto – inténtalo de nuevo",
  "tp.hint.failed": "El paso no se guardó. Inténtalo de nuevo.",

  "tp.loading": "Cargando…",
  "tp.idle.title": "Ningún concierto abierto",
  "tp.idle.text":
    "Elige un concierto para abrirlo en el teleprompter. Empieza en su primera página.",
  "tp.idle.noShows":
    "Esta banda aún no tiene conciertos. Crea uno en Sets y conciertos en la ventana principal.",
  "tp.idle.open": "Abrir",
  "tp.idle.openLabel": "Abrir «{show}» en el teleprompter",
  "tp.recovery.title": "No se pudo restaurar el último concierto",
  "tp.recovery.snapshot_missing": "Falta su copia guardada en este ordenador.",
  "tp.recovery.snapshot_invalid": "Su copia guardada en este ordenador está dañada.",
  "tp.recovery.state_invalid": "No se puede leer la posición guardada.",
  "tp.recovery.other": "No se puede usar ({code}).",
  "tp.recovery.text":
    "No se cambió nada. Abre el concierto de nuevo (empieza en su primera página) o elige otro.",

  "tp.changed.text":
    "«{show}» se modificó en la biblioteca. El teleprompter sigue mostrando la versión que abrió ({version}).",
  "tp.changed.reload": "Cargar la nueva versión",
  "tp.changed.later": "Ahora no",
  "tp.changed.short": "Nueva versión…",
  "tp.changed.shortLabel": "Hay una versión más reciente del concierto en la biblioteca: cargarla",
  "tp.notLoadableNow":
    "«{show}» no se puede cargar ahora desde la biblioteca (el escenario lo rechazaría). El teleprompter mantiene la versión abierta.",
  "tp.deleted":
    "«{show}» se eliminó de la biblioteca. El teleprompter mantiene la versión abierta; cierra el concierto cuando ya no lo necesites.",
  "tp.reloaded": "La nueva versión está abierta.",
  "tp.reloadedMoved":
    "La nueva versión está abierta. La canción o la página ya no estaba, así que la posición pasó a la página más cercana.",
  "tp.reloadSame": "La biblioteca no tiene otra versión: no cambió nada.",
  "tp.adjusted": "La posición guardada ya no era válida y pasó a la página más cercana.",
  "tp.assets.intro":
    "Algunos archivos de este concierto no se pueden mostrar; sus páginas muestran un marcador:",
  "tp.assets.missing": "Falta el archivo {hash}.",
  "tp.assets.damaged": "El archivo {hash} está dañado.",
  "tp.assets.unreadable": "No se puede leer el archivo {hash}.",
  "tp.dismiss": "Ocultar",
  "tp.details": "Detalles",
  "tp.detailsHide": "Menos",
  "tp.changed.summary": "En la biblioteca hay una versión más reciente de «{show}».",
  "tp.notLoadable.summary":
    "La versión de «{show}» de la biblioteca no se puede cargar; se queda la abierta.",
  "tp.deleted.summary": "«{show}» se eliminó de la biblioteca; se queda la versión abierta.",
  "tp.assets.summary": "{count} archivos de este concierto no se pueden mostrar.",
  "tp.assets.summaryOne": "1 archivo de este concierto no se puede mostrar.",

  // Song list (GO TO / START SET) and END SHOW (M3.7d)
  "tp.songs": "Canciones…",
  "tp.songsLabel": "Ir a una canción o empezar un set",
  "tp.goto.title": "Ir a una canción",
  "tp.goto.intro":
    "Elige una canción para mostrar su primera página. La canción actual está marcada.",
  "tp.goto.blackout": "La pantalla está negra. Enciéndela primero y luego elige una canción.",
  "tp.goto.setFallback": "Set {number}",
  "tp.goto.startSet": "Empezar este set",
  "tp.goto.startSetLabel": "Empezar «{set}» desde la primera canción",
  "tp.goto.songLabel": "Ir a {number}. «{song}» ({set})",
  "tp.goto.current": "ahora",
  "tp.goto.emptySet": "Sin canciones (página vacía)",
  "tp.goto.close": "Cerrar",
  "tp.endShow": "Terminar el concierto…",
  "tp.end.title": "¿Terminar el concierto?",
  "tp.end.text":
    "«{show}» termina aquí y los pasos de página se detienen. Sigue abierto en el teleprompter; para tocarlo de nuevo, ábrelo otra vez.",
  "tp.end.confirm": "Terminar el concierto",
  "tp.end.cancel": "Cancelar",
  "tp.hint.blackout": "La pantalla está negra – enciéndela primero",
  "tp.hint.ended": "El concierto ha terminado",
  "tp.ended.title": "Concierto terminado",
  "tp.ended.text":
    "«{show}» ha terminado. Cierra el concierto para volver a abrirlo o abrir otro; la biblioteca lo conserva.",

  "tp.close.title": "¿Cerrar el concierto?",
  "tp.close.text":
    "El teleprompter olvida «{show}» y su posición. El concierto sigue en la biblioteca.",
  "tp.close.confirm": "Cerrar el concierto",
  "tp.close.cancel": "Cancelar",
  "tp.closed": "El concierto se cerró.",
  "tp.opened": "«{show}» está abierto. El primer «siguiente» lo inicia.",

  "arrangements.exportChordProLabel": "Exportar «{name}» como ChordPro…",
};
