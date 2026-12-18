// UI strings of the member views (M3.9b, ADR-0007 M3.9a amendment): the members screen, the
// "Edit for" choice, the member-mode page list, the PDF assignment, content without a page,
// the own-version editor, the teleprompter "as" a member and the undo texts of the member and
// personal content actions. Merged into the tables of i18n.ts. Every locale is typed against
// the `en` keys. fr/it/es: drafts – native-speaker review required before release (ADR-0016).

export const membersEn = {
  "nav.members": "Members",

  // Members screen
  "members.title": "Members",
  "members.intro":
    "The band's members. Their own versions of pages are edited in a song's pages with “Edit for”. Members who left the band keep their content.",
  "members.loading": "Loading…",
  "members.shareFirst": "Share this band first to invite members.",
  "members.shareFirstButton": "Share this band…",
  "members.empty": "This band has no members yet.",
  "members.listLabel": "Members of the band",
  "members.add": "Add member",
  "members.formNew": "New member",
  "members.formEdit": "Change member",
  "members.name": "Name",
  "members.instruments": "Instruments",
  "members.instrumentsHint": "Separate several with commas, e.g. “Guitar, Vocals”.",
  "members.roleLabel": "Role",
  "members.roleHint": "Who may change what follows later with band accounts.",
  "members.role.member": "Member",
  "members.role.editor": "Editor",
  "members.role.admin": "Administrator",
  "members.create": "Add",
  "members.save": "Save changes",
  "members.cancel": "Cancel",
  "members.edit": "Change",
  "members.editLabel": "Change “{name}”",
  "members.left": "Left the band",
  "members.leave": "Left the band",
  "members.leaveLabel": "“{name}” left the band",
  "members.back": "Back in the band",
  "members.backLabel": "“{name}” is back in the band",
  "members.delete": "Delete…",
  "members.deleteLabel": "Delete “{name}”…",
  "members.noInstruments": "No instruments",
  "members.contents": "Own versions: {n}",
  "members.unreferenced": "without a page: {n}",
  "members.drafts": "unfinished: {n}",
  "members.stale":
    "This member was changed elsewhere. The list was loaded again; please try again.",
  "members.delete.title": "Delete “{name}”?",
  "members.delete.leaveFirst":
    "If the member only left the band, choose “Left the band” instead: they and their content stay.",
  "members.delete.contents": "Their own versions go to the trash with them: {n}.",
  "members.delete.undo": "You can undo this, or restore the member from the trash.",
  "members.delete.blockedDrafts":
    "The member has {n} unfinished own versions on this computer. Finish or discard them first.",
  "members.delete.blockedAccount": "This member is the band account of this computer.",
  "members.delete.confirm": "Delete member",

  // "Edit for"
  "editFor.label": "Edit for:",
  "editFor.band": "Band (shared)",
  "editFor.left": "{name} (left the band)",
  "editFor.hintBand": "You edit the band's pages that everyone sees.",
  "editFor.hintMember": "You edit this member's own versions; the band's pages stay as they are.",

  // Member-mode page list
  "memberPages.title": "Pages of “{arrangement}” for {member}",
  "memberPages.intro":
    "For each stage page: what this member sees and where it comes from. An own version replaces the band's page only for this member.",
  "memberPages.memberLeft": "{member} has left the band; their content is kept.",
  "memberPages.source.own_page": "Own version",
  "memberPages.source.own_song": "Own version for the whole song",
  "memberPages.source.shared": "Band's page",
  "memberPages.kind.richtext": "text",
  "memberPages.kind.chordpro": "ChordPro",
  "memberPages.kind.canvas": "canvas page",
  "memberPages.kind.pdf_view": "PDF",
  "memberPages.mark.doesNotFit": "Doesn't fit the stage",
  "memberPages.mark.newWithout": "New page without own version",
  "memberPages.newWithoutHint":
    "{n} pages have no own version while other pages have one (e.g. pages added later): there the member sees their version for the whole song or the band's page.",
  "memberPages.previewLabel": "Page {n} as {member} sees it",
  "memberPages.makeOwn": "Make my own version",
  "memberPages.makeOwnLabel": "Make an own version of page {n}",
  "memberPages.made": "Own version of page {n} created. Choose “Edit my version” to change it.",
  "memberPages.editOwn": "Edit my version",
  "memberPages.editOwnLabel": "Edit the own version of page {n}",
  "memberPages.back": "Back to the band version…",
  "memberPages.backLabel": "Page {n}: back to the band version…",
  "memberPages.songWide": "Own version for the whole song",
  "memberPages.songWideHas": "Own version for the whole song ({kind})",
  "memberPages.songWideWhat": "the whole song",
  "memberPages.editSongWide": "Edit version for the whole song",
  "memberPages.backSong": "Back to the band version…",
  "memberPages.assignPdf": "PDF pages…",
  "memberPages.backTitle": "Back to the band version: {what}?",
  "memberPages.backText":
    "{member}'s own version goes to the trash; the band's page (or the version for the whole song) is shown again. You can undo this.",
  "memberPages.backTextDraft":
    "This own version only exists as an unfinished draft on this computer. It is discarded and cannot be restored.",
  "memberPages.backConfirm": "Back to the band version",
  "memberPages.backBlockedDraft":
    "This own version has unfinished changes. Open it and finish or discard them first.",
  "memberPages.draftDiscarded": "The unfinished own version was discarded.",
  "memberPages.draftOnlyTitle": "Unfinished own versions (not saved for the band yet)",

  // Own-version editor
  "personalEditor.title": "Page {n} of “{arrangement}” – own version of {member}",
  "personalEditor.titleSong": "“{arrangement}” – {member}'s version for the whole song",
  "personalEditor.titleNoPage": "“{arrangement}” – own version of {member} (without a page)",
  "personalEditor.finished": "The own version is saved. The member sees it on the stage.",
  "personalEditor.fitText":
    "It cannot be saved as the own version yet. Until then the member sees the last saved own version that fits (or the band's page).",
  "personalEditor.discardText":
    "Your draft is deleted. This cannot be undone. The own version goes back to its last saved state.",
  "personalEditor.staleText":
    "The saved own version changed after you started your draft (for example by a sync). Compare both versions and choose which one to keep.",
  "personalEditor.staleLibrary": "The saved own version now",
  "personalEditor.keepMineTitle": "Replace the saved own version with your draft?",
  "personalEditor.keepMineText":
    "Your draft replaces the newer saved own version. You can undo this afterwards.",

  // Items, targets
  "personal.item.page": "Page {page} of “{arrangement}” (“{song}”)",
  "personal.item.song": "Whole song: “{arrangement}” (“{song}”)",
  "personal.item.noPage": "Without a page: “{arrangement}” (“{song}”)",
  "personal.targetDuplicate":
    "The member already has an own version there. Edit that one, or move it back to the band version first.",
  "personal.targetInvalid": "This page is not in the song's arrangement (any more).",

  // Content without a page
  "unreferenced.title": "Content without a page",
  "unreferenced.hint":
    "Own versions whose band page was deleted. They are kept: assign them to a page again or remove them.",
  "unreferenced.assign": "Assign to a page…",
  "unreferenced.assignLabel": "Assign to a page: {what}",
  "unreferenced.assignTitle": "Assign to a page",
  "unreferenced.target": "Show it on",
  "unreferenced.wholeSong": "The whole song",
  "unreferenced.assignConfirm": "Assign",
  "unreferenced.doesNotFit": "It does not fit that page on the stage. Nothing was changed.",
  "unreferenced.remove": "Remove…",
  "unreferenced.removeLabel": "Remove: {what}",
  "unreferenced.removeTitle": "Remove this content?",
  "unreferenced.removeText": "It goes to the trash. You can undo this.",
  "unreferenced.removeConfirm": "Remove",

  // PDF assignment
  "assign.title": "PDF pages for {member}",
  "assign.intro":
    "Show PDF pages on a range of stage pages as this member's own versions. Existing own versions in the range are replaced; all of it can be undone in one step.",
  "assign.pdf": "PDF",
  "assign.noPdfs": "The band has no PDFs yet",
  "assign.pdfPages": "PDF page(s)",
  "assign.pdfPagesHint": "e.g. “1” or “1-3, 5”; pages in the PDF: {count}.",
  "assign.from": "Stage pages from",
  "assign.to": "to",
  "assign.mode": "How",
  "assign.mode.all": "Every stage page shows these PDF pages (several: turn them on the page)",
  "assign.mode.one_each": "One PDF page per stage page, in order",
  "assign.preview": "Show what changes",
  "assign.previewTitle": "{creates} new, {replaces} replaced",
  "assign.row.create": "Page {n}: new own version – {pdf}",
  "assign.row.replace": "Page {n}: {before} → {pdf}",
  "assign.row.unchanged": "Page {n}: already {pdf}",
  "assign.rowDraft": "has unfinished changes",
  "assign.pdfPage": "PDF page {page}",
  "assign.pdfPagesList": "PDF pages {pages}",
  "assign.apply": "Assign",
  "assign.done": "PDF pages assigned: {creates} new, {replaces} replaced.",
  "assign.blockedDrafts":
    "Some own versions in the range have unfinished changes. Finish or discard them first.",
  "assign.problem.noPdf": "Choose a PDF.",
  "assign.problem.pdfPages": "The PDF pages are not understood or not in the PDF.",
  "assign.problem.range": "Choose a range of stage pages (from ≤ to).",
  "assign.problem.oneEach":
    "“One PDF page per stage page” needs as many PDF pages as stage pages in the range.",

  // Teleprompter as a member
  "tp.as": "as",
  "tp.asBand": "Band",
  "tp.statusMember": "{show} · {phase} · as {member}",
  "tp.viewAs.band": "View: band",
  "tp.viewAs.member": "View: {member}",
  "tp.personalNotLoadable":
    "“{show}” cannot be opened as this member: one of their own versions breaks a stage rule. The show itself is fine; open it as the band, or fix the own version.",
  "tp.memberRecovery.personal_layer_invalid":
    "The member's own versions could not be restored; the band's pages are shown.",
  "tp.memberRecovery.member_deleted":
    "The member is no longer in the band's library; the band's pages are shown.",
  "tp.memberRecovery.other":
    "The member's view is not available ({code}); the band's pages are shown.",
  "tp.personal.changed": "{member}'s own versions have changed. Load the new version?",
  "tp.personal.member_deleted":
    "{member} is no longer in the library. Loading the new version shows the band's pages.",
  "tp.personal.not_loadable":
    "{member}'s own versions break a stage rule now; the open version stays.",
  "tp.personal.layerFailed":
    "{member}'s own versions could not be read; the band's pages are shown.",

  // Errors and undo texts
  "error.personal_not_loadable": "The member's own versions cannot be shown on the stage.",
  "action.create_member": "Member “{member}” added",
  "action.update_member": "Member “{member}” changed",
  "action.delete_member": "Member “{member}” and their own versions moved to the trash",
  "action.create_personal_content": "Own version of {member} created (“{song}”)",
  "action.update_personal_content": "Own version of {member} changed (“{song}”)",
  "action.delete_personal_content": "Own version of {member} moved to the trash (“{song}”)",
  "action.retarget_personal_content": "Own version of {member} assigned to another page (“{song}”)",
  "action.assign_pdf": "PDF pages assigned to {member} (“{song}”)",
  "trash.member": "Member “{member}”",
  "trash.personal": "Own version of {member} (“{song}”)",
} as const;

