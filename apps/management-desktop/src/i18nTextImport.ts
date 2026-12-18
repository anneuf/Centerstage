// UI strings of the text / ChordPro import (M3.3d): the import screen, notes about what was not
// imported, metadata suggestions, refusals of the file and the undo text. Merged into the
// tables of i18n.ts (one `MessageKey` type). Every locale is typed against the `en` keys.
// fr/it/es: drafts – native-speaker review required before release (ADR-0016).

export const textImportEn = {
  "pages.importText": "Import text…",
  "action.import_text": "Text imported into “{arrangement}” (“{song}”)",

  // Refusals of the file (nothing was imported)
  "error.too_large": "The file is too large to be song text (at most 1 MB).",
  "error.binary": "The file is not a text file.",
  "error.invalid_encoding": "The file's text encoding is damaged.",
  "error.empty": "The file has no text.",
  "error.too_many_lines": "The file has too many lines for one song.",
  "error.too_many_pages": "The text would give too many pages for one song.",

  "textImport.cancelled": "No file was chosen. Nothing was imported.",
  "textImport.back": "Back to the pages (nothing is imported)",
  "textImport.title": "Import “{file}”",
  "textImport.subtitle": "Into the arrangement “{arrangement}”",
  "textImport.intro":
    "Check the proposed pages. Each page is one screen on the stage; move the page breaks until every page reads well. Nothing is saved until you choose Import.",
  "textImport.formatLabel": "Read the file as",
  "textImport.format.auto": "Automatic",
  "textImport.format.autoAs": "Automatic ({format})",
  "textImport.format.text": "Plain text",
  "textImport.format.chordpro": "ChordPro",
  "textImport.formatHint": "Changing the format reads the file again and proposes new page breaks.",
  "textImport.encoding": "Characters read as: {encoding}",
  "textImport.encoding.utf8Bom": "UTF-8 (with byte order mark)",
  "textImport.encoding.windows1252": "Windows-1252 (Western European)",

  "textImport.pagesTitle": "Proposed pages",
  "textImport.pagesLabel": "Proposed pages in stage order",
  "textImport.breaksHint":
    "Breaks fall between blocks of lines where possible. Move a break by one line, remove it, or add one before any line of a page.",
  "textImport.pageTitleOne": "Page {n} · line {from}",
  "textImport.pageTitle": "Page {n} · lines {from}–{to}",
  "textImport.becomesDraft": "It is imported as a draft to fix in the page editor.",
  "textImport.missingGlyphs": "Not in the stage font: {chars}",
  "textImport.breakLabel": "Page break before page {n}",
  "textImport.breakAt": "Page break before line {line}",
  "textImport.breakUp": "One line earlier",
  "textImport.breakDown": "One line later",
  "textImport.breakRemove": "Remove break",
  "textImport.breakUpLabel": "Move the break before page {n} one line earlier",
  "textImport.breakDownLabel": "Move the break before page {n} one line later",
  "textImport.breakRemoveLabel": "Remove the break before page {n}",
  "textImport.snapHint": "This break splits a block.",
  "textImport.snap": "To line {line}",
  "textImport.snapLabel": "Move the break before page {n} to the block start at line {line}",
  "textImport.addBreakLabel": "New break in page {n} before",
  "textImport.lineOption": "line {line}: {text}",
  "textImport.addBreak": "Add break",

  "textImport.notesTitle": "Not imported or changed",
  "textImport.notesHint": "Nothing is dropped silently: these parts of the file are not page text.",
  "textImport.noteLine": "Line {line}: {text}",
  "textImport.note.directive_not_imported":
    "“{text}” is not imported (the page has no place for it).",
  "textImport.note.unknown_directive": "Unknown directive “{text}” – not imported.",
  "textImport.note.file_comment": "Comment in the file “{text}” – not imported.",
  "textImport.note.chorus_reference":
    "“{text}” (repeat the chorus) has no text of its own – not imported.",
  "textImport.note.bracket_kept_as_text": "“{text}” is not a chord – kept as text.",
  "textImport.note.chords_share_position":
    "Two chords on one character (“{text}”) – both kept; the stage check marks them.",
  "textImport.note.unclosed_section":
    "A section is not closed before the end of the file: “{text}”.",
  "textImport.note.control_characters_removed": "{count} control characters removed (not text).",
  "textImport.note.chord_line_converted": "Chord line “{text}” became chords on the next line.",
  "textImport.note.lyric_line_extended":
    "{count} spaces added so that a chord past the end of the line keeps its place.",
  "textImport.note.other": "{code}: “{text}”",

  "textImport.metaTitle": "Song details in the file",
  "textImport.metaHint":
    "The import never changes the song. Apply a value to copy it into the song's details (can be undone).",
  "textImport.meta.title": "Title",
  "textImport.meta.subtitle": "Subtitle",
  "textImport.meta.artist": "Artist",
  "textImport.meta.key": "Key",
  "textImport.meta.tempo": "Tempo (BPM)",
  "textImport.meta.time": "Time signature",
  "textImport.metaNoField": "Shown only – songs have no subtitle field.",
  "textImport.metaNone": "The song has none yet.",
  "textImport.metaCurrent": "Now: {value}",
  "textImport.metaApply": "Apply",
  "textImport.metaApplyLabel": "Apply {field} “{value}” to the song",
  "textImport.metaApplied": "In the song",
  "textImport.metaRefused": "The song does not accept this value; enter it in the song editor.",

  "textImport.finishTitle": "Import",
  "textImport.positionLegend": "Where the new pages go",
  "textImport.positionEnd": "After the last page",
  "textImport.positionAfter": "Elsewhere:",
  "textImport.positionStart": "Before the first page",
  "textImport.positionAfterPage": "After page {n}",
  "textImport.summaryOne": "1 page; it goes to the library.",
  "textImport.summaryOneDraft": "1 page; it doesn't fit the stage yet and becomes a draft to fix.",
  "textImport.doneOne": "Imported from “{file}”: 1 page added to the library.",
  "textImport.doneNone":
    "Imported from “{file}”: no page fits the stage yet, so none was added to the library.",
  "textImport.doneDraftsOne":
    "1 page doesn't fit the stage yet and was kept as a draft – open it below to fix it.",
  "textImport.summaryAll": "{n} pages, all go to the library.",
  "textImport.summary":
    "{n} pages: {library} to the library, {drafts} as drafts to fix (they don't fit the stage yet).",
  "textImport.draftsHint":
    "Drafts stay on this computer and are listed with the pages; open them to fix them. Undoing the import keeps them.",
  "textImport.import": "Import",
  "textImport.leaveTitle": "Leave the import?",
  "textImport.leaveText":
    "You changed page breaks. Nothing has been imported yet; if you leave now, your breaks are not kept.",
  "textImport.leaveKeep": "Stay here",
  "textImport.leaveLeave": "Leave without importing",
  "textImport.cancel": "Cancel",
  "textImport.done": "Imported from “{file}”: {library} pages added to the library.",
  "textImport.doneDrafts":
    "{drafts} pages don't fit the stage yet and were kept as drafts – open them below to fix them.",
  "textImport.error.replaced":
    "This import was replaced by another file or format. Go back and choose the file again.",
  "textImport.error.listChanged":
    "The pages of this arrangement changed meanwhile. Check where the new pages go and import again.",
  "textImport.error.songChanged":
    "The song was changed meanwhile. Its current details are shown; apply the value again.",
} as const;

