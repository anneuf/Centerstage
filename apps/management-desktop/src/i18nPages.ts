// UI strings of page editing (M3.3c): page list, page editor, autosave status, the fit gate
// dialogs, stale drafts, undo texts of page actions and unfit pages from imports (M3.3e).
// Merged into the tables of i18n.ts (one `MessageKey` type). Every locale is typed against the
// `en` keys. fr/it/es: drafts – native-speaker review required before release (ADR-0016).

export const pagesEn = {
  // Song editor: way into the pages of an arrangement
  "arrangements.openPages": "Pages…",
  "arrangements.openPagesLabel": "Pages of “{name}”",
  "settings.voices": "Voices",
  "settings.voicesHint":
    "The names appear in the lyrics editor's toolbar. Enter or leaving the field saves a name, Escape restores it. Colours come with the band data.",
  "settings.voiceLabel": "Voice {n}",
  "settings.voiceColor": "Colour {color}",
  "settings.voiceStale":
    "The band settings were changed elsewhere. The current settings are shown; your typed name is kept – press Enter to save it again.",

  // Page list
  "pages.back": "Back to the song",
  "pages.title": "Pages of “{arrangement}”",
  "pages.subtitle": "Song: {song}",
  "pages.intro":
    "Each page is one screen on the stage. Open a page to edit its lyrics and chords; new text is saved as a draft on this computer until you finish the page.",
  "pages.loading": "Loading the pages…",
  "pages.empty": "This arrangement has no pages yet.",
  "pages.new": "New page",
  "pages.listLabel": "Pages in stage order",
  "pages.number": "Page {n}",
  "pages.emptyPreview": "(empty page)",
  "pages.canvasPreview": "(canvas page)",
  "pages.open": "Edit",
  "pages.openLabel": "Edit page {n}",
  "pages.duplicate": "Duplicate",
  "pages.duplicateLabel": "Duplicate page {n}",
  "pages.delete": "Delete…",
  "pages.deleteLabel": "Delete page {n}",
  "pages.moveUp": "Move up",
  "pages.moveUpLabel": "Move page {n} up",
  "pages.moveDown": "Move down",
  "pages.moveDownLabel": "Move page {n} down",
  "pages.moved": "Page moved to position {n}.",
  "pages.mark.fits": "Fits the stage",
  "pages.mark.doesNotFit": "Doesn't fit the stage",
  "pages.mark.doesNotFitHint": "Shows that use this page cannot be loaded until it is fixed.",
  "pages.mark.draft": "Draft on this computer",
  "pages.mark.draftDoesNotFit": "Draft doesn't fit yet",
  "pages.mark.stale": "Draft is out of date",
  "pages.mark.staleHint": "The page was changed elsewhere after the draft was started.",
  "pages.unlistedTitle": "New pages that are only drafts",
  "pages.unlistedHint":
    "These pages exist only as drafts on this computer. When they fit the stage and you finish them, they are added at the end.",
  "pages.unlisted": "New page (draft, saved {when})",

  // Delete a page
  "pageDelete.title": "Delete page {n}?",
  "pageDelete.text": "The page goes to the trash. You can restore it from there.",
  "pageDelete.personal":
    "Personal notes of band members on this page are kept and come back when you restore the page.",
  "pageDelete.blockedTitle": "Page {n} cannot be deleted",
  "pageDelete.blockedDraft":
    "This page has a draft on this computer (saved {when}). Open the page and finish or discard the draft first.",

  // Page editor
  "pageEditor.back": "Back to the pages",
  "pageEditor.title": "Page {n} of “{arrangement}”",
  "pageEditor.titleDraftOnly": "New page of “{arrangement}” (draft)",
  "pageEditor.subtitle": "Song: {song}",
  "pageEditor.loading": "Loading the page…",
  "pageEditor.notFound": "This page is no longer in the library.",
  "pageEditor.finish": "Finish page",
  "pageEditor.finishing": "Checking the page…",
  "pageEditor.prev": "Previous page",
  "pageEditor.next": "Next page",
  "pageEditor.discard": "Discard changes…",
  "pageEditor.editorLabel": "Lyrics editor",
  "pageEditor.draftHint":
    "Your changes are saved as a draft on this computer while you type. “Finish page” checks that the page fits the stage and makes it the version for the whole band.",
  "pageEditor.leaveUnsaved":
    "Your latest changes could not be saved yet, so the editor stays open. Your text is kept.",
  "pageEditor.finished": "The page is now the band's version.",
  "pageEditor.discarded": "Your changes were discarded.",

  // Autosave status
  "save.idle": "No changes",
  "save.pending": "Changes not saved yet…",
  "save.saving": "Saving…",
  "save.saved": "Saved {time}",
  "save.savedNoDraft": "Saved (same as the band's version)",
  "save.failed": "Not saved – retrying",
  "save.retry": "Retry now",
  "save.failedDetail": "Your text is kept in the editor. Details: {message}",

  // Stage check (fit report)
  "fit.title": "Stage check",
  "fit.ok": "Fits the stage.",
  "fit.notOk":
    "Doesn't fit the stage: {n} problems. You can keep typing – fix them before you finish the page.",
  "fit.notOkOne":
    "Doesn't fit the stage: 1 problem. You can keep typing – fix it before you finish the page.",
  "fit.unknown": "The page is checked each time the draft is saved.",
  "fit.clippedRight": "Text past the right edge is cut off here, as on the stage.",
  "fit.clippedBottom": "Lines below the bottom edge are cut off here, as on the stage.",
  "fit.missingGlyphs":
    "These characters are not in the stage font and are shown with another font: {chars}",
  "fit.jumpHint": "Choose a problem to go to its line.",
  "problem.line_too_wide": "Line {line} is {px} px too wide.",
  "problem.too_tall": "The page is {px} px too tall: shorten it or move lines to another page.",
  "problem.chords_overlap": "Line {line}: two chords overlap ({a} and {b}).",
  "problem.chord_past_right_edge": "Line {line}: a chord goes {px} px past the right edge.",
  "problem.outside_frame": "An element is {px} px outside the frame.",
  "problem.invalid": "Line {line}: the page is not valid ({detail}).",
  "problem.invalidPage": "The page is not valid ({detail}).",

  // Fit gate dialog (leaving the editor)
  "fitDialog.title": "This page doesn't fit the stage",
  "fitDialog.text":
    "It cannot become the band's version yet. The last version that fits stays active for everyone.",
  "fitDialog.fix": "Fix it now",
  "fitDialog.keep": "Keep as draft",
  "fitDialog.keepHint": "The draft stays on this computer only; you can finish it later.",
  "fitDialog.discard": "Discard my changes…",

  // Discard confirmation
  "discardDialog.title": "Discard your changes to this page?",
  "discardDialog.text":
    "Your draft is deleted. This cannot be undone. The page goes back to the band's version.",
  "discardDialog.textDraftOnly":
    "Your draft is deleted. This cannot be undone. This page is not in the library, so it will be gone.",
  "discardDialog.cancel": "Keep my changes",
  "discardDialog.confirm": "Discard changes",

  // Stale draft (the band's version changed after the draft started)
  "stale.title": "This page was changed elsewhere",
  "stale.text":
    "The band's version of this page changed after you started your draft (for example by an import). Compare both versions and choose which one to keep.",
  "stale.mine": "Your draft (you are editing it)",
  "stale.library": "The band's version now",
  "stale.libraryGone": "The page is no longer in the library.",
  "stale.keepMine": "Keep mine…",
  "stale.discardMine": "Discard mine…",
  "stale.later": "Decide later (keep as draft)",
  "keepMine.title": "Replace the band's version with your draft?",
  "keepMine.text":
    "Your draft replaces the newer version of this page for the whole band. You can undo this afterwards.",
  "keepMine.confirm": "Keep mine",
  "keepMine.cancel": "Cancel",

  // Undo texts and trash (page actions)
  "action.create_page": "Page {page} of “{arrangement}” (“{song}”) created",
  "action.duplicate_page": "Page {page} of “{arrangement}” (“{song}”) created as a copy",
  "action.delete_page": "Page {page} of “{arrangement}” (“{song}”) moved to the trash",
  "action.reorder_pages": "Pages of “{arrangement}” (“{song}”) reordered",
  "action.update_page": "Page {page} of “{arrangement}” (“{song}”) saved for the band",
  "trash.page": "Page {page} of “{arrangement}” (“{song}”)",

  // Errors
  "error.does_not_fit": "This page doesn't fit the stage.",

  // Unfit pages from imports (M3.3e)
  "unfit.title": "Pages that don't fit the stage: {n}",
  "unfit.note":
    "They are imported, but shows that use them cannot be loaded until they are fixed in the page editor.",
  "unfit.item": "“{song}” – “{arrangement}”, page {page}: {problem}",
  "unfit.more": "… and {n} more.",
  "outcome.unfit":
    "Imported pages that don't fit the stage: {n}. Shows that use them cannot be loaded until they are fixed in the page editor.",
} as const;