export type MembersKey = keyof typeof membersEn;

export const membersDe: Record<MembersKey, string> = {
  "nav.members": "Mitglieder",

  "members.title": "Mitglieder",
  "members.intro":
    "Die Mitglieder der Band. Ihre eigenen Fassungen von Seiten bearbeitest du in den Seiten eines Songs mit „Bearbeiten für“. Wer die Band verlassen hat, behält seine Inhalte.",
  "members.loading": "Wird geladen…",
  "members.shareFirst": "Teilen Sie die Band zuerst, um Mitglieder einzuladen.",
  "members.shareFirstButton": "Diese Band teilen…",
  "members.empty": "Diese Band hat noch keine Mitglieder.",
  "members.listLabel": "Mitglieder der Band",
  "members.add": "Mitglied hinzufügen",
  "members.formNew": "Neues Mitglied",
  "members.formEdit": "Mitglied ändern",
  "members.name": "Name",
  "members.instruments": "Instrumente",
  "members.instrumentsHint": "Mehrere mit Kommas trennen, z. B. „Gitarre, Gesang“.",
  "members.roleLabel": "Rolle",
  "members.roleHint": "Wer was ändern darf, folgt später mit den Bandkonten.",
  "members.role.member": "Mitglied",
  "members.role.editor": "Bearbeiter",
  "members.role.admin": "Verwaltung",
  "members.create": "Hinzufügen",
  "members.save": "Änderungen speichern",
  "members.cancel": "Abbrechen",
  "members.edit": "Ändern",
  "members.editLabel": "„{name}“ ändern",
  "members.left": "Hat die Band verlassen",
  "members.leave": "Hat die Band verlassen",
  "members.leaveLabel": "„{name}“ hat die Band verlassen",
  "members.back": "Wieder in der Band",
  "members.backLabel": "„{name}“ ist wieder in der Band",
  "members.delete": "Löschen…",
  "members.deleteLabel": "„{name}“ löschen…",
  "members.noInstruments": "Keine Instrumente",
  "members.contents": "Eigene Fassungen: {n}",
  "members.unreferenced": "ohne Seite: {n}",
  "members.drafts": "unfertig: {n}",
  "members.stale":
    "Dieses Mitglied wurde anderswo geändert. Die Liste wurde neu geladen; bitte noch einmal versuchen.",
  "members.delete.title": "„{name}“ löschen?",
  "members.delete.leaveFirst":
    "Hat das Mitglied nur die Band verlassen, wähle stattdessen „Hat die Band verlassen“: Mitglied und Inhalte bleiben.",
  "members.delete.contents": "Seine eigenen Fassungen kommen mit in den Papierkorb: {n}.",
  "members.delete.undo":
    "Du kannst das rückgängig machen oder das Mitglied aus dem Papierkorb wiederherstellen.",
  "members.delete.blockedDrafts":
    "Das Mitglied hat {n} unfertige eigene Fassungen auf diesem Computer. Schließe sie zuerst ab oder verwirf sie.",
  "members.delete.blockedAccount": "Dieses Mitglied ist das Bandkonto dieses Computers.",
  "members.delete.confirm": "Mitglied löschen",

  "editFor.label": "Bearbeiten für:",
  "editFor.band": "Band (gemeinsam)",
  "editFor.left": "{name} (hat die Band verlassen)",
  "editFor.hintBand": "Du bearbeitest die Seiten der Band, die alle sehen.",
  "editFor.hintMember":
    "Du bearbeitest die eigenen Fassungen dieses Mitglieds; die Seiten der Band bleiben, wie sie sind.",

  "memberPages.title": "Seiten von „{arrangement}“ für {member}",
  "memberPages.intro":
    "Für jede Bühnenseite: was dieses Mitglied sieht und woher es kommt. Eine eigene Fassung ersetzt die Seite der Band nur für dieses Mitglied.",
  "memberPages.memberLeft": "{member} hat die Band verlassen; die Inhalte bleiben erhalten.",
  "memberPages.source.own_page": "Eigene Fassung",
  "memberPages.source.own_song": "Eigene Fassung für den ganzen Song",
  "memberPages.source.shared": "Seite der Band",
  "memberPages.kind.richtext": "Text",
  "memberPages.kind.chordpro": "ChordPro-Text",
  "memberPages.kind.canvas": "freie Seite",
  "memberPages.kind.pdf_view": "PDF-Ansicht",
  "memberPages.mark.doesNotFit": "Passt nicht auf die Bühne",
  "memberPages.mark.newWithout": "Neue Seite ohne eigene Fassung",
  "memberPages.newWithoutHint":
    "{n} Seiten haben keine eigene Fassung, andere Seiten aber schon (z. B. später hinzugefügte Seiten): Dort sieht das Mitglied seine Fassung für den ganzen Song oder die Seite der Band.",
  "memberPages.previewLabel": "Seite {n}, wie {member} sie sieht",
  "memberPages.makeOwn": "Eigene Fassung anlegen",
  "memberPages.makeOwnLabel": "Eigene Fassung von Seite {n} anlegen",
  "memberPages.made":
    "Eigene Fassung von Seite {n} angelegt. Mit „Meine Fassung bearbeiten“ änderst du sie.",
  "memberPages.editOwn": "Meine Fassung bearbeiten",
  "memberPages.editOwnLabel": "Eigene Fassung von Seite {n} bearbeiten",
  "memberPages.back": "Zurück zur Fassung der Band…",
  "memberPages.backLabel": "Seite {n}: zurück zur Fassung der Band…",
  "memberPages.songWide": "Eigene Fassung für den ganzen Song",
  "memberPages.songWideHas": "Eigene Fassung für den ganzen Song ({kind})",
  "memberPages.songWideWhat": "der ganze Song",
  "memberPages.editSongWide": "Fassung für den ganzen Song bearbeiten",
  "memberPages.backSong": "Zurück zur Fassung der Band…",
  "memberPages.assignPdf": "PDF-Seiten…",
  "memberPages.backTitle": "Zurück zur Fassung der Band: {what}?",
  "memberPages.backText":
    "Die eigene Fassung von {member} kommt in den Papierkorb; die Seite der Band (oder die Fassung für den ganzen Song) wird wieder gezeigt. Das lässt sich rückgängig machen.",
  "memberPages.backTextDraft":
    "Diese eigene Fassung gibt es nur als unfertigen Entwurf auf diesem Computer. Sie wird verworfen und kann nicht wiederhergestellt werden.",
  "memberPages.backConfirm": "Zurück zur Fassung der Band",
  "memberPages.backBlockedDraft":
    "Diese eigene Fassung hat unfertige Änderungen. Öffne sie und schließe sie zuerst ab oder verwirf sie.",
  "memberPages.draftDiscarded": "Die unfertige eigene Fassung wurde verworfen.",
  "memberPages.draftOnlyTitle": "Unfertige eigene Fassungen (noch nicht für die Band gespeichert)",

  "personalEditor.title": "Seite {n} von „{arrangement}“ – eigene Fassung von {member}",
  "personalEditor.titleSong": "„{arrangement}“ – Fassung von {member} für den ganzen Song",
  "personalEditor.titleNoPage": "„{arrangement}“ – eigene Fassung von {member} (ohne Seite)",
  "personalEditor.finished":
    "Die eigene Fassung ist gespeichert. Das Mitglied sieht sie auf der Bühne.",
  "personalEditor.fitText":
    "Sie kann noch nicht als eigene Fassung gespeichert werden. Bis dahin sieht das Mitglied die letzte gespeicherte passende eigene Fassung (oder die Seite der Band).",
  "personalEditor.discardText":
    "Dein Entwurf wird gelöscht. Das lässt sich nicht rückgängig machen. Die eigene Fassung kehrt zum zuletzt gespeicherten Stand zurück.",
  "personalEditor.staleText":
    "Die gespeicherte eigene Fassung hat sich geändert, nachdem du deinen Entwurf begonnen hast (zum Beispiel durch einen Abgleich). Vergleiche beide Versionen und wähle, welche bleibt.",
  "personalEditor.staleLibrary": "Die gespeicherte eigene Fassung jetzt",
  "personalEditor.keepMineTitle": "Die gespeicherte eigene Fassung durch deinen Entwurf ersetzen?",
  "personalEditor.keepMineText":
    "Dein Entwurf ersetzt die neuere gespeicherte eigene Fassung. Du kannst das danach rückgängig machen.",

  "personal.item.page": "Seite {page} von „{arrangement}“ („{song}“)",
  "personal.item.song": "Ganzer Song: „{arrangement}“ („{song}“)",
  "personal.item.noPage": "Ohne Seite: „{arrangement}“ („{song}“)",
  "personal.targetDuplicate":
    "Das Mitglied hat dort schon eine eigene Fassung. Bearbeite diese, oder setze sie zuerst auf die Fassung der Band zurück.",
  "personal.targetInvalid": "Diese Seite gehört nicht (mehr) zum Arrangement des Songs.",

  "unreferenced.title": "Inhalte ohne Seite",
  "unreferenced.hint":
    "Eigene Fassungen, deren Seite der Band gelöscht wurde. Sie bleiben erhalten: Ordne sie wieder einer Seite zu oder entferne sie.",
  "unreferenced.assign": "Einer Seite zuordnen…",
  "unreferenced.assignLabel": "Einer Seite zuordnen: {what}",
  "unreferenced.assignTitle": "Einer Seite zuordnen",
  "unreferenced.target": "Zeigen auf",
  "unreferenced.wholeSong": "Dem ganzen Song",
  "unreferenced.assignConfirm": "Zuordnen",
  "unreferenced.doesNotFit":
    "Auf dieser Seite passt es nicht auf die Bühne. Es wurde nichts geändert.",
  "unreferenced.remove": "Entfernen…",
  "unreferenced.removeLabel": "Entfernen: {what}",
  "unreferenced.removeTitle": "Diesen Inhalt entfernen?",
  "unreferenced.removeText": "Er kommt in den Papierkorb. Das lässt sich rückgängig machen.",
  "unreferenced.removeConfirm": "Entfernen",

  "assign.title": "PDF-Seiten für {member}",
  "assign.intro":
    "PDF-Seiten auf einem Bereich von Bühnenseiten als eigene Fassungen dieses Mitglieds zeigen. Vorhandene eigene Fassungen im Bereich werden ersetzt; alles lässt sich in einem Schritt rückgängig machen.",
  "assign.pdf": "PDF-Datei",
  "assign.noPdfs": "Die Band hat noch keine PDFs",
  "assign.pdfPages": "PDF-Seite(n)",
  "assign.pdfPagesHint": "z. B. „1“ oder „1-3, 5“; Seiten im PDF: {count}.",
  "assign.from": "Bühnenseiten von",
  "assign.to": "bis",
  "assign.mode": "Wie",
  "assign.mode.all": "Jede Bühnenseite zeigt diese PDF-Seiten (mehrere: auf der Seite blättern)",
  "assign.mode.one_each": "Eine PDF-Seite pro Bühnenseite, der Reihe nach",
  "assign.preview": "Änderungen zeigen",
  "assign.previewTitle": "{creates} neu, {replaces} ersetzt",
  "assign.row.create": "Seite {n}: neue eigene Fassung – {pdf}",
  "assign.row.replace": "Seite {n}: {before} → {pdf}",
  "assign.row.unchanged": "Seite {n}: schon {pdf}",
  "assign.rowDraft": "hat unfertige Änderungen",
  "assign.pdfPage": "PDF-Seite {page}",
  "assign.pdfPagesList": "PDF-Seiten {pages}",
  "assign.apply": "Zuordnen",
  "assign.done": "PDF-Seiten zugeordnet: {creates} neu, {replaces} ersetzt.",
  "assign.blockedDrafts":
    "Einige eigene Fassungen im Bereich haben unfertige Änderungen. Schließe sie zuerst ab oder verwirf sie.",
  "assign.problem.noPdf": "Wähle ein PDF.",
  "assign.problem.pdfPages": "Die PDF-Seiten sind nicht verständlich oder nicht im PDF.",
  "assign.problem.range": "Wähle einen Bereich von Bühnenseiten (von ≤ bis).",
  "assign.problem.oneEach":
    "„Eine PDF-Seite pro Bühnenseite“ braucht so viele PDF-Seiten wie Bühnenseiten im Bereich.",

  "tp.as": "als",
  "tp.asBand": "Band",
  "tp.statusMember": "{show} · {phase} · als {member}",
  "tp.viewAs.band": "Ansicht: Band",
  "tp.viewAs.member": "Ansicht: {member}",
  "tp.personalNotLoadable":
    "„{show}“ kann nicht als dieses Mitglied geöffnet werden: Eine seiner eigenen Fassungen verletzt eine Bühnenregel. Die Show selbst ist in Ordnung; öffne sie als Band oder korrigiere die eigene Fassung.",
  "tp.memberRecovery.personal_layer_invalid":
    "Die eigenen Fassungen des Mitglieds konnten nicht wiederhergestellt werden; die Seiten der Band werden gezeigt.",
  "tp.memberRecovery.member_deleted":
    "Das Mitglied ist nicht mehr in der Bibliothek der Band; die Seiten der Band werden gezeigt.",
  "tp.memberRecovery.other":
    "Die Ansicht des Mitglieds ist nicht verfügbar ({code}); die Seiten der Band werden gezeigt.",
  "tp.personal.changed":
    "Die eigenen Fassungen von {member} haben sich geändert. Neue Fassung laden?",
  "tp.personal.member_deleted":
    "{member} ist nicht mehr in der Bibliothek. Die neue Fassung zeigt die Seiten der Band.",
  "tp.personal.not_loadable":
    "Die eigenen Fassungen von {member} verletzen jetzt eine Bühnenregel; die geöffnete Fassung bleibt.",
  "tp.personal.layerFailed":
    "Die eigenen Fassungen von {member} konnten nicht gelesen werden; die Seiten der Band werden gezeigt.",

  "error.personal_not_loadable":
    "Die eigenen Fassungen des Mitglieds können nicht auf der Bühne gezeigt werden.",
  "action.create_member": "Mitglied „{member}“ hinzugefügt",
  "action.update_member": "Mitglied „{member}“ geändert",
  "action.delete_member":
    "Mitglied „{member}“ und seine eigenen Fassungen in den Papierkorb gelegt",
  "action.create_personal_content": "Eigene Fassung von {member} angelegt („{song}“)",
  "action.update_personal_content": "Eigene Fassung von {member} geändert („{song}“)",
  "action.delete_personal_content":
    "Eigene Fassung von {member} in den Papierkorb gelegt („{song}“)",
  "action.retarget_personal_content":
    "Eigene Fassung von {member} einer anderen Seite zugeordnet („{song}“)",
  "action.assign_pdf": "PDF-Seiten für {member} zugeordnet („{song}“)",
  "trash.member": "Mitglied „{member}“",
  "trash.personal": "Eigene Fassung von {member} („{song}“)",
};