export type TextImportKey = keyof typeof textImportEn;

export const textImportDe: Record<TextImportKey, string> = {
  "pages.importText": "Text importieren…",
  "action.import_text": "Text in „{arrangement}“ („{song}“) importiert",

  "error.too_large": "Die Datei ist zu groß für einen Songtext (höchstens 1 MB).",
  "error.binary": "Die Datei ist keine Textdatei.",
  "error.invalid_encoding": "Die Zeichenkodierung der Datei ist beschädigt.",
  "error.empty": "Die Datei enthält keinen Text.",
  "error.too_many_lines": "Die Datei hat zu viele Zeilen für einen Song.",
  "error.too_many_pages": "Der Text ergäbe zu viele Seiten für einen Song.",

  "textImport.cancelled": "Keine Datei gewählt. Es wurde nichts importiert.",
  "textImport.back": "Zurück zu den Seiten (nichts wird importiert)",
  "textImport.title": "„{file}“ importieren",
  "textImport.subtitle": "In das Arrangement „{arrangement}“",
  "textImport.intro":
    "Prüfe die vorgeschlagenen Seiten. Jede Seite ist ein Bildschirm auf der Bühne; verschiebe die Seitenumbrüche, bis sich jede Seite gut liest. Gespeichert wird erst mit „Importieren“.",
  "textImport.formatLabel": "Datei lesen als",
  "textImport.format.auto": "Automatisch",
  "textImport.format.autoAs": "Automatisch ({format})",
  "textImport.format.text": "Reiner Text",
  "textImport.format.chordpro": "ChordPro",
  "textImport.formatHint":
    "Ein anderes Format liest die Datei neu und schlägt neue Seitenumbrüche vor.",
  "textImport.encoding": "Zeichen gelesen als: {encoding}",
  "textImport.encoding.utf8Bom": "UTF-8 (mit Byte-Order-Mark)",
  "textImport.encoding.windows1252": "Windows-1252 (Westeuropäisch)",

  "textImport.pagesTitle": "Vorgeschlagene Seiten",
  "textImport.pagesLabel": "Vorgeschlagene Seiten in Bühnenreihenfolge",
  "textImport.breaksHint":
    "Umbrüche liegen wo möglich zwischen Zeilenblöcken. Verschiebe einen Umbruch um eine Zeile, entferne ihn oder füge vor einer beliebigen Zeile einer Seite einen hinzu.",
  "textImport.pageTitleOne": "Seite {n} · Zeile {from}",
  "textImport.pageTitle": "Seite {n} · Zeilen {from}–{to}",
  "textImport.becomesDraft": "Sie wird als Entwurf importiert und im Seiteneditor angepasst.",
  "textImport.missingGlyphs": "Nicht in der Bühnenschrift: {chars}",
  "textImport.breakLabel": "Seitenumbruch vor Seite {n}",
  "textImport.breakAt": "Seitenumbruch vor Zeile {line}",
  "textImport.breakUp": "Eine Zeile früher",
  "textImport.breakDown": "Eine Zeile später",
  "textImport.breakRemove": "Umbruch entfernen",
  "textImport.breakUpLabel": "Umbruch vor Seite {n} eine Zeile früher setzen",
  "textImport.breakDownLabel": "Umbruch vor Seite {n} eine Zeile später setzen",
  "textImport.breakRemoveLabel": "Umbruch vor Seite {n} entfernen",
  "textImport.snapHint": "Dieser Umbruch teilt einen Block.",
  "textImport.snap": "Auf Zeile {line}",
  "textImport.snapLabel": "Umbruch vor Seite {n} auf den Blockanfang in Zeile {line} setzen",
  "textImport.addBreakLabel": "Neuer Umbruch in Seite {n} vor",
  "textImport.lineOption": "Zeile {line}: {text}",
  "textImport.addBreak": "Umbruch einfügen",

  "textImport.notesTitle": "Nicht importiert oder geändert",
  "textImport.notesHint":
    "Nichts geht stillschweigend verloren: Diese Teile der Datei sind kein Seitentext.",
  "textImport.noteLine": "Zeile {line}: {text}",
  "textImport.note.directive_not_imported":
    "„{text}“ wird nicht importiert (die Seite hat keinen Platz dafür).",
  "textImport.note.unknown_directive": "Unbekannte Anweisung „{text}“ – nicht importiert.",
  "textImport.note.file_comment": "Kommentar in der Datei „{text}“ – nicht importiert.",
  "textImport.note.chorus_reference":
    "„{text}“ (Refrain wiederholen) hat keinen eigenen Text – nicht importiert.",
  "textImport.note.bracket_kept_as_text": "„{text}“ ist kein Akkord – als Text übernommen.",
  "textImport.note.chords_share_position":
    "Zwei Akkorde auf einem Zeichen („{text}“) – beide übernommen; die Bühnenprüfung markiert sie.",
  "textImport.note.unclosed_section":
    "Ein Abschnitt ist vor dem Dateiende nicht geschlossen: „{text}“.",
  "textImport.note.control_characters_removed": "{count} Steuerzeichen entfernt (kein Text).",
  "textImport.note.chord_line_converted":
    "Akkordzeile „{text}“ wurde zu Akkorden auf der nächsten Zeile.",
  "textImport.note.lyric_line_extended":
    "{count} Leerzeichen ergänzt, damit ein Akkord hinter dem Zeilenende seinen Platz behält.",
  "textImport.note.other": "{code}: „{text}“",

  "textImport.metaTitle": "Songangaben in der Datei",
  "textImport.metaHint":
    "Der Import ändert den Song nie. „Übernehmen“ kopiert einen Wert in die Songangaben (rückgängig machbar).",
  "textImport.meta.title": "Titel",
  "textImport.meta.subtitle": "Untertitel",
  "textImport.meta.artist": "Interpret",
  "textImport.meta.key": "Tonart",
  "textImport.meta.tempo": "Tempo (BPM)",
  "textImport.meta.time": "Taktart",
  "textImport.metaNoField": "Nur angezeigt – Songs haben kein Untertitelfeld.",
  "textImport.metaNone": "Der Song hat noch keinen Wert.",
  "textImport.metaCurrent": "Jetzt: {value}",
  "textImport.metaApply": "Übernehmen",
  "textImport.metaApplyLabel": "{field} „{value}“ in den Song übernehmen",
  "textImport.metaApplied": "Im Song",
  "textImport.metaRefused": "Der Song nimmt diesen Wert nicht an; trage ihn im Songeditor ein.",

  "textImport.finishTitle": "Importieren",
  "textImport.positionLegend": "Wohin die neuen Seiten kommen",
  "textImport.positionEnd": "Nach der letzten Seite",
  "textImport.positionAfter": "An anderer Stelle:",
  "textImport.positionStart": "Vor der ersten Seite",
  "textImport.positionAfterPage": "Nach Seite {n}",
  "textImport.summaryOne": "1 Seite; sie kommt in die Bibliothek.",
  "textImport.summaryOneDraft":
    "1 Seite; sie passt noch nicht auf die Bühne und wird ein Entwurf zum Anpassen.",
  "textImport.doneOne": "Aus „{file}“ importiert: 1 Seite in die Bibliothek aufgenommen.",
  "textImport.doneNone":
    "Aus „{file}“ importiert: Noch keine Seite passt auf die Bühne, daher wurde keine in die Bibliothek aufgenommen.",
  "textImport.doneDraftsOne":
    "1 Seite passt noch nicht auf die Bühne und wurde als Entwurf behalten – öffne sie unten zum Anpassen.",
  "textImport.summaryAll": "{n} Seiten, alle kommen in die Bibliothek.",
  "textImport.summary":
    "{n} Seiten: {library} in die Bibliothek, {drafts} als Entwürfe zum Anpassen (sie passen noch nicht auf die Bühne).",
  "textImport.draftsHint":
    "Entwürfe bleiben auf diesem Computer und stehen bei den Seiten; öffne sie zum Anpassen. Rückgängig machen des Imports behält sie.",
  "textImport.import": "Importieren",
  "textImport.leaveTitle": "Import verlassen?",
  "textImport.leaveText":
    "Du hast Seitenumbrüche geändert. Es wurde noch nichts importiert; wenn du jetzt gehst, werden deine Umbrüche nicht behalten.",
  "textImport.leaveKeep": "Hierbleiben",
  "textImport.leaveLeave": "Ohne Import verlassen",
  "textImport.cancel": "Abbrechen",
  "textImport.done": "Aus „{file}“ importiert: {library} Seiten in die Bibliothek aufgenommen.",
  "textImport.doneDrafts":
    "{drafts} Seiten passen noch nicht auf die Bühne und wurden als Entwürfe behalten – öffne sie unten zum Anpassen.",
  "textImport.error.replaced":
    "Dieser Import wurde durch eine andere Datei oder ein anderes Format ersetzt. Geh zurück und wähle die Datei erneut.",
  "textImport.error.listChanged":
    "Die Seiten dieses Arrangements wurden inzwischen geändert. Prüfe, wohin die neuen Seiten kommen, und importiere erneut.",
  "textImport.error.songChanged":
    "Der Song wurde inzwischen geändert. Seine aktuellen Angaben werden angezeigt; übernimm den Wert erneut.",
};