export type PagesKey = keyof typeof pagesEn;

export const pagesDe: Record<PagesKey, string> = {
  "arrangements.openPages": "Seiten…",
  "arrangements.openPagesLabel": "Seiten von „{name}“",
  "settings.voices": "Stimmen",
  "settings.voicesHint":
    "Die Namen erscheinen in der Werkzeugleiste des Liedtext-Editors. Enter oder Verlassen des Feldes speichert einen Namen, Escape stellt ihn wieder her. Die Farben kommen mit den Banddaten.",
  "settings.voiceLabel": "Stimme {n}",
  "settings.voiceColor": "Farbe {color}",
  "settings.voiceStale":
    "Die Bandeinstellungen wurden anderswo geändert. Die aktuellen Einstellungen werden angezeigt; dein eingegebener Name bleibt erhalten – drücke Enter, um ihn erneut zu speichern.",

  "pages.back": "Zurück zum Song",
  "pages.title": "Seiten von „{arrangement}“",
  "pages.subtitle": "Song: {song}",
  "pages.intro":
    "Jede Seite ist ein Bildschirm auf der Bühne. Öffne eine Seite, um Text und Akkorde zu bearbeiten; neuer Text wird als Entwurf auf diesem Computer gespeichert, bis du die Seite abschließt.",
  "pages.loading": "Seiten werden geladen…",
  "pages.empty": "Dieses Arrangement hat noch keine Seiten.",
  "pages.new": "Neue Seite",
  "pages.listLabel": "Seiten in Bühnenreihenfolge",
  "pages.number": "Seite {n}",
  "pages.emptyPreview": "(leere Seite)",
  "pages.canvasPreview": "(Canvas-Seite)",
  "pages.open": "Bearbeiten",
  "pages.openLabel": "Seite {n} bearbeiten",
  "pages.duplicate": "Duplizieren",
  "pages.duplicateLabel": "Seite {n} duplizieren",
  "pages.delete": "Löschen…",
  "pages.deleteLabel": "Seite {n} löschen",
  "pages.moveUp": "Nach oben",
  "pages.moveUpLabel": "Seite {n} nach oben schieben",
  "pages.moveDown": "Nach unten",
  "pages.moveDownLabel": "Seite {n} nach unten schieben",
  "pages.moved": "Seite an Position {n} verschoben.",
  "pages.mark.fits": "Passt auf die Bühne",
  "pages.mark.doesNotFit": "Passt nicht auf die Bühne",
  "pages.mark.doesNotFitHint":
    "Shows mit dieser Seite lassen sich erst laden, wenn sie korrigiert ist.",
  "pages.mark.draft": "Entwurf auf diesem Computer",
  "pages.mark.draftDoesNotFit": "Entwurf passt noch nicht",
  "pages.mark.stale": "Entwurf ist veraltet",
  "pages.mark.staleHint": "Die Seite wurde anderswo geändert, nachdem der Entwurf begonnen wurde.",
  "pages.unlistedTitle": "Neue Seiten, die nur Entwürfe sind",
  "pages.unlistedHint":
    "Diese Seiten gibt es nur als Entwurf auf diesem Computer. Wenn sie auf die Bühne passen und du sie abschließt, kommen sie ans Ende.",
  "pages.unlisted": "Neue Seite (Entwurf, gespeichert {when})",

  "pageDelete.title": "Seite {n} löschen?",
  "pageDelete.text": "Die Seite kommt in den Papierkorb. Von dort kannst du sie wiederherstellen.",
  "pageDelete.personal":
    "Persönliche Notizen von Bandmitgliedern zu dieser Seite bleiben erhalten und kommen beim Wiederherstellen zurück.",
  "pageDelete.blockedTitle": "Seite {n} kann nicht gelöscht werden",
  "pageDelete.blockedDraft":
    "Diese Seite hat einen Entwurf auf diesem Computer (gespeichert {when}). Öffne die Seite und schließe den Entwurf ab oder verwirf ihn zuerst.",

  "pageEditor.back": "Zurück zu den Seiten",
  "pageEditor.title": "Seite {n} von „{arrangement}“",
  "pageEditor.titleDraftOnly": "Neue Seite von „{arrangement}“ (Entwurf)",
  "pageEditor.subtitle": "Song: {song}",
  "pageEditor.loading": "Seite wird geladen…",
  "pageEditor.notFound": "Diese Seite ist nicht mehr in der Bibliothek.",
  "pageEditor.finish": "Seite abschließen",
  "pageEditor.finishing": "Seite wird geprüft…",
  "pageEditor.prev": "Vorherige Seite",
  "pageEditor.next": "Nächste Seite",
  "pageEditor.discard": "Änderungen verwerfen…",
  "pageEditor.editorLabel": "Texteditor",
  "pageEditor.draftHint":
    "Deine Änderungen werden beim Tippen als Entwurf auf diesem Computer gespeichert. „Seite abschließen“ prüft, ob die Seite auf die Bühne passt, und macht sie zur Version für die ganze Band.",
  "pageEditor.leaveUnsaved":
    "Deine letzten Änderungen konnten noch nicht gespeichert werden, deshalb bleibt der Editor offen. Dein Text bleibt erhalten.",
  "pageEditor.finished": "Die Seite ist jetzt die Version der Band.",
  "pageEditor.discarded": "Deine Änderungen wurden verworfen.",

  "save.idle": "Keine Änderungen",
  "save.pending": "Änderungen noch nicht gespeichert…",
  "save.saving": "Wird gespeichert…",
  "save.saved": "Gespeichert {time}",
  "save.savedNoDraft": "Gespeichert (wie die Version der Band)",
  "save.failed": "Nicht gespeichert – neuer Versuch läuft",
  "save.retry": "Jetzt erneut versuchen",
  "save.failedDetail": "Dein Text bleibt im Editor erhalten. Details: {message}",

  "fit.title": "Bühnenprüfung",
  "fit.ok": "Passt auf die Bühne.",
  "fit.notOk":
    "Passt nicht auf die Bühne: {n} Probleme. Du kannst weiterschreiben – behebe sie, bevor du die Seite abschließt.",
  "fit.notOkOne":
    "Passt nicht auf die Bühne: 1 Problem. Du kannst weiterschreiben – behebe es, bevor du die Seite abschließt.",
  "fit.unknown": "Die Seite wird bei jedem Speichern des Entwurfs geprüft.",
  "fit.clippedRight": "Text rechts über den Rand hinaus ist hier abgeschnitten, wie auf der Bühne.",
  "fit.clippedBottom": "Zeilen unter dem unteren Rand sind hier abgeschnitten, wie auf der Bühne.",
  "fit.missingGlyphs":
    "Diese Zeichen fehlen in der Bühnenschrift und werden mit einer anderen Schrift gezeigt: {chars}",
  "fit.jumpHint": "Wähle ein Problem, um zu seiner Zeile zu springen.",
  "problem.line_too_wide": "Zeile {line} ist {px} px zu breit.",
  "problem.too_tall":
    "Die Seite ist {px} px zu hoch: kürze sie oder verschiebe Zeilen auf eine andere Seite.",
  "problem.chords_overlap": "Zeile {line}: zwei Akkorde überlappen ({a} und {b}).",
  "problem.chord_past_right_edge": "Zeile {line}: ein Akkord ragt {px} px über den rechten Rand.",
  "problem.outside_frame": "Ein Element liegt {px} px außerhalb des Rahmens.",
  "problem.invalid": "Zeile {line}: die Seite ist nicht gültig ({detail}).",
  "problem.invalidPage": "Die Seite ist nicht gültig ({detail}).",

  "fitDialog.title": "Diese Seite passt nicht auf die Bühne",
  "fitDialog.text":
    "Sie kann noch nicht die Version der Band werden. Die letzte passende Version bleibt für alle aktiv.",
  "fitDialog.fix": "Jetzt korrigieren",
  "fitDialog.keep": "Als Entwurf behalten",
  "fitDialog.keepHint":
    "Der Entwurf bleibt nur auf diesem Computer; du kannst ihn später abschließen.",
  "fitDialog.discard": "Meine Änderungen verwerfen…",

  "discardDialog.title": "Deine Änderungen an dieser Seite verwerfen?",
  "discardDialog.text":
    "Dein Entwurf wird gelöscht. Das lässt sich nicht rückgängig machen. Die Seite kehrt zur Version der Band zurück.",
  "discardDialog.textDraftOnly":
    "Dein Entwurf wird gelöscht. Das lässt sich nicht rückgängig machen. Diese Seite ist nicht in der Bibliothek, sie ist danach weg.",
  "discardDialog.cancel": "Änderungen behalten",
  "discardDialog.confirm": "Änderungen verwerfen",

  "stale.title": "Diese Seite wurde anderswo geändert",
  "stale.text":
    "Die Version der Band hat sich geändert, nachdem du deinen Entwurf begonnen hast (zum Beispiel durch einen Import). Vergleiche beide Versionen und wähle, welche bleibt.",
  "stale.mine": "Dein Entwurf (du bearbeitest ihn)",
  "stale.library": "Die Version der Band jetzt",
  "stale.libraryGone": "Die Seite ist nicht mehr in der Bibliothek.",
  "stale.keepMine": "Meinen behalten…",
  "stale.discardMine": "Meinen verwerfen…",
  "stale.later": "Später entscheiden (als Entwurf behalten)",
  "keepMine.title": "Die Version der Band durch deinen Entwurf ersetzen?",
  "keepMine.text":
    "Dein Entwurf ersetzt die neuere Version dieser Seite für die ganze Band. Du kannst das danach rückgängig machen.",
  "keepMine.confirm": "Meinen behalten",
  "keepMine.cancel": "Abbrechen",

  "action.create_page": "Seite {page} von „{arrangement}“ („{song}“) angelegt",
  "action.duplicate_page": "Seite {page} von „{arrangement}“ („{song}“) als Kopie angelegt",
  "action.delete_page": "Seite {page} von „{arrangement}“ („{song}“) in den Papierkorb gelegt",
  "action.reorder_pages": "Seiten von „{arrangement}“ („{song}“) umsortiert",
  "action.update_page": "Seite {page} von „{arrangement}“ („{song}“) für die Band gespeichert",
  "trash.page": "Seite {page} von „{arrangement}“ („{song}“)",

  "error.does_not_fit": "Diese Seite passt nicht auf die Bühne.",

  "unfit.title": "Seiten, die nicht auf die Bühne passen: {n}",
  "unfit.note":
    "Sie werden importiert, aber Shows mit diesen Seiten lassen sich erst laden, wenn sie im Seiteneditor korrigiert sind.",
  "unfit.item": "„{song}“ – „{arrangement}“, Seite {page}: {problem}",
  "unfit.more": "… und {n} weitere.",
  "outcome.unfit":
    "Importierte Seiten, die nicht auf die Bühne passen: {n}. Shows mit diesen Seiten lassen sich erst laden, wenn sie im Seiteneditor korrigiert sind.",
};