export const membersFr: Record<MembersKey, string> = {
  "nav.members": "Membres",

  "members.title": "Membres",
  "members.intro":
    "Les membres du groupe. Leurs versions personnelles des pages se modifient dans les pages d’un morceau avec « Modifier pour ». Les membres qui ont quitté le groupe gardent leur contenu.",
  "members.loading": "Chargement…",
  "members.shareFirst": "Partagez d’abord ce groupe pour inviter des membres.",
  "members.shareFirstButton": "Partager ce groupe…",
  "members.empty": "Ce groupe n’a pas encore de membres.",
  "members.listLabel": "Membres du groupe",
  "members.add": "Ajouter un membre",
  "members.formNew": "Nouveau membre",
  "members.formEdit": "Modifier le membre",
  "members.name": "Nom",
  "members.instruments": "Instruments joués",
  "members.instrumentsHint": "Séparer par des virgules, p. ex. « Guitare, Chant ».",
  "members.roleLabel": "Rôle",
  "members.roleHint": "Qui peut modifier quoi viendra plus tard avec les comptes du groupe.",
  "members.role.member": "Membre",
  "members.role.editor": "Rédacteur",
  "members.role.admin": "Administrateur",
  "members.create": "Ajouter",
  "members.save": "Enregistrer les modifications",
  "members.cancel": "Annuler",
  "members.edit": "Modifier",
  "members.editLabel": "Modifier « {name} »",
  "members.left": "A quitté le groupe",
  "members.leave": "A quitté le groupe",
  "members.leaveLabel": "« {name} » a quitté le groupe",
  "members.back": "De retour dans le groupe",
  "members.backLabel": "« {name} » est de retour dans le groupe",
  "members.delete": "Supprimer…",
  "members.deleteLabel": "Supprimer « {name} »…",
  "members.noInstruments": "Aucun instrument",
  "members.contents": "Versions personnelles : {n}",
  "members.unreferenced": "sans page : {n}",
  "members.drafts": "inachevées : {n}",
  "members.stale":
    "Ce membre a été modifié ailleurs. La liste a été rechargée ; veuillez réessayer.",
  "members.delete.title": "Supprimer « {name} » ?",
  "members.delete.leaveFirst":
    "Si le membre a seulement quitté le groupe, choisissez plutôt « A quitté le groupe » : le membre et son contenu restent.",
  "members.delete.contents": "Ses versions personnelles vont avec lui à la corbeille : {n}.",
  "members.delete.undo":
    "Vous pouvez annuler cette action ou restaurer le membre depuis la corbeille.",
  "members.delete.blockedDrafts":
    "Le membre a {n} versions personnelles inachevées sur cet ordinateur. Terminez-les ou abandonnez-les d’abord.",
  "members.delete.blockedAccount": "Ce membre est le compte du groupe de cet ordinateur.",
  "members.delete.confirm": "Supprimer le membre",

  "editFor.label": "Modifier pour :",
  "editFor.band": "Groupe (commun)",
  "editFor.left": "{name} (a quitté le groupe)",
  "editFor.hintBand": "Vous modifiez les pages du groupe que tout le monde voit.",
  "editFor.hintMember":
    "Vous modifiez les versions personnelles de ce membre ; les pages du groupe restent inchangées.",

  "memberPages.title": "Pages de « {arrangement} » pour {member}",
  "memberPages.intro":
    "Pour chaque page de scène : ce que voit ce membre et d’où cela vient. Une version personnelle remplace la page du groupe pour ce membre seulement.",
  "memberPages.memberLeft": "{member} a quitté le groupe ; son contenu est conservé.",
  "memberPages.source.own_page": "Version personnelle",
  "memberPages.source.own_song": "Version personnelle pour tout le morceau",
  "memberPages.source.shared": "Page du groupe",
  "memberPages.kind.richtext": "texte",
  "memberPages.kind.chordpro": "texte ChordPro",
  "memberPages.kind.canvas": "page libre",
  "memberPages.kind.pdf_view": "vue PDF",
  "memberPages.mark.doesNotFit": "Ne tient pas sur la scène",
  "memberPages.mark.newWithout": "Nouvelle page sans version personnelle",
  "memberPages.newWithoutHint":
    "{n} pages n’ont pas de version personnelle alors que d’autres en ont (p. ex. pages ajoutées plus tard) : le membre y voit sa version pour tout le morceau ou la page du groupe.",
  "memberPages.previewLabel": "Page {n} telle que {member} la voit",
  "memberPages.makeOwn": "Créer ma version",
  "memberPages.makeOwnLabel": "Créer une version personnelle de la page {n}",
  "memberPages.made":
    "Version personnelle de la page {n} créée. Choisissez « Modifier ma version » pour la changer.",
  "memberPages.editOwn": "Modifier ma version",
  "memberPages.editOwnLabel": "Modifier la version personnelle de la page {n}",
  "memberPages.back": "Revenir à la version du groupe…",
  "memberPages.backLabel": "Page {n} : revenir à la version du groupe…",
  "memberPages.songWide": "Version personnelle pour tout le morceau",
  "memberPages.songWideHas": "Version personnelle pour tout le morceau ({kind})",
  "memberPages.songWideWhat": "tout le morceau",
  "memberPages.editSongWide": "Modifier la version pour tout le morceau",
  "memberPages.backSong": "Revenir à la version du groupe…",
  "memberPages.assignPdf": "Pages PDF…",
  "memberPages.backTitle": "Revenir à la version du groupe : {what} ?",
  "memberPages.backText":
    "La version personnelle de {member} va à la corbeille ; la page du groupe (ou la version pour tout le morceau) est de nouveau affichée. Vous pouvez annuler cette action.",
  "memberPages.backTextDraft":
    "Cette version personnelle n’existe que comme brouillon inachevé sur cet ordinateur. Elle est abandonnée et ne peut pas être restaurée.",
  "memberPages.backConfirm": "Revenir à la version du groupe",
  "memberPages.backBlockedDraft":
    "Cette version personnelle a des modifications inachevées. Ouvrez-la et terminez-les ou abandonnez-les d’abord.",
  "memberPages.draftDiscarded": "La version personnelle inachevée a été abandonnée.",
  "memberPages.draftOnlyTitle":
    "Versions personnelles inachevées (pas encore enregistrées pour le groupe)",

  "personalEditor.title": "Page {n} de « {arrangement} » – version personnelle de {member}",
  "personalEditor.titleSong": "« {arrangement} » – version de {member} pour tout le morceau",
  "personalEditor.titleNoPage": "« {arrangement} » – version personnelle de {member} (sans page)",
  "personalEditor.finished": "La version personnelle est enregistrée. Le membre la voit sur scène.",
  "personalEditor.fitText":
    "Elle ne peut pas encore être enregistrée comme version personnelle. D'ici là, le membre voit la dernière version personnelle enregistrée qui tient (ou la page du groupe).",
  "personalEditor.discardText":
    "Votre brouillon est supprimé. C'est irréversible. La version personnelle revient à son dernier état enregistré.",
  "personalEditor.staleText":
    "La version personnelle enregistrée a changé après le début de votre brouillon (par exemple par une synchronisation). Comparez les deux versions et choisissez laquelle garder.",
  "personalEditor.staleLibrary": "La version personnelle enregistrée actuelle",
  "personalEditor.keepMineTitle":
    "Remplacer la version personnelle enregistrée par votre brouillon ?",
  "personalEditor.keepMineText":
    "Votre brouillon remplace la version personnelle enregistrée plus récente. Vous pourrez l'annuler ensuite.",

  "personal.item.page": "Page {page} de « {arrangement} » (« {song} »)",
  "personal.item.song": "Tout le morceau : « {arrangement} » (« {song} »)",
  "personal.item.noPage": "Sans page : « {arrangement} » (« {song} »)",
  "personal.targetDuplicate":
    "Le membre a déjà une version personnelle à cet endroit. Modifiez celle-ci ou revenez d’abord à la version du groupe.",
  "personal.targetInvalid": "Cette page ne fait pas (plus) partie de l’arrangement du morceau.",

  "unreferenced.title": "Contenu sans page",
  "unreferenced.hint":
    "Versions personnelles dont la page du groupe a été supprimée. Elles sont conservées : attribuez-les de nouveau à une page ou retirez-les.",
  "unreferenced.assign": "Attribuer à une page…",
  "unreferenced.assignLabel": "Attribuer à une page : {what}",
  "unreferenced.assignTitle": "Attribuer à une page",
  "unreferenced.target": "Afficher sur",
  "unreferenced.wholeSong": "Tout le morceau",
  "unreferenced.assignConfirm": "Attribuer",
  "unreferenced.doesNotFit":
    "Sur cette page, cela ne tient pas sur la scène. Rien n’a été modifié.",
  "unreferenced.remove": "Retirer…",
  "unreferenced.removeLabel": "Retirer : {what}",
  "unreferenced.removeTitle": "Retirer ce contenu ?",
  "unreferenced.removeText": "Il va à la corbeille. Vous pouvez annuler cette action.",
  "unreferenced.removeConfirm": "Retirer",

  "assign.title": "Pages PDF pour {member}",
  "assign.intro":
    "Afficher des pages PDF sur une plage de pages de scène comme versions personnelles de ce membre. Les versions personnelles existantes de la plage sont remplacées ; tout s’annule en une seule étape.",
  "assign.pdf": "Fichier PDF",
  "assign.noPdfs": "Le groupe n’a pas encore de PDF",
  "assign.pdfPages": "Page(s) PDF",
  "assign.pdfPagesHint": "p. ex. « 1 » ou « 1-3, 5 » ; pages du PDF : {count}.",
  "assign.from": "Pages de scène de",
  "assign.to": "à",
  "assign.mode": "Comment",
  "assign.mode.all":
    "Chaque page de scène affiche ces pages PDF (plusieurs : les tourner sur la page)",
  "assign.mode.one_each": "Une page PDF par page de scène, dans l’ordre",
  "assign.preview": "Afficher les changements",
  "assign.previewTitle": "{creates} nouvelles, {replaces} remplacées",
  "assign.row.create": "Page {n} : nouvelle version personnelle – {pdf}",
  "assign.row.replace": "Page {n} : {before} → {pdf}",
  "assign.row.unchanged": "Page {n} : déjà {pdf}",
  "assign.rowDraft": "a des modifications inachevées",
  "assign.pdfPage": "page PDF {page}",
  "assign.pdfPagesList": "pages PDF {pages}",
  "assign.apply": "Attribuer",
  "assign.done": "Pages PDF attribuées : {creates} nouvelles, {replaces} remplacées.",
  "assign.blockedDrafts":
    "Certaines versions personnelles de la plage ont des modifications inachevées. Terminez-les ou abandonnez-les d’abord.",
  "assign.problem.noPdf": "Choisissez un PDF.",
  "assign.problem.pdfPages": "Les pages PDF ne sont pas comprises ou ne sont pas dans le PDF.",
  "assign.problem.range": "Choisissez une plage de pages de scène (de ≤ à).",
  "assign.problem.oneEach":
    "« Une page PDF par page de scène » demande autant de pages PDF que de pages de scène dans la plage.",

  "tp.as": "en tant que",
  "tp.asBand": "Groupe",
  "tp.statusMember": "{show} · {phase} · en tant que {member}",
  "tp.viewAs.band": "Vue : groupe",
  "tp.viewAs.member": "Vue : {member}",
  "tp.personalNotLoadable":
    "« {show} » ne peut pas être ouvert en tant que ce membre : une de ses versions personnelles enfreint une règle de scène. Le concert lui-même est correct ; ouvrez-le en tant que groupe ou corrigez la version personnelle.",
  "tp.memberRecovery.personal_layer_invalid":
    "Les versions personnelles du membre n’ont pas pu être restaurées ; les pages du groupe sont affichées.",
  "tp.memberRecovery.member_deleted":
    "Le membre n’est plus dans la bibliothèque du groupe ; les pages du groupe sont affichées.",
  "tp.memberRecovery.other":
    "La vue du membre n’est pas disponible ({code}) ; les pages du groupe sont affichées.",
  "tp.personal.changed":
    "Les versions personnelles de {member} ont changé. Charger la nouvelle version ?",
  "tp.personal.member_deleted":
    "{member} n’est plus dans la bibliothèque. La nouvelle version affiche les pages du groupe.",
  "tp.personal.not_loadable":
    "Les versions personnelles de {member} enfreignent maintenant une règle de scène ; la version ouverte reste.",
  "tp.personal.layerFailed":
    "Les versions personnelles de {member} n’ont pas pu être lues ; les pages du groupe sont affichées.",

  "error.personal_not_loadable":
    "Les versions personnelles du membre ne peuvent pas être affichées sur la scène.",
  "action.create_member": "Membre « {member} » ajouté",
  "action.update_member": "Membre « {member} » modifié",
  "action.delete_member": "Membre « {member} » et ses versions personnelles mis à la corbeille",
  "action.create_personal_content": "Version personnelle de {member} créée (« {song} »)",
  "action.update_personal_content": "Version personnelle de {member} modifiée (« {song} »)",
  "action.delete_personal_content":
    "Version personnelle de {member} mise à la corbeille (« {song} »)",
  "action.retarget_personal_content":
    "Version personnelle de {member} attribuée à une autre page (« {song} »)",
  "action.assign_pdf": "Pages PDF attribuées à {member} (« {song} »)",
  "trash.member": "Membre « {member} »",
  "trash.personal": "Version personnelle de {member} (« {song} »)",
};