export const textImportFr: Record<TextImportKey, string> = {
  "pages.importText": "Importer un texte…",
  "action.import_text": "Texte importé dans « {arrangement} » (« {song} »)",

  "error.too_large": "Le fichier est trop volumineux pour un texte de morceau (1 Mo au plus).",
  "error.binary": "Le fichier n’est pas un fichier texte.",
  "error.invalid_encoding": "L’encodage des caractères du fichier est endommagé.",
  "error.empty": "Le fichier ne contient aucun texte.",
  "error.too_many_lines": "Le fichier a trop de lignes pour un morceau.",
  "error.too_many_pages": "Le texte donnerait trop de pages pour un morceau.",

  "textImport.cancelled": "Aucun fichier choisi. Rien n’a été importé.",
  "textImport.back": "Retour aux pages (rien n’est importé)",
  "textImport.title": "Importer « {file} »",
  "textImport.subtitle": "Dans l’arrangement « {arrangement} »",
  "textImport.intro":
    "Vérifiez les pages proposées. Chaque page est un écran sur scène ; déplacez les sauts de page jusqu’à ce que chaque page se lise bien. Rien n’est enregistré avant « Importer ».",
  "textImport.formatLabel": "Lire le fichier comme",
  "textImport.format.auto": "Automatique",
  "textImport.format.autoAs": "Automatique ({format})",
  "textImport.format.text": "Texte brut",
  "textImport.format.chordpro": "ChordPro",
  "textImport.formatHint":
    "Changer de format relit le fichier et propose de nouveaux sauts de page.",
  "textImport.encoding": "Caractères lus en : {encoding}",
  "textImport.encoding.utf8Bom": "UTF-8 (avec indicateur d’ordre des octets)",
  "textImport.encoding.windows1252": "Windows-1252 (Europe occidentale)",

  "textImport.pagesTitle": "Pages proposées",
  "textImport.pagesLabel": "Pages proposées dans l’ordre de scène",
  "textImport.breaksHint":
    "Les sauts tombent si possible entre des blocs de lignes. Déplacez un saut d’une ligne, supprimez-le ou ajoutez-en un avant n’importe quelle ligne d’une page.",
  "textImport.pageTitleOne": "Page {n} · ligne {from}",
  "textImport.pageTitle": "Page {n} · lignes {from}–{to}",
  "textImport.becomesDraft": "Elle est importée comme brouillon à corriger dans l’éditeur de page.",
  "textImport.missingGlyphs": "Absent de la police de scène : {chars}",
  "textImport.breakLabel": "Saut de page avant la page {n}",
  "textImport.breakAt": "Saut de page avant la ligne {line}",
  "textImport.breakUp": "Une ligne plus tôt",
  "textImport.breakDown": "Une ligne plus tard",
  "textImport.breakRemove": "Supprimer le saut",
  "textImport.breakUpLabel": "Avancer d’une ligne le saut avant la page {n}",
  "textImport.breakDownLabel": "Reculer d’une ligne le saut avant la page {n}",
  "textImport.breakRemoveLabel": "Supprimer le saut avant la page {n}",
  "textImport.snapHint": "Ce saut coupe un bloc.",
  "textImport.snap": "À la ligne {line}",
  "textImport.snapLabel": "Placer le saut avant la page {n} au début de bloc, ligne {line}",
  "textImport.addBreakLabel": "Nouveau saut dans la page {n} avant",
  "textImport.lineOption": "ligne {line} : {text}",
  "textImport.addBreak": "Ajouter un saut",

  "textImport.notesTitle": "Non importé ou modifié",
  "textImport.notesHint":
    "Rien ne disparaît en silence : ces parties du fichier ne sont pas du texte de page.",
  "textImport.noteLine": "Ligne {line} : {text}",
  "textImport.note.directive_not_imported":
    "« {text} » n’est pas importé (la page n’a pas de place pour cela).",
  "textImport.note.unknown_directive": "Directive inconnue « {text} » – non importée.",
  "textImport.note.file_comment": "Commentaire du fichier « {text} » – non importé.",
  "textImport.note.chorus_reference":
    "« {text} » (reprendre le refrain) n’a pas de texte propre – non importé.",
  "textImport.note.bracket_kept_as_text": "« {text} » n’est pas un accord – conservé comme texte.",
  "textImport.note.chords_share_position":
    "Deux accords sur un caractère (« {text} ») – les deux conservés ; le contrôle de scène les signale.",
  "textImport.note.unclosed_section":
    "Une section n’est pas fermée avant la fin du fichier : « {text} ».",
  "textImport.note.control_characters_removed":
    "{count} caractères de contrôle supprimés (pas du texte).",
  "textImport.note.chord_line_converted":
    "La ligne d’accords « {text} » est devenue des accords sur la ligne suivante.",
  "textImport.note.lyric_line_extended":
    "{count} espaces ajoutées pour qu’un accord après la fin de la ligne garde sa place.",
  "textImport.note.other": "{code} : « {text} »",

  "textImport.metaTitle": "Informations de morceau dans le fichier",
  "textImport.metaHint":
    "L’import ne modifie jamais le morceau. « Appliquer » copie une valeur dans les informations du morceau (annulable).",
  "textImport.meta.title": "Titre",
  "textImport.meta.subtitle": "Sous-titre",
  "textImport.meta.artist": "Artiste",
  "textImport.meta.key": "Tonalité",
  "textImport.meta.tempo": "Tempo (BPM)",
  "textImport.meta.time": "Mesure",
  "textImport.metaNoField": "Affiché seulement – les morceaux n’ont pas de champ sous-titre.",
  "textImport.metaNone": "Le morceau n’en a pas encore.",
  "textImport.metaCurrent": "Actuellement : {value}",
  "textImport.metaApply": "Appliquer",
  "textImport.metaApplyLabel": "Appliquer {field} « {value} » au morceau",
  "textImport.metaApplied": "Dans le morceau",
  "textImport.metaRefused":
    "Le morceau n’accepte pas cette valeur ; saisissez-la dans l’éditeur de morceau.",

  "textImport.finishTitle": "Importer",
  "textImport.positionLegend": "Où vont les nouvelles pages",
  "textImport.positionEnd": "Après la dernière page",
  "textImport.positionAfter": "Ailleurs :",
  "textImport.positionStart": "Avant la première page",
  "textImport.positionAfterPage": "Après la page {n}",
  "textImport.summaryOne": "1 page ; elle va dans la bibliothèque.",
  "textImport.summaryOneDraft":
    "1 page ; elle ne tient pas encore sur scène et devient un brouillon à corriger.",
  "textImport.doneOne": "Importé de « {file} » : 1 page ajoutée à la bibliothèque.",
  "textImport.doneNone":
    "Importé de « {file} » : aucune page ne tient encore sur scène, aucune n’a donc été ajoutée à la bibliothèque.",
  "textImport.doneDraftsOne":
    "1 page ne tient pas encore sur scène et est gardée comme brouillon – ouvrez-la ci-dessous pour la corriger.",
  "textImport.summaryAll": "{n} pages, toutes vont dans la bibliothèque.",
  "textImport.summary":
    "{n} pages : {library} dans la bibliothèque, {drafts} comme brouillons à corriger (elles ne tiennent pas encore sur scène).",
  "textImport.draftsHint":
    "Les brouillons restent sur cet ordinateur et figurent avec les pages ; ouvrez-les pour les corriger. Annuler l’import les conserve.",
  "textImport.import": "Importer",
  "textImport.leaveTitle": "Quitter l’import ?",
  "textImport.leaveText":
    "Vous avez modifié des sauts de page. Rien n’a encore été importé ; si vous partez maintenant, vos sauts ne sont pas conservés.",
  "textImport.leaveKeep": "Rester ici",
  "textImport.leaveLeave": "Quitter sans importer",
  "textImport.cancel": "Annuler",
  "textImport.done": "Importé de « {file} » : {library} pages ajoutées à la bibliothèque.",
  "textImport.doneDrafts":
    "{drafts} pages ne tiennent pas encore sur scène et sont gardées comme brouillons – ouvrez-les ci-dessous pour les corriger.",
  "textImport.error.replaced":
    "Cet import a été remplacé par un autre fichier ou format. Revenez en arrière et choisissez de nouveau le fichier.",
  "textImport.error.listChanged":
    "Les pages de cet arrangement ont changé entre-temps. Vérifiez où vont les nouvelles pages et importez de nouveau.",
  "textImport.error.songChanged":
    "Le morceau a été modifié entre-temps. Ses informations actuelles sont affichées ; appliquez de nouveau la valeur.",
};