// fr: draft – native-speaker review required before release (ADR-0016).
export const pagesFr: Record<PagesKey, string> = {
  "arrangements.openPages": "Pages…",
  "arrangements.openPagesLabel": "Pages de « {name} »",
  "settings.voices": "Voix",
  "settings.voicesHint":
    "Les noms apparaissent dans la barre d'outils de l'éditeur de paroles. Entrée ou quitter le champ enregistre un nom, Échap le rétablit. Les couleurs viennent avec les données du groupe.",
  "settings.voiceLabel": "Voix {n}",
  "settings.voiceColor": "Couleur {color}",
  "settings.voiceStale":
    "Les réglages du groupe ont été modifiés ailleurs. Les réglages actuels sont affichés ; le nom saisi est conservé – appuyez sur Entrée pour l'enregistrer à nouveau.",

  "pages.back": "Retour au morceau",
  "pages.title": "Pages de « {arrangement} »",
  "pages.subtitle": "Morceau : {song}",
  "pages.intro":
    "Chaque page est un écran sur scène. Ouvrez une page pour modifier ses paroles et ses accords ; le nouveau texte est enregistré comme brouillon sur cet ordinateur jusqu'à ce que vous terminiez la page.",
  "pages.loading": "Chargement des pages…",
  "pages.empty": "Cet arrangement n'a pas encore de pages.",
  "pages.new": "Nouvelle page",
  "pages.listLabel": "Pages dans l'ordre de la scène",
  "pages.number": "Page {n}",
  "pages.emptyPreview": "(page vide)",
  "pages.canvasPreview": "(page canevas)",
  "pages.open": "Modifier",
  "pages.openLabel": "Modifier la page {n}",
  "pages.duplicate": "Dupliquer",
  "pages.duplicateLabel": "Dupliquer la page {n}",
  "pages.delete": "Supprimer…",
  "pages.deleteLabel": "Supprimer la page {n}",
  "pages.moveUp": "Monter",
  "pages.moveUpLabel": "Monter la page {n}",
  "pages.moveDown": "Descendre",
  "pages.moveDownLabel": "Descendre la page {n}",
  "pages.moved": "Page déplacée en position {n}.",
  "pages.mark.fits": "Tient sur la scène",
  "pages.mark.doesNotFit": "Ne tient pas sur la scène",
  "pages.mark.doesNotFitHint":
    "Les concerts qui utilisent cette page ne peuvent pas être chargés tant qu'elle n'est pas corrigée.",
  "pages.mark.draft": "Brouillon sur cet ordinateur",
  "pages.mark.draftDoesNotFit": "Le brouillon ne tient pas encore",
  "pages.mark.stale": "Brouillon dépassé",
  "pages.mark.staleHint": "La page a été modifiée ailleurs après le début du brouillon.",
  "pages.unlistedTitle": "Nouvelles pages qui ne sont que des brouillons",
  "pages.unlistedHint":
    "Ces pages n'existent que comme brouillons sur cet ordinateur. Quand elles tiennent sur la scène et que vous les terminez, elles sont ajoutées à la fin.",
  "pages.unlisted": "Nouvelle page (brouillon, enregistré {when})",

  "pageDelete.title": "Supprimer la page {n} ?",
  "pageDelete.text": "La page va dans la corbeille. Vous pouvez la restaurer depuis là.",
  "pageDelete.personal":
    "Les notes personnelles des membres sur cette page sont conservées et reviennent quand vous restaurez la page.",
  "pageDelete.blockedTitle": "La page {n} ne peut pas être supprimée",
  "pageDelete.blockedDraft":
    "Cette page a un brouillon sur cet ordinateur (enregistré {when}). Ouvrez la page et terminez ou abandonnez d'abord le brouillon.",

  "pageEditor.back": "Retour aux pages",
  "pageEditor.title": "Page {n} de « {arrangement} »",
  "pageEditor.titleDraftOnly": "Nouvelle page de « {arrangement} » (brouillon)",
  "pageEditor.subtitle": "Morceau : {song}",
  "pageEditor.loading": "Chargement de la page…",
  "pageEditor.notFound": "Cette page n'est plus dans la bibliothèque.",
  "pageEditor.finish": "Terminer la page",
  "pageEditor.finishing": "Vérification de la page…",
  "pageEditor.prev": "Page précédente",
  "pageEditor.next": "Page suivante",
  "pageEditor.discard": "Abandonner les modifications…",
  "pageEditor.editorLabel": "Éditeur de paroles",
  "pageEditor.draftHint":
    "Vos modifications sont enregistrées comme brouillon sur cet ordinateur pendant la saisie. « Terminer la page » vérifie que la page tient sur la scène et en fait la version de tout le groupe.",
  "pageEditor.leaveUnsaved":
    "Vos dernières modifications n'ont pas encore pu être enregistrées, l'éditeur reste donc ouvert. Votre texte est conservé.",
  "pageEditor.finished": "La page est maintenant la version du groupe.",
  "pageEditor.discarded": "Vos modifications ont été abandonnées.",

  "save.idle": "Aucune modification",
  "save.pending": "Modifications pas encore enregistrées…",
  "save.saving": "Enregistrement…",
  "save.saved": "Enregistré à {time}",
  "save.savedNoDraft": "Enregistré (identique à la version du groupe)",
  "save.failed": "Non enregistré – nouvel essai en cours",
  "save.retry": "Réessayer maintenant",
  "save.failedDetail": "Votre texte reste dans l'éditeur. Détails : {message}",

  "fit.title": "Vérification scène",
  "fit.ok": "Tient sur la scène.",
  "fit.notOk":
    "Ne tient pas sur la scène : {n} problèmes. Vous pouvez continuer à écrire – corrigez-les avant de terminer la page.",
  "fit.notOkOne":
    "Ne tient pas sur la scène : 1 problème. Vous pouvez continuer à écrire – corrigez-le avant de terminer la page.",
  "fit.unknown": "La page est vérifiée à chaque enregistrement du brouillon.",
  "fit.clippedRight": "Le texte au-delà du bord droit est coupé ici, comme sur scène.",
  "fit.clippedBottom": "Les lignes sous le bord inférieur sont coupées ici, comme sur scène.",
  "fit.missingGlyphs":
    "Ces caractères manquent dans la police de scène et sont affichés avec une autre police : {chars}",
  "fit.jumpHint": "Choisissez un problème pour aller à sa ligne.",
  "problem.line_too_wide": "La ligne {line} est trop large de {px} px.",
  "problem.too_tall":
    "La page est trop haute de {px} px : raccourcissez-la ou déplacez des lignes vers une autre page.",
  "problem.chords_overlap": "Ligne {line} : deux accords se chevauchent ({a} et {b}).",
  "problem.chord_past_right_edge": "Ligne {line} : un accord dépasse le bord droit de {px} px.",
  "problem.outside_frame": "Un élément dépasse le cadre de {px} px.",
  "problem.invalid": "Ligne {line} : la page n'est pas valide ({detail}).",
  "problem.invalidPage": "La page n'est pas valide ({detail}).",

  "fitDialog.title": "Cette page ne tient pas sur la scène",
  "fitDialog.text":
    "Elle ne peut pas encore devenir la version du groupe. La dernière version qui tient reste active pour tous.",
  "fitDialog.fix": "Corriger maintenant",
  "fitDialog.keep": "Garder comme brouillon",
  "fitDialog.keepHint":
    "Le brouillon reste uniquement sur cet ordinateur ; vous pourrez le terminer plus tard.",
  "fitDialog.discard": "Abandonner mes modifications…",

  "discardDialog.title": "Abandonner vos modifications de cette page ?",
  "discardDialog.text":
    "Votre brouillon est supprimé. C'est irréversible. La page revient à la version du groupe.",
  "discardDialog.textDraftOnly":
    "Votre brouillon est supprimé. C'est irréversible. Cette page n'est pas dans la bibliothèque, elle disparaîtra.",
  "discardDialog.cancel": "Garder mes modifications",
  "discardDialog.confirm": "Abandonner les modifications",

  "stale.title": "Cette page a été modifiée ailleurs",
  "stale.text":
    "La version du groupe de cette page a changé après le début de votre brouillon (par exemple par une importation). Comparez les deux versions et choisissez laquelle garder.",
  "stale.mine": "Votre brouillon (en cours de modification)",
  "stale.library": "La version actuelle du groupe",
  "stale.libraryGone": "La page n'est plus dans la bibliothèque.",
  "stale.keepMine": "Garder la mienne…",
  "stale.discardMine": "Abandonner la mienne…",
  "stale.later": "Décider plus tard (garder comme brouillon)",
  "keepMine.title": "Remplacer la version du groupe par votre brouillon ?",
  "keepMine.text":
    "Votre brouillon remplace la version plus récente de cette page pour tout le groupe. Vous pourrez l'annuler ensuite.",
  "keepMine.confirm": "Garder la mienne",
  "keepMine.cancel": "Annuler",

  "action.create_page": "Page {page} de « {arrangement} » (« {song} ») créée",
  "action.duplicate_page": "Page {page} de « {arrangement} » (« {song} ») créée comme copie",
  "action.delete_page": "Page {page} de « {arrangement} » (« {song} ») mise à la corbeille",
  "action.reorder_pages": "Pages de « {arrangement} » (« {song} ») réordonnées",
  "action.update_page": "Page {page} de « {arrangement} » (« {song} ») enregistrée pour le groupe",
  "trash.page": "Page {page} de « {arrangement} » (« {song} »)",

  "error.does_not_fit": "Cette page ne tient pas sur la scène.",

  "unfit.title": "Pages qui ne tiennent pas sur la scène : {n}",
  "unfit.note":
    "Elles sont importées, mais les concerts qui les utilisent ne peuvent pas être chargés tant qu'elles ne sont pas corrigées dans l'éditeur de pages.",
  "unfit.item": "« {song} » – « {arrangement} », page {page} : {problem}",
  "unfit.more": "… et {n} de plus.",
  "outcome.unfit":
    "Pages importées qui ne tiennent pas sur la scène : {n}. Les concerts qui les utilisent ne peuvent pas être chargés tant qu'elles ne sont pas corrigées dans l'éditeur de pages.",
};