export const membersIt: Record<MembersKey, string> = {
  "nav.members": "Membri",

  "members.title": "Membri",
  "members.intro":
    "I membri della band. Le loro versioni personali delle pagine si modificano nelle pagine di un brano con «Modifica per». Chi ha lasciato la band conserva i suoi contenuti.",
  "members.loading": "Caricamento…",
  "members.shareFirst": "Condividi prima questa band per invitare dei membri.",
  "members.shareFirstButton": "Condividi questa band…",
  "members.empty": "Questa band non ha ancora membri.",
  "members.listLabel": "Membri della band",
  "members.add": "Aggiungi membro",
  "members.formNew": "Nuovo membro",
  "members.formEdit": "Modifica membro",
  "members.name": "Nome",
  "members.instruments": "Strumenti",
  "members.instrumentsHint": "Separare con virgole, ad es. «Chitarra, Voce».",
  "members.roleLabel": "Ruolo",
  "members.roleHint": "Chi può modificare cosa arriverà più avanti con gli account della band.",
  "members.role.member": "Membro",
  "members.role.editor": "Redattore",
  "members.role.admin": "Amministratore",
  "members.create": "Aggiungi",
  "members.save": "Salva le modifiche",
  "members.cancel": "Annulla",
  "members.edit": "Modifica",
  "members.editLabel": "Modifica «{name}»",
  "members.left": "Ha lasciato la band",
  "members.leave": "Ha lasciato la band",
  "members.leaveLabel": "«{name}» ha lasciato la band",
  "members.back": "Di nuovo nella band",
  "members.backLabel": "«{name}» è di nuovo nella band",
  "members.delete": "Elimina…",
  "members.deleteLabel": "Elimina «{name}»…",
  "members.noInstruments": "Nessuno strumento",
  "members.contents": "Versioni personali: {n}",
  "members.unreferenced": "senza pagina: {n}",
  "members.drafts": "incomplete: {n}",
  "members.stale":
    "Questo membro è stato modificato altrove. L’elenco è stato ricaricato; riprova.",
  "members.delete.title": "Eliminare «{name}»?",
  "members.delete.leaveFirst":
    "Se il membro ha solo lasciato la band, scegli invece «Ha lasciato la band»: il membro e i suoi contenuti restano.",
  "members.delete.contents": "Le sue versioni personali vanno con lui nel cestino: {n}.",
  "members.delete.undo": "Puoi annullare l’operazione o ripristinare il membro dal cestino.",
  "members.delete.blockedDrafts":
    "Il membro ha {n} versioni personali incomplete su questo computer. Completale o scartale prima.",
  "members.delete.blockedAccount": "Questo membro è l’account della band di questo computer.",
  "members.delete.confirm": "Elimina membro",

  "editFor.label": "Modifica per:",
  "editFor.band": "Band (condivisa)",
  "editFor.left": "{name} (ha lasciato la band)",
  "editFor.hintBand": "Modifichi le pagine della band che vedono tutti.",
  "editFor.hintMember":
    "Modifichi le versioni personali di questo membro; le pagine della band restano invariate.",

  "memberPages.title": "Pagine di «{arrangement}» per {member}",
  "memberPages.intro":
    "Per ogni pagina del palco: cosa vede questo membro e da dove viene. Una versione personale sostituisce la pagina della band solo per questo membro.",
  "memberPages.memberLeft": "{member} ha lasciato la band; i suoi contenuti sono conservati.",
  "memberPages.source.own_page": "Versione personale",
  "memberPages.source.own_song": "Versione personale per tutto il brano",
  "memberPages.source.shared": "Pagina della band",
  "memberPages.kind.richtext": "testo",
  "memberPages.kind.chordpro": "testo ChordPro",
  "memberPages.kind.canvas": "pagina libera",
  "memberPages.kind.pdf_view": "vista PDF",
  "memberPages.mark.doesNotFit": "Non entra nel palco",
  "memberPages.mark.newWithout": "Nuova pagina senza versione personale",
  "memberPages.newWithoutHint":
    "{n} pagine non hanno una versione personale mentre altre sì (ad es. pagine aggiunte dopo): lì il membro vede la sua versione per tutto il brano o la pagina della band.",
  "memberPages.previewLabel": "Pagina {n} come la vede {member}",
  "memberPages.makeOwn": "Crea la mia versione",
  "memberPages.makeOwnLabel": "Crea una versione personale della pagina {n}",
  "memberPages.made":
    "Versione personale della pagina {n} creata. Scegli «Modifica la mia versione» per cambiarla.",
  "memberPages.editOwn": "Modifica la mia versione",
  "memberPages.editOwnLabel": "Modifica la versione personale della pagina {n}",
  "memberPages.back": "Torna alla versione della band…",
  "memberPages.backLabel": "Pagina {n}: torna alla versione della band…",
  "memberPages.songWide": "Versione personale per tutto il brano",
  "memberPages.songWideHas": "Versione personale per tutto il brano ({kind})",
  "memberPages.songWideWhat": "tutto il brano",
  "memberPages.editSongWide": "Modifica la versione per tutto il brano",
  "memberPages.backSong": "Torna alla versione della band…",
  "memberPages.assignPdf": "Pagine PDF…",
  "memberPages.backTitle": "Tornare alla versione della band: {what}?",
  "memberPages.backText":
    "La versione personale di {member} va nel cestino; viene di nuovo mostrata la pagina della band (o la versione per tutto il brano). Puoi annullare l’operazione.",
  "memberPages.backTextDraft":
    "Questa versione personale esiste solo come bozza incompleta su questo computer. Viene scartata e non può essere ripristinata.",
  "memberPages.backConfirm": "Torna alla versione della band",
  "memberPages.backBlockedDraft":
    "Questa versione personale ha modifiche incomplete. Aprila e completale o scartale prima.",
  "memberPages.draftDiscarded": "La versione personale incompleta è stata scartata.",
  "memberPages.draftOnlyTitle": "Versioni personali incomplete (non ancora salvate per la band)",

  "personalEditor.title": "Pagina {n} di «{arrangement}» – versione personale di {member}",
  "personalEditor.titleSong": "«{arrangement}» – versione di {member} per tutto il brano",
  "personalEditor.titleNoPage": "«{arrangement}» – versione personale di {member} (senza pagina)",
  "personalEditor.finished": "La versione personale è salvata. Il membro la vede sul palco.",
  "personalEditor.fitText":
    "Non può ancora essere salvata come versione personale. Fino ad allora il membro vede l'ultima versione personale salvata che sta (o la pagina della band).",
  "personalEditor.discardText":
    "La tua bozza viene eliminata. Non si può annullare. La versione personale torna all'ultimo stato salvato.",
  "personalEditor.staleText":
    "La versione personale salvata è cambiata dopo l'inizio della tua bozza (per esempio con una sincronizzazione). Confronta le due versioni e scegli quale tenere.",
  "personalEditor.staleLibrary": "La versione personale salvata attuale",
  "personalEditor.keepMineTitle": "Sostituire la versione personale salvata con la tua bozza?",
  "personalEditor.keepMineText":
    "La tua bozza sostituisce la versione personale salvata più recente. Puoi annullare dopo.",

  "personal.item.page": "Pagina {page} di «{arrangement}» («{song}»)",
  "personal.item.song": "Tutto il brano: «{arrangement}» («{song}»)",
  "personal.item.noPage": "Senza pagina: «{arrangement}» («{song}»)",
  "personal.targetDuplicate":
    "Il membro ha già una versione personale lì. Modifica quella o torna prima alla versione della band.",
  "personal.targetInvalid": "Questa pagina non fa (più) parte dell’arrangiamento del brano.",

  "unreferenced.title": "Contenuti senza pagina",
  "unreferenced.hint":
    "Versioni personali la cui pagina della band è stata eliminata. Sono conservate: assegnale di nuovo a una pagina o rimuovile.",
  "unreferenced.assign": "Assegna a una pagina…",
  "unreferenced.assignLabel": "Assegna a una pagina: {what}",
  "unreferenced.assignTitle": "Assegna a una pagina",
  "unreferenced.target": "Mostra su",
  "unreferenced.wholeSong": "Tutto il brano",
  "unreferenced.assignConfirm": "Assegna",
  "unreferenced.doesNotFit": "Su quella pagina non entra nel palco. Non è stato modificato nulla.",
  "unreferenced.remove": "Rimuovi…",
  "unreferenced.removeLabel": "Rimuovi: {what}",
  "unreferenced.removeTitle": "Rimuovere questo contenuto?",
  "unreferenced.removeText": "Va nel cestino. Puoi annullare l’operazione.",
  "unreferenced.removeConfirm": "Rimuovi",

  "assign.title": "Pagine PDF per {member}",
  "assign.intro":
    "Mostra pagine PDF su un intervallo di pagine del palco come versioni personali di questo membro. Le versioni personali esistenti nell’intervallo vengono sostituite; tutto si annulla in un solo passo.",
  "assign.pdf": "File PDF",
  "assign.noPdfs": "La band non ha ancora PDF",
  "assign.pdfPages": "Pagina/e PDF",
  "assign.pdfPagesHint": "ad es. «1» o «1-3, 5»; pagine del PDF: {count}.",
  "assign.from": "Pagine del palco da",
  "assign.to": "a",
  "assign.mode": "Come",
  "assign.mode.all":
    "Ogni pagina del palco mostra queste pagine PDF (più pagine: sfogliarle sulla pagina)",
  "assign.mode.one_each": "Una pagina PDF per pagina del palco, in ordine",
  "assign.preview": "Mostra le modifiche",
  "assign.previewTitle": "{creates} nuove, {replaces} sostituite",
  "assign.row.create": "Pagina {n}: nuova versione personale – {pdf}",
  "assign.row.replace": "Pagina {n}: {before} → {pdf}",
  "assign.row.unchanged": "Pagina {n}: già {pdf}",
  "assign.rowDraft": "ha modifiche incomplete",
  "assign.pdfPage": "pagina PDF {page}",
  "assign.pdfPagesList": "pagine PDF {pages}",
  "assign.apply": "Assegna",
  "assign.done": "Pagine PDF assegnate: {creates} nuove, {replaces} sostituite.",
  "assign.blockedDrafts":
    "Alcune versioni personali nell’intervallo hanno modifiche incomplete. Completale o scartale prima.",
  "assign.problem.noPdf": "Scegli un PDF.",
  "assign.problem.pdfPages": "Le pagine PDF non sono comprensibili o non sono nel PDF.",
  "assign.problem.range": "Scegli un intervallo di pagine del palco (da ≤ a).",
  "assign.problem.oneEach":
    "«Una pagina PDF per pagina del palco» richiede tante pagine PDF quante sono le pagine del palco nell’intervallo.",

  "tp.as": "come",
  "tp.asBand": "Gruppo",
  "tp.statusMember": "{show} · {phase} · come {member}",
  "tp.viewAs.band": "Vista: band",
  "tp.viewAs.member": "Vista: {member}",
  "tp.personalNotLoadable":
    "«{show}» non può essere aperto come questo membro: una delle sue versioni personali viola una regola del palco. Lo spettacolo in sé va bene; aprilo come band o correggi la versione personale.",
  "tp.memberRecovery.personal_layer_invalid":
    "Non è stato possibile ripristinare le versioni personali del membro; vengono mostrate le pagine della band.",
  "tp.memberRecovery.member_deleted":
    "Il membro non è più nella libreria della band; vengono mostrate le pagine della band.",
  "tp.memberRecovery.other":
    "La vista del membro non è disponibile ({code}); vengono mostrate le pagine della band.",
  "tp.personal.changed":
    "Le versioni personali di {member} sono cambiate. Caricare la nuova versione?",
  "tp.personal.member_deleted":
    "{member} non è più nella libreria. La nuova versione mostra le pagine della band.",
  "tp.personal.not_loadable":
    "Le versioni personali di {member} ora violano una regola del palco; la versione aperta resta.",
  "tp.personal.layerFailed":
    "Non è stato possibile leggere le versioni personali di {member}; vengono mostrate le pagine della band.",

  "error.personal_not_loadable":
    "Le versioni personali del membro non possono essere mostrate sul palco.",
  "action.create_member": "Membro «{member}» aggiunto",
  "action.update_member": "Membro «{member}» modificato",
  "action.delete_member": "Membro «{member}» e le sue versioni personali spostati nel cestino",
  "action.create_personal_content": "Versione personale di {member} creata («{song}»)",
  "action.update_personal_content": "Versione personale di {member} modificata («{song}»)",
  "action.delete_personal_content":
    "Versione personale di {member} spostata nel cestino («{song}»)",
  "action.retarget_personal_content":
    "Versione personale di {member} assegnata a un’altra pagina («{song}»)",
  "action.assign_pdf": "Pagine PDF assegnate a {member} («{song}»)",
  "trash.member": "Membro «{member}»",
  "trash.personal": "Versione personale di {member} («{song}»)",
};