export const textImportIt: Record<TextImportKey, string> = {
  "pages.importText": "Importa testo…",
  "action.import_text": "Testo importato in “{arrangement}” (“{song}”)",

  "error.too_large": "Il file è troppo grande per il testo di un brano (al massimo 1 MB).",
  "error.binary": "Il file non è un file di testo.",
  "error.invalid_encoding": "La codifica dei caratteri del file è danneggiata.",
  "error.empty": "Il file non contiene testo.",
  "error.too_many_lines": "Il file ha troppe righe per un brano.",
  "error.too_many_pages": "Il testo darebbe troppe pagine per un brano.",

  "textImport.cancelled": "Nessun file scelto. Non è stato importato nulla.",
  "textImport.back": "Torna alle pagine (non si importa nulla)",
  "textImport.title": "Importa “{file}”",
  "textImport.subtitle": "Nell’arrangiamento “{arrangement}”",
  "textImport.intro":
    "Controlla le pagine proposte. Ogni pagina è una schermata sul palco; sposta le interruzioni di pagina finché ogni pagina si legge bene. Nulla viene salvato prima di “Importa”.",
  "textImport.formatLabel": "Leggi il file come",
  "textImport.format.auto": "Automatico",
  "textImport.format.autoAs": "Automatico ({format})",
  "textImport.format.text": "Testo semplice",
  "textImport.format.chordpro": "ChordPro",
  "textImport.formatHint":
    "Cambiare formato rilegge il file e propone nuove interruzioni di pagina.",
  "textImport.encoding": "Caratteri letti come: {encoding}",
  "textImport.encoding.utf8Bom": "UTF-8 (con byte order mark)",
  "textImport.encoding.windows1252": "Windows-1252 (Europa occidentale)",

  "textImport.pagesTitle": "Pagine proposte",
  "textImport.pagesLabel": "Pagine proposte nell’ordine del palco",
  "textImport.breaksHint":
    "Le interruzioni cadono dove possibile tra blocchi di righe. Sposta un’interruzione di una riga, rimuovila o aggiungine una prima di qualsiasi riga di una pagina.",
  "textImport.pageTitleOne": "Pagina {n} · riga {from}",
  "textImport.pageTitle": "Pagina {n} · righe {from}–{to}",
  "textImport.becomesDraft": "Viene importata come bozza da correggere nell’editor di pagina.",
  "textImport.missingGlyphs": "Non presenti nel font del palco: {chars}",
  "textImport.breakLabel": "Interruzione prima della pagina {n}",
  "textImport.breakAt": "Interruzione prima della riga {line}",
  "textImport.breakUp": "Una riga prima",
  "textImport.breakDown": "Una riga dopo",
  "textImport.breakRemove": "Rimuovi interruzione",
  "textImport.breakUpLabel": "Sposta di una riga prima l’interruzione prima della pagina {n}",
  "textImport.breakDownLabel": "Sposta di una riga dopo l’interruzione prima della pagina {n}",
  "textImport.breakRemoveLabel": "Rimuovi l’interruzione prima della pagina {n}",
  "textImport.snapHint": "Questa interruzione divide un blocco.",
  "textImport.snap": "Alla riga {line}",
  "textImport.snapLabel":
    "Sposta l’interruzione prima della pagina {n} all’inizio del blocco alla riga {line}",
  "textImport.addBreakLabel": "Nuova interruzione nella pagina {n} prima di",
  "textImport.lineOption": "riga {line}: {text}",
  "textImport.addBreak": "Aggiungi interruzione",

  "textImport.notesTitle": "Non importato o modificato",
  "textImport.notesHint":
    "Nulla va perso in silenzio: queste parti del file non sono testo di pagina.",
  "textImport.noteLine": "Riga {line}: {text}",
  "textImport.note.directive_not_imported":
    "“{text}” non viene importato (la pagina non ha posto per questo).",
  "textImport.note.unknown_directive": "Direttiva sconosciuta “{text}” – non importata.",
  "textImport.note.file_comment": "Commento nel file “{text}” – non importato.",
  "textImport.note.chorus_reference":
    "“{text}” (ripeti il ritornello) non ha testo proprio – non importato.",
  "textImport.note.bracket_kept_as_text": "“{text}” non è un accordo – mantenuto come testo.",
  "textImport.note.chords_share_position":
    "Due accordi su un carattere (“{text}”) – entrambi mantenuti; il controllo del palco li segnala.",
  "textImport.note.unclosed_section":
    "Una sezione non è chiusa prima della fine del file: “{text}”.",
  "textImport.note.control_characters_removed":
    "{count} caratteri di controllo rimossi (non testo).",
  "textImport.note.chord_line_converted":
    "La riga di accordi “{text}” è diventata accordi sulla riga successiva.",
  "textImport.note.lyric_line_extended":
    "{count} spazi aggiunti perché un accordo oltre la fine della riga mantenga il suo posto.",
  "textImport.note.other": "{code}: “{text}”",

  "textImport.metaTitle": "Dati del brano nel file",
  "textImport.metaHint":
    "L’importazione non modifica mai il brano. “Applica” copia un valore nei dati del brano (annullabile).",
  "textImport.meta.title": "Titolo",
  "textImport.meta.subtitle": "Sottotitolo",
  "textImport.meta.artist": "Artista",
  "textImport.meta.key": "Tonalità",
  "textImport.meta.tempo": "Tempo (BPM)",
  "textImport.meta.time": "Tempo in chiave",
  "textImport.metaNoField": "Solo mostrato – i brani non hanno un campo sottotitolo.",
  "textImport.metaNone": "Il brano non ne ha ancora.",
  "textImport.metaCurrent": "Ora: {value}",
  "textImport.metaApply": "Applica",
  "textImport.metaApplyLabel": "Applica {field} “{value}” al brano",
  "textImport.metaApplied": "Nel brano",
  "textImport.metaRefused":
    "Il brano non accetta questo valore; inseriscilo nell’editor del brano.",

  "textImport.finishTitle": "Importa",
  "textImport.positionLegend": "Dove vanno le nuove pagine",
  "textImport.positionEnd": "Dopo l’ultima pagina",
  "textImport.positionAfter": "Altrove:",
  "textImport.positionStart": "Prima della prima pagina",
  "textImport.positionAfterPage": "Dopo la pagina {n}",
  "textImport.summaryOne": "1 pagina; va nella libreria.",
  "textImport.summaryOneDraft":
    "1 pagina; non entra ancora sul palco e diventa una bozza da correggere.",
  "textImport.doneOne": "Importato da “{file}”: 1 pagina aggiunta alla libreria.",
  "textImport.doneNone":
    "Importato da “{file}”: nessuna pagina entra ancora sul palco, quindi nessuna è stata aggiunta alla libreria.",
  "textImport.doneDraftsOne":
    "1 pagina non entra ancora sul palco ed è stata tenuta come bozza – aprila qui sotto per correggerla.",
  "textImport.summaryAll": "{n} pagine, tutte vanno nella libreria.",
  "textImport.summary":
    "{n} pagine: {library} nella libreria, {drafts} come bozze da correggere (non entrano ancora sul palco).",
  "textImport.draftsHint":
    "Le bozze restano su questo computer e sono elencate con le pagine; aprile per correggerle. Annullare l’importazione le mantiene.",
  "textImport.import": "Importa",
  "textImport.leaveTitle": "Lasciare l’importazione?",
  "textImport.leaveText":
    "Hai cambiato le interruzioni di pagina. Non è stato ancora importato nulla; se esci ora, le tue interruzioni non vengono conservate.",
  "textImport.leaveKeep": "Resta qui",
  "textImport.leaveLeave": "Esci senza importare",
  "textImport.cancel": "Annulla",
  "textImport.done": "Importato da “{file}”: {library} pagine aggiunte alla libreria.",
  "textImport.doneDrafts":
    "{drafts} pagine non entrano ancora sul palco e sono state tenute come bozze – aprile qui sotto per correggerle.",
  "textImport.error.replaced":
    "Questa importazione è stata sostituita da un altro file o formato. Torna indietro e scegli di nuovo il file.",
  "textImport.error.listChanged":
    "Le pagine di questo arrangiamento sono cambiate nel frattempo. Controlla dove vanno le nuove pagine e importa di nuovo.",
  "textImport.error.songChanged":
    "Il brano è stato modificato nel frattempo. Sono mostrati i dati attuali; applica di nuovo il valore.",
};

