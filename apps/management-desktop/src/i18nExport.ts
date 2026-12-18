// UI strings of the ChordPro export in the desktop (M3.7b, ADR-0013 M3.7a amendment): the page
// list's export action, its notices, the export warnings of `cs-app` (one text per code, with
// a singular form where a count is shown) and the refusal of a target inside the library.
// Merged into the tables of i18n.ts. Every locale is typed against the `en` keys. fr/it/es:
// drafts – native-speaker review required before release (ADR-0016).

export const exportEn = {
  "pages.exportChordPro": "Export as ChordPro…",

  "export.busy": "Choose where to save the file in the dialog…",
  "export.cancelled": "Export cancelled. No file was written.",
  "export.done": "“{file}” was written.",
  "export.warningsIntro": "Not everything is in the file:",
  "export.failed": "The file could not be written. Nothing in the library was changed.",
  "error.target_in_library":
    "This folder belongs to the app's library. Choose another folder for the file.",

  "export.warn.voice_colours_dropped":
    "Voice colours are not in the file: {count} lines, the first on page {page}.",
  "export.warn.voice_colours_droppedOne":
    "Voice colours are not in the file: 1 line, on page {page}.",
  "export.warn.bold_dropped":
    "Bold text is not in the file: {count} lines, the first on page {page}.",
  "export.warn.bold_droppedOne": "Bold text is not in the file: 1 line, on page {page}.",
  "export.warn.chord_skipped":
    "{count} chords could not be written (ChordPro cannot hold them), the first “{chord}” on page {page}.",
  "export.warn.chord_skippedOne":
    "The chord “{chord}” on page {page} could not be written (ChordPro cannot hold it).",
  "export.warn.chord_moved":
    "{count} chords were not on a character and were moved to the nearest one, the first on page {page}.",
  "export.warn.chord_movedOne":
    "A chord on page {page} was not on a character and was moved to the nearest one.",
  "export.warn.control_characters_replaced":
    "{count} control characters were written as spaces, the first on page {page}.",
  "export.warn.control_characters_replacedOne":
    "A control character on page {page} was written as a space.",
  "export.warn.canvas_text_exported":
    "Page {page} is a canvas page: its {count} text boxes were written as plain lines.",
  "export.warn.canvas_text_exportedOne":
    "Page {page} is a canvas page: its text box was written as plain lines.",
  "export.warn.image_skipped": "Page {page}: {count} images are not in the file.",
  "export.warn.image_skippedOne": "Page {page}: an image is not in the file.",
  "export.warn.pdf_view_skipped": "Page {page}: {count} PDF views are not in the file.",
  "export.warn.pdf_view_skippedOne": "Page {page}: a PDF view is not in the file.",
  "export.warn.empty_page": "Page {page} has no text (an import will not create it again).",
  "export.warn.draft_not_exported":
    "Page {page} has unfinished changes on this computer: the band's version was exported.",
  "export.warn.unlisted_drafts_not_exported":
    "{count} new pages that are only drafts on this computer are not in the file.",
  "export.warn.unlisted_drafts_not_exportedOne":
    "A new page that is only a draft on this computer is not in the file.",
  "export.warn.unknown": "Not everything could be written exactly as in the app ({code}).",
} as const;

export type ExportKey = keyof typeof exportEn;