export const membersEs: Record<MembersKey, string> = {
  "nav.members": "Miembros",

  "members.title": "Miembros",
  "members.intro":
    "Los miembros de la banda. Sus versiones propias de las páginas se editan en las páginas de una canción con «Editar para». Quien dejó la banda conserva su contenido.",
  "members.loading": "Cargando…",
  "members.shareFirst": "Comparte primero esta banda para invitar a miembros.",
  "members.shareFirstButton": "Compartir esta banda…",
  "members.empty": "Esta banda aún no tiene miembros.",
  "members.listLabel": "Miembros de la banda",
  "members.add": "Añadir miembro",
  "members.formNew": "Nuevo miembro",
  "members.formEdit": "Cambiar miembro",
  "members.name": "Nombre",
  "members.instruments": "Instrumentos",
  "members.instrumentsHint": "Separar con comas, p. ej. «Guitarra, Voz».",
  "members.roleLabel": "Función",
  "members.roleHint": "Quién puede cambiar qué llegará más adelante con las cuentas de la banda.",
  "members.role.member": "Miembro",
  "members.role.editor": "Redactor",
  "members.role.admin": "Administrador",
  "members.create": "Añadir",
  "members.save": "Guardar cambios",
  "members.cancel": "Cancelar",
  "members.edit": "Cambiar",
  "members.editLabel": "Cambiar «{name}»",
  "members.left": "Dejó la banda",
  "members.leave": "Dejó la banda",
  "members.leaveLabel": "«{name}» dejó la banda",
  "members.back": "De vuelta en la banda",
  "members.backLabel": "«{name}» está de vuelta en la banda",
  "members.delete": "Eliminar…",
  "members.deleteLabel": "Eliminar «{name}»…",
  "members.noInstruments": "Sin instrumentos",
  "members.contents": "Versiones propias: {n}",
  "members.unreferenced": "sin página: {n}",
  "members.drafts": "sin terminar: {n}",
  "members.stale":
    "Este miembro se cambió en otro lugar. La lista se cargó de nuevo; inténtalo otra vez.",
  "members.delete.title": "¿Eliminar «{name}»?",
  "members.delete.leaveFirst":
    "Si el miembro solo dejó la banda, elige «Dejó la banda»: el miembro y su contenido se quedan.",
  "members.delete.contents": "Sus versiones propias van con él a la papelera: {n}.",
  "members.delete.undo": "Puedes deshacerlo o restaurar el miembro desde la papelera.",
  "members.delete.blockedDrafts":
    "El miembro tiene {n} versiones propias sin terminar en este ordenador. Termínalas o descártalas primero.",
  "members.delete.blockedAccount": "Este miembro es la cuenta de la banda de este ordenador.",
  "members.delete.confirm": "Eliminar miembro",

  "editFor.label": "Editar para:",
  "editFor.band": "Banda (compartida)",
  "editFor.left": "{name} (dejó la banda)",
  "editFor.hintBand": "Editas las páginas de la banda que ven todos.",
  "editFor.hintMember":
    "Editas las versiones propias de este miembro; las páginas de la banda no cambian.",

  "memberPages.title": "Páginas de «{arrangement}» para {member}",
  "memberPages.intro":
    "Para cada página del escenario: qué ve este miembro y de dónde viene. Una versión propia sustituye la página de la banda solo para este miembro.",
  "memberPages.memberLeft": "{member} dejó la banda; su contenido se conserva.",
  "memberPages.source.own_page": "Versión propia",
  "memberPages.source.own_song": "Versión propia para toda la canción",
  "memberPages.source.shared": "Página de la banda",
  "memberPages.kind.richtext": "texto",
  "memberPages.kind.chordpro": "texto ChordPro",
  "memberPages.kind.canvas": "página libre",
  "memberPages.kind.pdf_view": "vista PDF",
  "memberPages.mark.doesNotFit": "No cabe en el escenario",
  "memberPages.mark.newWithout": "Página nueva sin versión propia",
  "memberPages.newWithoutHint":
    "{n} páginas no tienen versión propia mientras otras sí (p. ej. páginas añadidas después): allí el miembro ve su versión para toda la canción o la página de la banda.",
  "memberPages.previewLabel": "Página {n} tal como la ve {member}",
  "memberPages.makeOwn": "Crear mi versión",
  "memberPages.makeOwnLabel": "Crear una versión propia de la página {n}",
  "memberPages.made":
    "Versión propia de la página {n} creada. Elige «Editar mi versión» para cambiarla.",
  "memberPages.editOwn": "Editar mi versión",
  "memberPages.editOwnLabel": "Editar la versión propia de la página {n}",
  "memberPages.back": "Volver a la versión de la banda…",
  "memberPages.backLabel": "Página {n}: volver a la versión de la banda…",
  "memberPages.songWide": "Versión propia para toda la canción",
  "memberPages.songWideHas": "Versión propia para toda la canción ({kind})",
  "memberPages.songWideWhat": "toda la canción",
  "memberPages.editSongWide": "Editar la versión para toda la canción",
  "memberPages.backSong": "Volver a la versión de la banda…",
  "memberPages.assignPdf": "Páginas PDF…",
  "memberPages.backTitle": "¿Volver a la versión de la banda: {what}?",
  "memberPages.backText":
    "La versión propia de {member} va a la papelera; se vuelve a mostrar la página de la banda (o la versión para toda la canción). Puedes deshacerlo.",
  "memberPages.backTextDraft":
    "Esta versión propia solo existe como borrador sin terminar en este ordenador. Se descarta y no se puede restaurar.",
  "memberPages.backConfirm": "Volver a la versión de la banda",
  "memberPages.backBlockedDraft":
    "Esta versión propia tiene cambios sin terminar. Ábrela y termínalos o descártalos primero.",
  "memberPages.draftDiscarded": "La versión propia sin terminar se descartó.",
  "memberPages.draftOnlyTitle": "Versiones propias sin terminar (aún no guardadas para la banda)",

  "personalEditor.title": "Página {n} de «{arrangement}» – versión propia de {member}",
  "personalEditor.titleSong": "«{arrangement}» – versión de {member} para toda la canción",
  "personalEditor.titleNoPage": "«{arrangement}» – versión propia de {member} (sin página)",
  "personalEditor.finished": "La versión propia está guardada. El miembro la ve en el escenario.",
  "personalEditor.fitText":
    "Todavía no se puede guardar como versión propia. Mientras tanto, el miembro ve la última versión propia guardada que cabe (o la página de la banda).",
  "personalEditor.discardText":
    "Tu borrador se elimina. No se puede deshacer. La versión propia vuelve a su último estado guardado.",
  "personalEditor.staleText":
    "La versión propia guardada cambió después de que empezaras tu borrador (por ejemplo, por una sincronización). Compara ambas versiones y elige cuál conservar.",
  "personalEditor.staleLibrary": "La versión propia guardada ahora",
  "personalEditor.keepMineTitle": "¿Sustituir la versión propia guardada por tu borrador?",
  "personalEditor.keepMineText":
    "Tu borrador sustituye la versión propia guardada más reciente. Puedes deshacerlo después.",

  "personal.item.page": "Página {page} de «{arrangement}» («{song}»)",
  "personal.item.song": "Toda la canción: «{arrangement}» («{song}»)",
  "personal.item.noPage": "Sin página: «{arrangement}» («{song}»)",
  "personal.targetDuplicate":
    "El miembro ya tiene una versión propia allí. Edita esa o vuelve primero a la versión de la banda.",
  "personal.targetInvalid": "Esta página ya no forma parte del arreglo de la canción.",

  "unreferenced.title": "Contenido sin página",
  "unreferenced.hint":
    "Versiones propias cuya página de la banda se eliminó. Se conservan: asígnalas de nuevo a una página o quítalas.",
  "unreferenced.assign": "Asignar a una página…",
  "unreferenced.assignLabel": "Asignar a una página: {what}",
  "unreferenced.assignTitle": "Asignar a una página",
  "unreferenced.target": "Mostrar en",
  "unreferenced.wholeSong": "Toda la canción",
  "unreferenced.assignConfirm": "Asignar",
  "unreferenced.doesNotFit": "En esa página no cabe en el escenario. No se cambió nada.",
  "unreferenced.remove": "Quitar…",
  "unreferenced.removeLabel": "Quitar: {what}",
  "unreferenced.removeTitle": "¿Quitar este contenido?",
  "unreferenced.removeText": "Va a la papelera. Puedes deshacerlo.",
  "unreferenced.removeConfirm": "Quitar",

  "assign.title": "Páginas PDF para {member}",
  "assign.intro":
    "Mostrar páginas PDF en un rango de páginas del escenario como versiones propias de este miembro. Las versiones propias existentes en el rango se sustituyen; todo se deshace en un solo paso.",
  "assign.pdf": "Archivo PDF",
  "assign.noPdfs": "La banda aún no tiene PDF",
  "assign.pdfPages": "Página(s) PDF",
  "assign.pdfPagesHint": "p. ej. «1» o «1-3, 5»; páginas del PDF: {count}.",
  "assign.from": "Páginas del escenario de",
  "assign.to": "a",
  "assign.mode": "Cómo",
  "assign.mode.all":
    "Cada página del escenario muestra estas páginas PDF (varias: pasarlas en la página)",
  "assign.mode.one_each": "Una página PDF por página del escenario, en orden",
  "assign.preview": "Mostrar los cambios",
  "assign.previewTitle": "{creates} nuevas, {replaces} sustituidas",
  "assign.row.create": "Página {n}: nueva versión propia – {pdf}",
  "assign.row.replace": "Página {n}: {before} → {pdf}",
  "assign.row.unchanged": "Página {n}: ya {pdf}",
  "assign.rowDraft": "tiene cambios sin terminar",
  "assign.pdfPage": "página PDF {page}",
  "assign.pdfPagesList": "páginas PDF {pages}",
  "assign.apply": "Asignar",
  "assign.done": "Páginas PDF asignadas: {creates} nuevas, {replaces} sustituidas.",
  "assign.blockedDrafts":
    "Algunas versiones propias del rango tienen cambios sin terminar. Termínalos o descártalos primero.",
  "assign.problem.noPdf": "Elige un PDF.",
  "assign.problem.pdfPages": "Las páginas PDF no se entienden o no están en el PDF.",
  "assign.problem.range": "Elige un rango de páginas del escenario (de ≤ a).",
  "assign.problem.oneEach":
    "«Una página PDF por página del escenario» necesita tantas páginas PDF como páginas del escenario en el rango.",

  "tp.as": "como",
  "tp.asBand": "Grupo",
  "tp.statusMember": "{show} · {phase} · como {member}",
  "tp.viewAs.band": "Vista: banda",
  "tp.viewAs.member": "Vista: {member}",
  "tp.personalNotLoadable":
    "«{show}» no se puede abrir como este miembro: una de sus versiones propias incumple una regla del escenario. El concierto en sí está bien; ábrelo como banda o corrige la versión propia.",
  "tp.memberRecovery.personal_layer_invalid":
    "No se pudieron restaurar las versiones propias del miembro; se muestran las páginas de la banda.",
  "tp.memberRecovery.member_deleted":
    "El miembro ya no está en la biblioteca de la banda; se muestran las páginas de la banda.",
  "tp.memberRecovery.other":
    "La vista del miembro no está disponible ({code}); se muestran las páginas de la banda.",
  "tp.personal.changed":
    "Las versiones propias de {member} han cambiado. ¿Cargar la nueva versión?",
  "tp.personal.member_deleted":
    "{member} ya no está en la biblioteca. La nueva versión muestra las páginas de la banda.",
  "tp.personal.not_loadable":
    "Las versiones propias de {member} incumplen ahora una regla del escenario; la versión abierta se mantiene.",
  "tp.personal.layerFailed":
    "No se pudieron leer las versiones propias de {member}; se muestran las páginas de la banda.",

  "error.personal_not_loadable":
    "Las versiones propias del miembro no se pueden mostrar en el escenario.",
  "action.create_member": "Miembro «{member}» añadido",
  "action.update_member": "Miembro «{member}» cambiado",
  "action.delete_member": "Miembro «{member}» y sus versiones propias movidos a la papelera",
  "action.create_personal_content": "Versión propia de {member} creada («{song}»)",
  "action.update_personal_content": "Versión propia de {member} cambiada («{song}»)",
  "action.delete_personal_content": "Versión propia de {member} movida a la papelera («{song}»)",
  "action.retarget_personal_content":
    "Versión propia de {member} asignada a otra página («{song}»)",
  "action.assign_pdf": "Páginas PDF asignadas a {member} («{song}»)",
  "trash.member": "Miembro «{member}»",
  "trash.personal": "Versión propia de {member} («{song}»)",
};