// it: draft – native-speaker review required before release (ADR-0016).
export const pagesIt: Record<PagesKey, string> = {
  "arrangements.openPages": "Pagine…",
  "arrangements.openPagesLabel": "Pagine di “{name}”",
  "settings.voices": "Voci",
  "settings.voicesHint":
    "I nomi compaiono nella barra degli strumenti dell'editor dei testi. Invio o uscire dal campo salva un nome, Esc lo ripristina. I colori arrivano con i dati della band.",
  "settings.voiceLabel": "Voce {n}",
  "settings.voiceColor": "Colore {color}",
  "settings.voiceStale":
    "Le impostazioni della band sono state modificate altrove. Sono mostrate quelle attuali; il nome digitato resta – premi Invio per salvarlo di nuovo.",

  "pages.back": "Torna al brano",
  "pages.title": "Pagine di “{arrangement}”",
  "pages.subtitle": "Brano: {song}",
  "pages.intro":
    "Ogni pagina è una schermata sul palco. Apri una pagina per modificarne testo e accordi; il nuovo testo viene salvato come bozza su questo computer finché non completi la pagina.",
  "pages.loading": "Caricamento delle pagine…",
  "pages.empty": "Questo arrangiamento non ha ancora pagine.",
  "pages.new": "Nuova pagina",
  "pages.listLabel": "Pagine nell'ordine del palco",
  "pages.number": "Pagina {n}",
  "pages.emptyPreview": "(pagina vuota)",
  "pages.canvasPreview": "(pagina canvas)",
  "pages.open": "Modifica",
  "pages.openLabel": "Modifica la pagina {n}",
  "pages.duplicate": "Duplica",
  "pages.duplicateLabel": "Duplica la pagina {n}",
  "pages.delete": "Elimina…",
  "pages.deleteLabel": "Elimina la pagina {n}",
  "pages.moveUp": "Sposta su",
  "pages.moveUpLabel": "Sposta su la pagina {n}",
  "pages.moveDown": "Sposta giù",
  "pages.moveDownLabel": "Sposta giù la pagina {n}",
  "pages.moved": "Pagina spostata alla posizione {n}.",
  "pages.mark.fits": "Sta sul palco",
  "pages.mark.doesNotFit": "Non sta sul palco",
  "pages.mark.doesNotFitHint":
    "Gli show che usano questa pagina non si possono caricare finché non è corretta.",
  "pages.mark.draft": "Bozza su questo computer",
  "pages.mark.draftDoesNotFit": "La bozza non sta ancora",
  "pages.mark.stale": "Bozza superata",
  "pages.mark.staleHint": "La pagina è stata modificata altrove dopo l'inizio della bozza.",
  "pages.unlistedTitle": "Nuove pagine che sono solo bozze",
  "pages.unlistedHint":
    "Queste pagine esistono solo come bozze su questo computer. Quando stanno sul palco e le completi, vengono aggiunte alla fine.",
  "pages.unlisted": "Nuova pagina (bozza, salvata {when})",

  "pageDelete.title": "Eliminare la pagina {n}?",
  "pageDelete.text": "La pagina va nel cestino. Da lì puoi ripristinarla.",
  "pageDelete.personal":
    "Le note personali dei membri della band su questa pagina vengono conservate e tornano quando ripristini la pagina.",
  "pageDelete.blockedTitle": "La pagina {n} non può essere eliminata",
  "pageDelete.blockedDraft":
    "Questa pagina ha una bozza su questo computer (salvata {when}). Apri la pagina e completa o scarta prima la bozza.",

  "pageEditor.back": "Torna alle pagine",
  "pageEditor.title": "Pagina {n} di “{arrangement}”",
  "pageEditor.titleDraftOnly": "Nuova pagina di “{arrangement}” (bozza)",
  "pageEditor.subtitle": "Brano: {song}",
  "pageEditor.loading": "Caricamento della pagina…",
  "pageEditor.notFound": "Questa pagina non è più nella libreria.",
  "pageEditor.finish": "Completa la pagina",
  "pageEditor.finishing": "Controllo della pagina…",
  "pageEditor.prev": "Pagina precedente",
  "pageEditor.next": "Pagina successiva",
  "pageEditor.discard": "Scarta le modifiche…",
  "pageEditor.editorLabel": "Editor del testo",
  "pageEditor.draftHint":
    "Le tue modifiche vengono salvate come bozza su questo computer mentre scrivi. “Completa la pagina” verifica che la pagina stia sul palco e la rende la versione di tutta la band.",
  "pageEditor.leaveUnsaved":
    "Le tue ultime modifiche non sono ancora state salvate, quindi l'editor resta aperto. Il tuo testo è conservato.",
  "pageEditor.finished": "La pagina è ora la versione della band.",
  "pageEditor.discarded": "Le tue modifiche sono state scartate.",

  "save.idle": "Nessuna modifica",
  "save.pending": "Modifiche non ancora salvate…",
  "save.saving": "Salvataggio…",
  "save.saved": "Salvato alle {time}",
  "save.savedNoDraft": "Salvato (uguale alla versione della band)",
  "save.failed": "Non salvato – nuovo tentativo in corso",
  "save.retry": "Riprova ora",
  "save.failedDetail": "Il tuo testo resta nell'editor. Dettagli: {message}",

  "fit.title": "Controllo palco",
  "fit.ok": "Sta sul palco.",
  "fit.notOk":
    "Non sta sul palco: {n} problemi. Puoi continuare a scrivere – correggili prima di completare la pagina.",
  "fit.notOkOne":
    "Non sta sul palco: 1 problema. Puoi continuare a scrivere – correggilo prima di completare la pagina.",
  "fit.unknown": "La pagina viene controllata a ogni salvataggio della bozza.",
  "fit.clippedRight": "Il testo oltre il bordo destro qui è tagliato, come sul palco.",
  "fit.clippedBottom": "Le righe sotto il bordo inferiore qui sono tagliate, come sul palco.",
  "fit.missingGlyphs":
    "Questi caratteri mancano nel font del palco e sono mostrati con un altro font: {chars}",
  "fit.jumpHint": "Scegli un problema per andare alla sua riga.",
  "problem.line_too_wide": "La riga {line} è larga {px} px di troppo.",
  "problem.too_tall":
    "La pagina è alta {px} px di troppo: accorciala o sposta righe su un'altra pagina.",
  "problem.chords_overlap": "Riga {line}: due accordi si sovrappongono ({a} e {b}).",
  "problem.chord_past_right_edge": "Riga {line}: un accordo supera il bordo destro di {px} px.",
  "problem.outside_frame": "Un elemento è {px} px fuori dalla cornice.",
  "problem.invalid": "Riga {line}: la pagina non è valida ({detail}).",
  "problem.invalidPage": "La pagina non è valida ({detail}).",

  "fitDialog.title": "Questa pagina non sta sul palco",
  "fitDialog.text":
    "Non può ancora diventare la versione della band. L'ultima versione che sta resta attiva per tutti.",
  "fitDialog.fix": "Correggi ora",
  "fitDialog.keep": "Tieni come bozza",
  "fitDialog.keepHint": "La bozza resta solo su questo computer; puoi completarla più tardi.",
  "fitDialog.discard": "Scarta le mie modifiche…",

  "discardDialog.title": "Scartare le tue modifiche a questa pagina?",
  "discardDialog.text":
    "La tua bozza viene eliminata. Non si può annullare. La pagina torna alla versione della band.",
  "discardDialog.textDraftOnly":
    "La tua bozza viene eliminata. Non si può annullare. Questa pagina non è nella libreria, quindi sparirà.",
  "discardDialog.cancel": "Tieni le mie modifiche",
  "discardDialog.confirm": "Scarta le modifiche",

  "stale.title": "Questa pagina è stata modificata altrove",
  "stale.text":
    "La versione della band di questa pagina è cambiata dopo l'inizio della tua bozza (per esempio con un'importazione). Confronta le due versioni e scegli quale tenere.",
  "stale.mine": "La tua bozza (la stai modificando)",
  "stale.library": "La versione attuale della band",
  "stale.libraryGone": "La pagina non è più nella libreria.",
  "stale.keepMine": "Tieni la mia…",
  "stale.discardMine": "Scarta la mia…",
  "stale.later": "Decidi più tardi (tieni come bozza)",
  "keepMine.title": "Sostituire la versione della band con la tua bozza?",
  "keepMine.text":
    "La tua bozza sostituisce la versione più recente di questa pagina per tutta la band. Puoi annullare dopo.",
  "keepMine.confirm": "Tieni la mia",
  "keepMine.cancel": "Annulla",

  "action.create_page": "Pagina {page} di “{arrangement}” (“{song}”) creata",
  "action.duplicate_page": "Pagina {page} di “{arrangement}” (“{song}”) creata come copia",
  "action.delete_page": "Pagina {page} di “{arrangement}” (“{song}”) spostata nel cestino",
  "action.reorder_pages": "Pagine di “{arrangement}” (“{song}”) riordinate",
  "action.update_page": "Pagina {page} di “{arrangement}” (“{song}”) salvata per la band",
  "trash.page": "Pagina {page} di “{arrangement}” (“{song}”)",

  "error.does_not_fit": "Questa pagina non sta sul palco.",

  "unfit.title": "Pagine che non stanno sul palco: {n}",
  "unfit.note":
    "Vengono importate, ma gli show che le usano non si possono caricare finché non sono corrette nell'editor delle pagine.",
  "unfit.item": "“{song}” – “{arrangement}”, pagina {page}: {problem}",
  "unfit.more": "… e altre {n}.",
  "outcome.unfit":
    "Pagine importate che non stanno sul palco: {n}. Gli show che le usano non si possono caricare finché non sono corrette nell'editor delle pagine.",
};