export const exportDe: Record<ExportKey, string> = {
  "pages.exportChordPro": "Als ChordPro exportieren…",

  "export.busy": "Wähle im Dialog, wo die Datei gespeichert wird…",
  "export.cancelled": "Export abgebrochen. Es wurde keine Datei geschrieben.",
  "export.done": "„{file}“ wurde geschrieben.",
  "export.warningsIntro": "Nicht alles steht in der Datei:",
  "export.failed":
    "Die Datei konnte nicht geschrieben werden. In der Bibliothek wurde nichts geändert.",
  "error.target_in_library":
    "Dieser Ordner gehört zur Bibliothek der App. Wähle einen anderen Ordner für die Datei.",

  "export.warn.voice_colours_dropped":
    "Stimmenfarben stehen nicht in der Datei: {count} Zeilen, die erste auf Seite {page}.",
  "export.warn.voice_colours_droppedOne":
    "Stimmenfarben stehen nicht in der Datei: 1 Zeile, auf Seite {page}.",
  "export.warn.bold_dropped":
    "Fettdruck steht nicht in der Datei: {count} Zeilen, die erste auf Seite {page}.",
  "export.warn.bold_droppedOne": "Fettdruck steht nicht in der Datei: 1 Zeile, auf Seite {page}.",
  "export.warn.chord_skipped":
    "{count} Akkorde konnten nicht geschrieben werden (ChordPro kann sie nicht darstellen), der erste „{chord}“ auf Seite {page}.",
  "export.warn.chord_skippedOne":
    "Der Akkord „{chord}“ auf Seite {page} konnte nicht geschrieben werden (ChordPro kann ihn nicht darstellen).",
  "export.warn.chord_moved":
    "{count} Akkorde standen an keinem Zeichen und wurden zum nächsten verschoben, der erste auf Seite {page}.",
  "export.warn.chord_movedOne":
    "Ein Akkord auf Seite {page} stand an keinem Zeichen und wurde zum nächsten verschoben.",
  "export.warn.control_characters_replaced":
    "{count} Steuerzeichen wurden als Leerzeichen geschrieben, das erste auf Seite {page}.",
  "export.warn.control_characters_replacedOne":
    "Ein Steuerzeichen auf Seite {page} wurde als Leerzeichen geschrieben.",
  "export.warn.canvas_text_exported":
    "Seite {page} ist eine Canvas-Seite: ihre {count} Textfelder wurden als einfache Zeilen geschrieben.",
  "export.warn.canvas_text_exportedOne":
    "Seite {page} ist eine Canvas-Seite: ihr Textfeld wurde als einfache Zeilen geschrieben.",
  "export.warn.image_skipped": "Seite {page}: {count} Bilder stehen nicht in der Datei.",
  "export.warn.image_skippedOne": "Seite {page}: ein Bild steht nicht in der Datei.",
  "export.warn.pdf_view_skipped": "Seite {page}: {count} PDF-Ansichten stehen nicht in der Datei.",
  "export.warn.pdf_view_skippedOne": "Seite {page}: eine PDF-Ansicht steht nicht in der Datei.",
  "export.warn.empty_page": "Seite {page} hat keinen Text (ein Import legt sie nicht wieder an).",
  "export.warn.draft_not_exported":
    "Seite {page} hat unfertige Änderungen auf diesem Computer: exportiert wurde die Fassung der Band.",
  "export.warn.unlisted_drafts_not_exported":
    "{count} neue Seiten, die nur Entwürfe auf diesem Computer sind, stehen nicht in der Datei.",
  "export.warn.unlisted_drafts_not_exportedOne":
    "Eine neue Seite, die nur ein Entwurf auf diesem Computer ist, steht nicht in der Datei.",
  "export.warn.unknown": "Nicht alles konnte genau wie in der App geschrieben werden ({code}).",
};