export const textImportEs: Record<TextImportKey, string> = {
  "pages.importText": "Importar texto…",
  "action.import_text": "Texto importado en «{arrangement}» («{song}»)",

  "error.too_large": "El archivo es demasiado grande para la letra de una canción (máximo 1 MB).",
  "error.binary": "El archivo no es un archivo de texto.",
  "error.invalid_encoding": "La codificación de caracteres del archivo está dañada.",
  "error.empty": "El archivo no contiene texto.",
  "error.too_many_lines": "El archivo tiene demasiadas líneas para una canción.",
  "error.too_many_pages": "El texto daría demasiadas páginas para una canción.",

  "textImport.cancelled": "No se eligió ningún archivo. No se importó nada.",
  "textImport.back": "Volver a las páginas (no se importa nada)",
  "textImport.title": "Importar «{file}»",
  "textImport.subtitle": "En el arreglo «{arrangement}»",
  "textImport.intro":
    "Revisa las páginas propuestas. Cada página es una pantalla en el escenario; mueve los saltos de página hasta que cada página se lea bien. No se guarda nada hasta «Importar».",
  "textImport.formatLabel": "Leer el archivo como",
  "textImport.format.auto": "Automático",
  "textImport.format.autoAs": "Automático ({format})",
  "textImport.format.text": "Texto sin formato",
  "textImport.format.chordpro": "ChordPro",
  "textImport.formatHint":
    "Cambiar el formato vuelve a leer el archivo y propone nuevos saltos de página.",
  "textImport.encoding": "Caracteres leídos como: {encoding}",
  "textImport.encoding.utf8Bom": "UTF-8 (con marca de orden de bytes)",
  "textImport.encoding.windows1252": "Windows-1252 (Europa occidental)",

  "textImport.pagesTitle": "Páginas propuestas",
  "textImport.pagesLabel": "Páginas propuestas en el orden del escenario",
  "textImport.breaksHint":
    "Los saltos caen, si es posible, entre bloques de líneas. Mueve un salto una línea, quítalo o añade uno antes de cualquier línea de una página.",
  "textImport.pageTitleOne": "Página {n} · línea {from}",
  "textImport.pageTitle": "Página {n} · líneas {from}–{to}",
  "textImport.becomesDraft": "Se importa como borrador para corregir en el editor de páginas.",
  "textImport.missingGlyphs": "No están en la fuente del escenario: {chars}",
  "textImport.breakLabel": "Salto de página antes de la página {n}",
  "textImport.breakAt": "Salto de página antes de la línea {line}",
  "textImport.breakUp": "Una línea antes",
  "textImport.breakDown": "Una línea después",
  "textImport.breakRemove": "Quitar salto",
  "textImport.breakUpLabel": "Mover una línea antes el salto antes de la página {n}",
  "textImport.breakDownLabel": "Mover una línea después el salto antes de la página {n}",
  "textImport.breakRemoveLabel": "Quitar el salto antes de la página {n}",
  "textImport.snapHint": "Este salto divide un bloque.",
  "textImport.snap": "A la línea {line}",
  "textImport.snapLabel":
    "Mover el salto antes de la página {n} al inicio del bloque en la línea {line}",
  "textImport.addBreakLabel": "Nuevo salto en la página {n} antes de",
  "textImport.lineOption": "línea {line}: {text}",
  "textImport.addBreak": "Añadir salto",

  "textImport.notesTitle": "No importado o cambiado",
  "textImport.notesHint":
    "Nada se pierde en silencio: estas partes del archivo no son texto de página.",
  "textImport.noteLine": "Línea {line}: {text}",
  "textImport.note.directive_not_imported":
    "«{text}» no se importa (la página no tiene lugar para ello).",
  "textImport.note.unknown_directive": "Directiva desconocida «{text}»: no se importa.",
  "textImport.note.file_comment": "Comentario en el archivo «{text}»: no se importa.",
  "textImport.note.chorus_reference":
    "«{text}» (repetir el estribillo) no tiene texto propio: no se importa.",
  "textImport.note.bracket_kept_as_text": "«{text}» no es un acorde: se mantiene como texto.",
  "textImport.note.chords_share_position":
    "Dos acordes en un carácter («{text}»): se mantienen ambos; la comprobación del escenario los marca.",
  "textImport.note.unclosed_section":
    "Una sección no está cerrada antes del final del archivo: «{text}».",
  "textImport.note.control_characters_removed":
    "Se quitaron {count} caracteres de control (no son texto).",
  "textImport.note.chord_line_converted":
    "La línea de acordes «{text}» pasó a ser acordes en la línea siguiente.",
  "textImport.note.lyric_line_extended":
    "Se añadieron {count} espacios para que un acorde tras el final de la línea conserve su lugar.",
  "textImport.note.other": "{code}: «{text}»",

  "textImport.metaTitle": "Datos de la canción en el archivo",
  "textImport.metaHint":
    "La importación nunca cambia la canción. «Aplicar» copia un valor en los datos de la canción (se puede deshacer).",
  "textImport.meta.title": "Título",
  "textImport.meta.subtitle": "Subtítulo",
  "textImport.meta.artist": "Artista",
  "textImport.meta.key": "Tonalidad",
  "textImport.meta.tempo": "Tempo (BPM)",
  "textImport.meta.time": "Compás",
  "textImport.metaNoField": "Solo se muestra: las canciones no tienen campo de subtítulo.",
  "textImport.metaNone": "La canción aún no tiene.",
  "textImport.metaCurrent": "Ahora: {value}",
  "textImport.metaApply": "Aplicar",
  "textImport.metaApplyLabel": "Aplicar {field} «{value}» a la canción",
  "textImport.metaApplied": "En la canción",
  "textImport.metaRefused":
    "La canción no acepta este valor; introdúcelo en el editor de canciones.",

  "textImport.finishTitle": "Importar",
  "textImport.positionLegend": "Dónde van las páginas nuevas",
  "textImport.positionEnd": "Después de la última página",
  "textImport.positionAfter": "En otro lugar:",
  "textImport.positionStart": "Antes de la primera página",
  "textImport.positionAfterPage": "Después de la página {n}",
  "textImport.summaryOne": "1 página; va a la biblioteca.",
  "textImport.summaryOneDraft":
    "1 página; aún no cabe en el escenario y pasa a ser un borrador para corregir.",
  "textImport.doneOne": "Importado de «{file}»: 1 página añadida a la biblioteca.",
  "textImport.doneNone":
    "Importado de «{file}»: ninguna página cabe aún en el escenario, así que no se añadió ninguna a la biblioteca.",
  "textImport.doneDraftsOne":
    "1 página aún no cabe en el escenario y se guardó como borrador: ábrela abajo para corregirla.",
  "textImport.summaryAll": "{n} páginas, todas van a la biblioteca.",
  "textImport.summary":
    "{n} páginas: {library} a la biblioteca, {drafts} como borradores para corregir (aún no caben en el escenario).",
  "textImport.draftsHint":
    "Los borradores se quedan en este ordenador y aparecen con las páginas; ábrelos para corregirlos. Deshacer la importación los conserva.",
  "textImport.import": "Importar",
  "textImport.leaveTitle": "¿Salir de la importación?",
  "textImport.leaveText":
    "Cambiaste saltos de página. Aún no se ha importado nada; si sales ahora, tus saltos no se conservan.",
  "textImport.leaveKeep": "Quedarme aquí",
  "textImport.leaveLeave": "Salir sin importar",
  "textImport.cancel": "Cancelar",
  "textImport.done": "Importado de «{file}»: {library} páginas añadidas a la biblioteca.",
  "textImport.doneDrafts":
    "{drafts} páginas aún no caben en el escenario y se guardaron como borradores: ábrelas abajo para corregirlas.",
  "textImport.error.replaced":
    "Esta importación fue sustituida por otro archivo o formato. Vuelve atrás y elige de nuevo el archivo.",
  "textImport.error.listChanged":
    "Las páginas de este arreglo cambiaron mientras tanto. Comprueba dónde van las páginas nuevas e importa de nuevo.",
  "textImport.error.songChanged":
    "La canción se cambió mientras tanto. Se muestran sus datos actuales; aplica de nuevo el valor.",
};