// es: draft – native-speaker review required before release (ADR-0016).
export const pagesEs: Record<PagesKey, string> = {
  "arrangements.openPages": "Páginas…",
  "arrangements.openPagesLabel": "Páginas de «{name}»",
  "settings.voices": "Voces",
  "settings.voicesHint":
    "Los nombres aparecen en la barra de herramientas del editor de letras. Intro o salir del campo guarda un nombre, Esc lo restablece. Los colores vienen con los datos de la banda.",
  "settings.voiceLabel": "Voz {n}",
  "settings.voiceColor": "Color {color}",
  "settings.voiceStale":
    "Los ajustes de la banda se cambiaron en otro lugar. Se muestran los actuales; el nombre escrito se conserva: pulsa Intro para guardarlo de nuevo.",

  "pages.back": "Volver a la canción",
  "pages.title": "Páginas de «{arrangement}»",
  "pages.subtitle": "Canción: {song}",
  "pages.intro":
    "Cada página es una pantalla en el escenario. Abre una página para editar su letra y sus acordes; el texto nuevo se guarda como borrador en este ordenador hasta que termines la página.",
  "pages.loading": "Cargando las páginas…",
  "pages.empty": "Este arreglo todavía no tiene páginas.",
  "pages.new": "Nueva página",
  "pages.listLabel": "Páginas en el orden del escenario",
  "pages.number": "Página {n}",
  "pages.emptyPreview": "(página vacía)",
  "pages.canvasPreview": "(página de lienzo)",
  "pages.open": "Editar",
  "pages.openLabel": "Editar la página {n}",
  "pages.duplicate": "Duplicar",
  "pages.duplicateLabel": "Duplicar la página {n}",
  "pages.delete": "Eliminar…",
  "pages.deleteLabel": "Eliminar la página {n}",
  "pages.moveUp": "Subir",
  "pages.moveUpLabel": "Subir la página {n}",
  "pages.moveDown": "Bajar",
  "pages.moveDownLabel": "Bajar la página {n}",
  "pages.moved": "Página movida a la posición {n}.",
  "pages.mark.fits": "Cabe en el escenario",
  "pages.mark.doesNotFit": "No cabe en el escenario",
  "pages.mark.doesNotFitHint":
    "Los conciertos que usan esta página no se pueden cargar hasta que se corrija.",
  "pages.mark.draft": "Borrador en este ordenador",
  "pages.mark.draftDoesNotFit": "El borrador todavía no cabe",
  "pages.mark.stale": "Borrador desactualizado",
  "pages.mark.staleHint": "La página se cambió en otro lugar después de empezar el borrador.",
  "pages.unlistedTitle": "Páginas nuevas que solo son borradores",
  "pages.unlistedHint":
    "Estas páginas solo existen como borradores en este ordenador. Cuando quepan en el escenario y las termines, se añaden al final.",
  "pages.unlisted": "Página nueva (borrador, guardado {when})",

  "pageDelete.title": "¿Eliminar la página {n}?",
  "pageDelete.text": "La página va a la papelera. Puedes restaurarla desde allí.",
  "pageDelete.personal":
    "Las notas personales de los miembros sobre esta página se conservan y vuelven al restaurar la página.",
  "pageDelete.blockedTitle": "La página {n} no se puede eliminar",
  "pageDelete.blockedDraft":
    "Esta página tiene un borrador en este ordenador (guardado {when}). Abre la página y termina o descarta primero el borrador.",

  "pageEditor.back": "Volver a las páginas",
  "pageEditor.title": "Página {n} de «{arrangement}»",
  "pageEditor.titleDraftOnly": "Página nueva de «{arrangement}» (borrador)",
  "pageEditor.subtitle": "Canción: {song}",
  "pageEditor.loading": "Cargando la página…",
  "pageEditor.notFound": "Esta página ya no está en la biblioteca.",
  "pageEditor.finish": "Terminar la página",
  "pageEditor.finishing": "Comprobando la página…",
  "pageEditor.prev": "Página anterior",
  "pageEditor.next": "Página siguiente",
  "pageEditor.discard": "Descartar los cambios…",
  "pageEditor.editorLabel": "Editor de letra",
  "pageEditor.draftHint":
    "Tus cambios se guardan como borrador en este ordenador mientras escribes. «Terminar la página» comprueba que la página cabe en el escenario y la convierte en la versión de toda la banda.",
  "pageEditor.leaveUnsaved":
    "Tus últimos cambios todavía no se han podido guardar, así que el editor sigue abierto. Tu texto se conserva.",
  "pageEditor.finished": "La página es ahora la versión de la banda.",
  "pageEditor.discarded": "Tus cambios se han descartado.",

  "save.idle": "Sin cambios",
  "save.pending": "Cambios todavía sin guardar…",
  "save.saving": "Guardando…",
  "save.saved": "Guardado a las {time}",
  "save.savedNoDraft": "Guardado (igual que la versión de la banda)",
  "save.failed": "Sin guardar – reintentando",
  "save.retry": "Reintentar ahora",
  "save.failedDetail": "Tu texto se queda en el editor. Detalles: {message}",

  "fit.title": "Comprobación de escenario",
  "fit.ok": "Cabe en el escenario.",
  "fit.notOk":
    "No cabe en el escenario: {n} problemas. Puedes seguir escribiendo – corrígelos antes de terminar la página.",
  "fit.notOkOne":
    "No cabe en el escenario: 1 problema. Puedes seguir escribiendo – corrígelo antes de terminar la página.",
  "fit.unknown": "La página se comprueba cada vez que se guarda el borrador.",
  "fit.clippedRight": "El texto que pasa del borde derecho se corta aquí, como en el escenario.",
  "fit.clippedBottom":
    "Las líneas por debajo del borde inferior se cortan aquí, como en el escenario.",
  "fit.missingGlyphs":
    "Estos caracteres no están en la fuente del escenario y se muestran con otra fuente: {chars}",
  "fit.jumpHint": "Elige un problema para ir a su línea.",
  "problem.line_too_wide": "La línea {line} es {px} px demasiado ancha.",
  "problem.too_tall": "La página es {px} px demasiado alta: acórtala o pasa líneas a otra página.",
  "problem.chords_overlap": "Línea {line}: dos acordes se solapan ({a} y {b}).",
  "problem.chord_past_right_edge": "Línea {line}: un acorde sobresale {px} px del borde derecho.",
  "problem.outside_frame": "Un elemento está {px} px fuera del marco.",
  "problem.invalid": "Línea {line}: la página no es válida ({detail}).",
  "problem.invalidPage": "La página no es válida ({detail}).",

  "fitDialog.title": "Esta página no cabe en el escenario",
  "fitDialog.text":
    "Todavía no puede ser la versión de la banda. La última versión que cabe sigue activa para todos.",
  "fitDialog.fix": "Corregir ahora",
  "fitDialog.keep": "Guardar como borrador",
  "fitDialog.keepHint": "El borrador se queda solo en este ordenador; puedes terminarlo más tarde.",
  "fitDialog.discard": "Descartar mis cambios…",

  "discardDialog.title": "¿Descartar tus cambios en esta página?",
  "discardDialog.text":
    "Tu borrador se elimina. No se puede deshacer. La página vuelve a la versión de la banda.",
  "discardDialog.textDraftOnly":
    "Tu borrador se elimina. No se puede deshacer. Esta página no está en la biblioteca, así que desaparecerá.",
  "discardDialog.cancel": "Conservar mis cambios",
  "discardDialog.confirm": "Descartar los cambios",

  "stale.title": "Esta página se cambió en otro lugar",
  "stale.text":
    "La versión de la banda de esta página cambió después de empezar tu borrador (por ejemplo con una importación). Compara ambas versiones y elige cuál conservar.",
  "stale.mine": "Tu borrador (lo estás editando)",
  "stale.library": "La versión actual de la banda",
  "stale.libraryGone": "La página ya no está en la biblioteca.",
  "stale.keepMine": "Conservar la mía…",
  "stale.discardMine": "Descartar la mía…",
  "stale.later": "Decidir más tarde (guardar como borrador)",
  "keepMine.title": "¿Sustituir la versión de la banda por tu borrador?",
  "keepMine.text":
    "Tu borrador sustituye la versión más reciente de esta página para toda la banda. Puedes deshacerlo después.",
  "keepMine.confirm": "Conservar la mía",
  "keepMine.cancel": "Cancelar",

  "action.create_page": "Página {page} de «{arrangement}» («{song}») creada",
  "action.duplicate_page": "Página {page} de «{arrangement}» («{song}») creada como copia",
  "action.delete_page": "Página {page} de «{arrangement}» («{song}») movida a la papelera",
  "action.reorder_pages": "Páginas de «{arrangement}» («{song}») reordenadas",
  "action.update_page": "Página {page} de «{arrangement}» («{song}») guardada para la banda",
  "trash.page": "Página {page} de «{arrangement}» («{song}»)",

  "error.does_not_fit": "Esta página no cabe en el escenario.",

  "unfit.title": "Páginas que no caben en el escenario: {n}",
  "unfit.note":
    "Se importan, pero los conciertos que las usan no se pueden cargar hasta que se corrijan en el editor de páginas.",
  "unfit.item": "«{song}» – «{arrangement}», página {page}: {problem}",
  "unfit.more": "… y {n} más.",
  "outcome.unfit":
    "Páginas importadas que no caben en el escenario: {n}. Los conciertos que las usan no se pueden cargar hasta que se corrijan en el editor de páginas.",
};