export const exportFr: Record<ExportKey, string> = {
  "pages.exportChordPro": "Exporter en ChordPro…",

  "export.busy": "Choisissez dans la boîte de dialogue où enregistrer le fichier…",
  "export.cancelled": "Export annulé. Aucun fichier n'a été écrit.",
  "export.done": "« {file} » a été écrit.",
  "export.warningsIntro": "Tout n'est pas dans le fichier :",
  "export.failed": "Le fichier n'a pas pu être écrit. Rien n'a été modifié dans la bibliothèque.",
  "error.target_in_library":
    "Ce dossier fait partie de la bibliothèque de l'application. Choisissez un autre dossier pour le fichier.",

  "export.warn.voice_colours_dropped":
    "Les couleurs des voix ne sont pas dans le fichier : {count} lignes, la première à la page {page}.",
  "export.warn.voice_colours_droppedOne":
    "Les couleurs des voix ne sont pas dans le fichier : 1 ligne, à la page {page}.",
  "export.warn.bold_dropped":
    "Le gras n'est pas dans le fichier : {count} lignes, la première à la page {page}.",
  "export.warn.bold_droppedOne": "Le gras n'est pas dans le fichier : 1 ligne, à la page {page}.",
  "export.warn.chord_skipped":
    "{count} accords n'ont pas pu être écrits (ChordPro ne peut pas les contenir), le premier « {chord} » à la page {page}.",
  "export.warn.chord_skippedOne":
    "L'accord « {chord} » de la page {page} n'a pas pu être écrit (ChordPro ne peut pas le contenir).",
  "export.warn.chord_moved":
    "{count} accords n'étaient pas sur un caractère et ont été déplacés vers le plus proche, le premier à la page {page}.",
  "export.warn.chord_movedOne":
    "Un accord de la page {page} n'était pas sur un caractère et a été déplacé vers le plus proche.",
  "export.warn.control_characters_replaced":
    "{count} caractères de contrôle ont été écrits comme des espaces, le premier à la page {page}.",
  "export.warn.control_characters_replacedOne":
    "Un caractère de contrôle de la page {page} a été écrit comme un espace.",
  "export.warn.canvas_text_exported":
    "La page {page} est une page canevas : ses {count} zones de texte ont été écrites comme des lignes simples.",
  "export.warn.canvas_text_exportedOne":
    "La page {page} est une page canevas : sa zone de texte a été écrite comme des lignes simples.",
  "export.warn.image_skipped": "Page {page} : {count} images ne sont pas dans le fichier.",
  "export.warn.image_skippedOne": "Page {page} : une image n'est pas dans le fichier.",
  "export.warn.pdf_view_skipped": "Page {page} : {count} vues PDF ne sont pas dans le fichier.",
  "export.warn.pdf_view_skippedOne": "Page {page} : une vue PDF n'est pas dans le fichier.",
  "export.warn.empty_page": "La page {page} n'a pas de texte (une importation ne la recréera pas).",
  "export.warn.draft_not_exported":
    "La page {page} a des modifications non terminées sur cet ordinateur : la version du groupe a été exportée.",
  "export.warn.unlisted_drafts_not_exported":
    "{count} nouvelles pages qui ne sont que des brouillons sur cet ordinateur ne sont pas dans le fichier.",
  "export.warn.unlisted_drafts_not_exportedOne":
    "Une nouvelle page qui n'est qu'un brouillon sur cet ordinateur n'est pas dans le fichier.",
  "export.warn.unknown": "Tout n'a pas pu être écrit exactement comme dans l'application ({code}).",
};

export const exportIt: Record<ExportKey, string> = {
  "pages.exportChordPro": "Esporta come ChordPro…",

  "export.busy": "Scegli nella finestra di dialogo dove salvare il file…",
  "export.cancelled": "Esportazione annullata. Nessun file è stato scritto.",
  "export.done": "«{file}» è stato scritto.",
  "export.warningsIntro": "Non tutto è nel file:",
  "export.failed": "Non è stato possibile scrivere il file. Nella libreria non è cambiato nulla.",
  "error.target_in_library":
    "Questa cartella fa parte della libreria dell'app. Scegli un'altra cartella per il file.",

  "export.warn.voice_colours_dropped":
    "I colori delle voci non sono nel file: {count} righe, la prima a pagina {page}.",
  "export.warn.voice_colours_droppedOne":
    "I colori delle voci non sono nel file: 1 riga, a pagina {page}.",
  "export.warn.bold_dropped":
    "Il grassetto non è nel file: {count} righe, la prima a pagina {page}.",
  "export.warn.bold_droppedOne": "Il grassetto non è nel file: 1 riga, a pagina {page}.",
  "export.warn.chord_skipped":
    "Non è stato possibile scrivere {count} accordi (ChordPro non li può contenere), il primo «{chord}» a pagina {page}.",
  "export.warn.chord_skippedOne":
    "Non è stato possibile scrivere l'accordo «{chord}» a pagina {page} (ChordPro non lo può contenere).",
  "export.warn.chord_moved":
    "{count} accordi non erano su un carattere e sono stati spostati su quello più vicino, il primo a pagina {page}.",
  "export.warn.chord_movedOne":
    "Un accordo a pagina {page} non era su un carattere ed è stato spostato su quello più vicino.",
  "export.warn.control_characters_replaced":
    "{count} caratteri di controllo sono stati scritti come spazi, il primo a pagina {page}.",
  "export.warn.control_characters_replacedOne":
    "Un carattere di controllo a pagina {page} è stato scritto come spazio.",
  "export.warn.canvas_text_exported":
    "La pagina {page} è una pagina canvas: le sue {count} caselle di testo sono state scritte come righe semplici.",
  "export.warn.canvas_text_exportedOne":
    "La pagina {page} è una pagina canvas: la sua casella di testo è stata scritta come righe semplici.",
  "export.warn.image_skipped": "Pagina {page}: {count} immagini non sono nel file.",
  "export.warn.image_skippedOne": "Pagina {page}: un'immagine non è nel file.",
  "export.warn.pdf_view_skipped": "Pagina {page}: {count} viste PDF non sono nel file.",
  "export.warn.pdf_view_skippedOne": "Pagina {page}: una vista PDF non è nel file.",
  "export.warn.empty_page": "La pagina {page} non ha testo (un'importazione non la ricreerà).",
  "export.warn.draft_not_exported":
    "La pagina {page} ha modifiche non concluse su questo computer: è stata esportata la versione della band.",
  "export.warn.unlisted_drafts_not_exported":
    "{count} nuove pagine che sono solo bozze su questo computer non sono nel file.",
  "export.warn.unlisted_drafts_not_exportedOne":
    "Una nuova pagina che è solo una bozza su questo computer non è nel file.",
  "export.warn.unknown": "Non tutto è stato scritto esattamente come nell'app ({code}).",
};

export const exportEs: Record<ExportKey, string> = {
  "pages.exportChordPro": "Exportar como ChordPro…",

  "export.busy": "Elige en el cuadro de diálogo dónde guardar el archivo…",
  "export.cancelled": "Exportación cancelada. No se ha escrito ningún archivo.",
  "export.done": "Se ha escrito «{file}».",
  "export.warningsIntro": "No todo está en el archivo:",
  "export.failed": "No se ha podido escribir el archivo. No se ha cambiado nada en la biblioteca.",
  "error.target_in_library":
    "Esta carpeta forma parte de la biblioteca de la aplicación. Elige otra carpeta para el archivo.",

  "export.warn.voice_colours_dropped":
    "Los colores de las voces no están en el archivo: {count} líneas, la primera en la página {page}.",
  "export.warn.voice_colours_droppedOne":
    "Los colores de las voces no están en el archivo: 1 línea, en la página {page}.",
  "export.warn.bold_dropped":
    "La negrita no está en el archivo: {count} líneas, la primera en la página {page}.",
  "export.warn.bold_droppedOne": "La negrita no está en el archivo: 1 línea, en la página {page}.",
  "export.warn.chord_skipped":
    "No se han podido escribir {count} acordes (ChordPro no puede contenerlos), el primero «{chord}» en la página {page}.",
  "export.warn.chord_skippedOne":
    "No se ha podido escribir el acorde «{chord}» de la página {page} (ChordPro no puede contenerlo).",
  "export.warn.chord_moved":
    "{count} acordes no estaban sobre un carácter y se han movido al más cercano, el primero en la página {page}.",
  "export.warn.chord_movedOne":
    "Un acorde de la página {page} no estaba sobre un carácter y se ha movido al más cercano.",
  "export.warn.control_characters_replaced":
    "{count} caracteres de control se han escrito como espacios, el primero en la página {page}.",
  "export.warn.control_characters_replacedOne":
    "Un carácter de control de la página {page} se ha escrito como espacio.",
  "export.warn.canvas_text_exported":
    "La página {page} es una página de lienzo: sus {count} cuadros de texto se han escrito como líneas simples.",
  "export.warn.canvas_text_exportedOne":
    "La página {page} es una página de lienzo: su cuadro de texto se ha escrito como líneas simples.",
  "export.warn.image_skipped": "Página {page}: {count} imágenes no están en el archivo.",
  "export.warn.image_skippedOne": "Página {page}: una imagen no está en el archivo.",
  "export.warn.pdf_view_skipped": "Página {page}: {count} vistas PDF no están en el archivo.",
  "export.warn.pdf_view_skippedOne": "Página {page}: una vista PDF no está en el archivo.",
  "export.warn.empty_page":
    "La página {page} no tiene texto (una importación no la volverá a crear).",
  "export.warn.draft_not_exported":
    "La página {page} tiene cambios sin terminar en este ordenador: se ha exportado la versión de la banda.",
  "export.warn.unlisted_drafts_not_exported":
    "{count} páginas nuevas que solo son borradores en este ordenador no están en el archivo.",
  "export.warn.unlisted_drafts_not_exportedOne":
    "Una página nueva que solo es un borrador en este ordenador no está en el archivo.",
  "export.warn.unknown":
    "No todo se ha podido escribir exactamente como en la aplicación ({code}).",
};
