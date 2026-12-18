// UI strings of canvas pages in the desktop (M3.6c, ADR-0013): creating a canvas page, the
// image and PDF view pickers of the canvas toolbar, the canvas fit problems (element codes of
// M3.6a), the image refusal codes and the undo text of `add_image`. The canvas editor's own
// words (toolbar buttons, element labels, keyboard hint) come from `@cs/editor`. Merged into the
// tables of i18n.ts. Every locale is typed against the `en` keys. fr/it/es: drafts –
// native-speaker review required before release (ADR-0016).

export const canvasEn = {
  "pages.newCanvas": "Add canvas page",

  "pageEditor.canvasEditorLabel": "Canvas page editor",
  "pageEditor.canvasHint":
    "Drag an element to move it, use its handles to resize it, double-click a text box to type.",
  "canvas.assetsHint":
    "Images and PDFs become part of the band data: every member's devices get a copy. Only add what the band may share (copyright).",

  "canvas.image.adding": "Choose the image in the dialog…",
  "canvas.image.cancelled": "No image was chosen.",
  "canvas.image.added": "“{file}” was added to the band's files and placed on the page.",
  "canvas.image.alreadyPresent":
    "The band already has this image (as “{file}”); it was placed on the page.",
  "canvas.image.repaired": "Its stored file was missing or damaged and has been written again.",
  "canvas.image.noSize": "The size of “{file}” cannot be read, so it cannot be placed.",

  "canvas.pdf.title": "Add a PDF view",
  "canvas.pdf.intro":
    "Choose one of the band's PDFs and the page to show. The view is placed in the middle of the page; move and resize it afterwards.",
  "canvas.pdf.page": "PDF page",
  "canvas.pdf.pageHint": "A page from 1 to {pages}.",
  "canvas.pdf.pageError": "Choose a page from 1 to {pages}.",
  "canvas.pdf.submit": "Add the PDF view",
  "canvas.pdf.added": "A view of page {page} of “{file}” was placed on the page.",

  "canvas.element.text_box": "Text box {n}",
  "canvas.element.image": "Image {n}",
  "canvas.element.pdf_view": "PDF view {n}",
  "canvas.element.unknown": "Element {n}",
  "fit.selectHint": "Choose a problem to select its element.",
  "problem.inElement": "{element}: {problem}",
  "problem.box_line_too_wide": "line {line} is {px} px wider than the box.",
  "problem.box_too_tall": "the text is {px} px taller than the box.",
  "problem.box_chord_past_right_edge": "line {line}: a chord goes {px} px past the box's edge.",
  "problem.box_chords_overlap": "line {line}: two chords overlap ({a} and {b}).",
  "problem.element_outside_frame": "it reaches {px} px past the edge of the stage.",
  "problem.element_too_small": "it is {px} px too small (at least 8 × 8 px).",
  "problem.unknown_asset": "its file is not in this band's data.",
  "problem.wrong_asset_type":
    "its file has the wrong type (an image needs a PNG or JPEG, a PDF view a PDF).",
  "problem.pdf_page_out_of_range": "it shows a page the PDF does not have.",
  "problem.element_invalid": "it is not valid ({detail}).",

  "error.image_empty": "The file is empty.",
  "error.image_too_large": "The image is larger than 20 MB.",
  "error.not_an_image": "The file is not a PNG or JPEG image.",
  "error.image_unsupported":
    "This kind of image cannot be used: choose a PNG or JPEG (not GIF, WebP, HEIC, BMP or SVG).",
  "error.image_malformed": "The image is damaged or incomplete.",
  "error.image_dimensions_too_large":
    "The image has too many pixels (at most 16,384 per side and 50 megapixels).",

  "action.add_image": "Image “{file}” added",
} as const;

type CanvasKey = keyof typeof canvasEn;

export const canvasDe: Record<CanvasKey, string> = {
  "pages.newCanvas": "Canvas-Seite hinzufügen",

  "pageEditor.canvasEditorLabel": "Editor der Canvas-Seite",
  "pageEditor.canvasHint":
    "Ziehe ein Element, um es zu verschieben, ändere die Größe an seinen Griffen, doppelklicke ein Textfeld, um zu schreiben.",
  "canvas.assetsHint":
    "Bilder und PDFs werden Teil der Banddaten: Die Geräte aller Mitglieder bekommen eine Kopie. Füge nur hinzu, was die Band weitergeben darf (Urheberrecht).",

  "canvas.image.adding": "Wähle das Bild im Dialog…",
  "canvas.image.cancelled": "Es wurde kein Bild gewählt.",
  "canvas.image.added":
    "„{file}“ wurde zu den Dateien der Band hinzugefügt und auf die Seite gesetzt.",
  "canvas.image.alreadyPresent":
    "Die Band hat dieses Bild schon (als „{file}“); es wurde auf die Seite gesetzt.",
  "canvas.image.repaired":
    "Die gespeicherte Datei fehlte oder war beschädigt und wurde neu geschrieben.",
  "canvas.image.noSize":
    "Die Größe von „{file}“ ist nicht lesbar, daher kann es nicht platziert werden.",

  "canvas.pdf.title": "PDF-Ansicht hinzufügen",
  "canvas.pdf.intro":
    "Wähle ein PDF der Band und die Seite, die gezeigt werden soll. Die Ansicht wird in die Mitte der Seite gesetzt; verschiebe und vergrößere sie danach.",
  "canvas.pdf.page": "PDF-Seite",
  "canvas.pdf.pageHint": "Eine Seite von 1 bis {pages}.",
  "canvas.pdf.pageError": "Wähle eine Seite von 1 bis {pages}.",
  "canvas.pdf.submit": "PDF-Ansicht hinzufügen",
  "canvas.pdf.added": "Eine Ansicht von Seite {page} aus „{file}“ wurde auf die Seite gesetzt.",

  "canvas.element.text_box": "Textfeld {n}",
  "canvas.element.image": "Bild {n}",
  "canvas.element.pdf_view": "PDF-Ansicht {n}",
  "canvas.element.unknown": "Element {n}",
  "fit.selectHint": "Wähle ein Problem, um sein Element auszuwählen.",
  "problem.inElement": "{element}: {problem}",
  "problem.box_line_too_wide": "Zeile {line} ist {px} px breiter als das Feld.",
  "problem.box_too_tall": "Der Text ist {px} px höher als das Feld.",
  "problem.box_chord_past_right_edge":
    "Zeile {line}: ein Akkord ragt {px} px über den Rand des Felds.",
  "problem.box_chords_overlap": "Zeile {line}: zwei Akkorde überlappen ({a} und {b}).",
  "problem.element_outside_frame": "Es ragt {px} px über den Rand der Bühne.",
  "problem.element_too_small": "Es ist {px} px zu klein (mindestens 8 × 8 px).",
  "problem.unknown_asset": "Seine Datei ist nicht in den Daten dieser Band.",
  "problem.wrong_asset_type":
    "Seine Datei hat den falschen Typ (ein Bild braucht PNG oder JPEG, eine PDF-Ansicht ein PDF).",
  "problem.pdf_page_out_of_range": "Es zeigt eine Seite, die das PDF nicht hat.",
  "problem.element_invalid": "Es ist nicht gültig ({detail}).",

  "error.image_empty": "Die Datei ist leer.",
  "error.image_too_large": "Das Bild ist größer als 20 MB.",
  "error.not_an_image": "Die Datei ist kein PNG- oder JPEG-Bild.",
  "error.image_unsupported":
    "Diese Bildart ist nicht verwendbar: Wähle ein PNG oder JPEG (kein GIF, WebP, HEIC, BMP oder SVG).",
  "error.image_malformed": "Das Bild ist beschädigt oder unvollständig.",
  "error.image_dimensions_too_large":
    "Das Bild hat zu viele Pixel (höchstens 16.384 pro Seite und 50 Megapixel).",

  "action.add_image": "Bild „{file}“ hinzugefügt",
};

// fr: draft – native-speaker review required before release (ADR-0016).
export const canvasFr: Record<CanvasKey, string> = {
  "pages.newCanvas": "Ajouter une page canevas",

  "pageEditor.canvasEditorLabel": "Éditeur de la page canevas",
  "pageEditor.canvasHint":
    "Faites glisser un élément pour le déplacer, utilisez ses poignées pour le redimensionner, double-cliquez sur une zone de texte pour écrire.",
  "canvas.assetsHint":
    "Les images et les PDF font partie des données du groupe : les appareils de chaque membre en reçoivent une copie. N'ajoutez que ce que le groupe peut partager (droits d'auteur).",

  "canvas.image.adding": "Choisissez l'image dans la boîte de dialogue…",
  "canvas.image.cancelled": "Aucune image n'a été choisie.",
  "canvas.image.added": "« {file} » a été ajoutée aux fichiers du groupe et placée sur la page.",
  "canvas.image.alreadyPresent":
    "Le groupe a déjà cette image (sous le nom « {file} ») ; elle a été placée sur la page.",
  "canvas.image.repaired": "Son fichier enregistré manquait ou était endommagé et a été réécrit.",
  "canvas.image.noSize": "La taille de « {file} » est illisible : elle ne peut pas être placée.",

  "canvas.pdf.title": "Ajouter une vue PDF",
  "canvas.pdf.intro":
    "Choisissez un PDF du groupe et la page à afficher. La vue est placée au milieu de la page ; déplacez-la et redimensionnez-la ensuite.",
  "canvas.pdf.page": "Page du PDF",
  "canvas.pdf.pageHint": "Une page de 1 à {pages}.",
  "canvas.pdf.pageError": "Choisissez une page de 1 à {pages}.",
  "canvas.pdf.submit": "Ajouter la vue PDF",
  "canvas.pdf.added": "Une vue de la page {page} de « {file} » a été placée sur la page.",

  "canvas.element.text_box": "Zone de texte {n}",
  "canvas.element.image": "Image {n}",
  "canvas.element.pdf_view": "Vue PDF {n}",
  "canvas.element.unknown": "Élément {n}",
  "fit.selectHint": "Choisissez un problème pour sélectionner son élément.",
  "problem.inElement": "{element} : {problem}",
  "problem.box_line_too_wide": "la ligne {line} dépasse la zone de {px} px.",
  "problem.box_too_tall": "le texte dépasse la hauteur de la zone de {px} px.",
  "problem.box_chord_past_right_edge":
    "ligne {line} : un accord dépasse le bord de la zone de {px} px.",
  "problem.box_chords_overlap": "ligne {line} : deux accords se chevauchent ({a} et {b}).",
  "problem.element_outside_frame": "il dépasse le bord de la scène de {px} px.",
  "problem.element_too_small": "il est trop petit de {px} px (au moins 8 × 8 px).",
  "problem.unknown_asset": "son fichier n'est pas dans les données de ce groupe.",
  "problem.wrong_asset_type":
    "son fichier n'a pas le bon type (une image demande un PNG ou un JPEG, une vue PDF un PDF).",
  "problem.pdf_page_out_of_range": "il affiche une page que le PDF n'a pas.",
  "problem.element_invalid": "il n'est pas valide ({detail}).",

  "error.image_empty": "Le fichier est vide.",
  "error.image_too_large": "L'image dépasse 20 Mo.",
  "error.not_an_image": "Le fichier n'est pas une image PNG ou JPEG.",
  "error.image_unsupported":
    "Ce type d'image ne peut pas être utilisé : choisissez un PNG ou un JPEG (pas de GIF, WebP, HEIC, BMP ni SVG).",
  "error.image_malformed": "L'image est endommagée ou incomplète.",
  "error.image_dimensions_too_large":
    "L'image a trop de pixels (au plus 16 384 par côté et 50 mégapixels).",

  "action.add_image": "Image « {file} » ajoutée",
};

// it: draft – native-speaker review required before release (ADR-0016).
export const canvasIt: Record<CanvasKey, string> = {
  "pages.newCanvas": "Aggiungi pagina canvas",

  "pageEditor.canvasEditorLabel": "Editor della pagina canvas",
  "pageEditor.canvasHint":
    "Trascina un elemento per spostarlo, usa le maniglie per ridimensionarlo, fai doppio clic su una casella di testo per scrivere.",
  "canvas.assetsHint":
    "Immagini e PDF diventano parte dei dati della band: i dispositivi di ogni membro ne ricevono una copia. Aggiungi solo ciò che la band può condividere (diritto d'autore).",

  "canvas.image.adding": "Scegli l'immagine nella finestra di dialogo…",
  "canvas.image.cancelled": "Nessuna immagine scelta.",
  "canvas.image.added": "“{file}” è stata aggiunta ai file della band e posizionata sulla pagina.",
  "canvas.image.alreadyPresent":
    "La band ha già questa immagine (come “{file}”); è stata posizionata sulla pagina.",
  "canvas.image.repaired": "Il suo file salvato mancava o era danneggiato ed è stato riscritto.",
  "canvas.image.noSize":
    "Le dimensioni di “{file}” non sono leggibili, quindi non può essere posizionata.",

  "canvas.pdf.title": "Aggiungi una vista PDF",
  "canvas.pdf.intro":
    "Scegli un PDF della band e la pagina da mostrare. La vista viene posizionata al centro della pagina; spostala e ridimensionala dopo.",
  "canvas.pdf.page": "Pagina del PDF",
  "canvas.pdf.pageHint": "Una pagina da 1 a {pages}.",
  "canvas.pdf.pageError": "Scegli una pagina da 1 a {pages}.",
  "canvas.pdf.submit": "Aggiungi la vista PDF",
  "canvas.pdf.added": "Una vista della pagina {page} di “{file}” è stata posizionata sulla pagina.",

  "canvas.element.text_box": "Casella di testo {n}",
  "canvas.element.image": "Immagine {n}",
  "canvas.element.pdf_view": "Vista PDF {n}",
  "canvas.element.unknown": "Elemento {n}",
  "fit.selectHint": "Scegli un problema per selezionare il suo elemento.",
  "problem.inElement": "{element}: {problem}",
  "problem.box_line_too_wide": "la riga {line} è più larga della casella di {px} px.",
  "problem.box_too_tall": "il testo è più alto della casella di {px} px.",
  "problem.box_chord_past_right_edge":
    "riga {line}: un accordo supera il bordo della casella di {px} px.",
  "problem.box_chords_overlap": "riga {line}: due accordi si sovrappongono ({a} e {b}).",
  "problem.element_outside_frame": "supera il bordo del palco di {px} px.",
  "problem.element_too_small": "è troppo piccolo di {px} px (almeno 8 × 8 px).",
  "problem.unknown_asset": "il suo file non è nei dati di questa band.",
  "problem.wrong_asset_type":
    "il suo file è del tipo sbagliato (un'immagine richiede PNG o JPEG, una vista PDF un PDF).",
  "problem.pdf_page_out_of_range": "mostra una pagina che il PDF non ha.",
  "problem.element_invalid": "non è valido ({detail}).",

  "error.image_empty": "Il file è vuoto.",
  "error.image_too_large": "L'immagine supera i 20 MB.",
  "error.not_an_image": "Il file non è un'immagine PNG o JPEG.",
  "error.image_unsupported":
    "Questo tipo di immagine non si può usare: scegli un PNG o un JPEG (non GIF, WebP, HEIC, BMP o SVG).",
  "error.image_malformed": "L'immagine è danneggiata o incompleta.",
  "error.image_dimensions_too_large":
    "L'immagine ha troppi pixel (al massimo 16.384 per lato e 50 megapixel).",

  "action.add_image": "Immagine “{file}” aggiunta",
};

// es: draft – native-speaker review required before release (ADR-0016).
export const canvasEs: Record<CanvasKey, string> = {
  "pages.newCanvas": "Añadir página de lienzo",

  "pageEditor.canvasEditorLabel": "Editor de la página de lienzo",
  "pageEditor.canvasHint":
    "Arrastra un elemento para moverlo, usa sus tiradores para cambiar su tamaño, haz doble clic en un cuadro de texto para escribir.",
  "canvas.assetsHint":
    "Las imágenes y los PDF pasan a formar parte de los datos de la banda: los dispositivos de cada miembro reciben una copia. Añade solo lo que la banda pueda compartir (derechos de autor).",

  "canvas.image.adding": "Elige la imagen en el diálogo…",
  "canvas.image.cancelled": "No se eligió ninguna imagen.",
  "canvas.image.added": "«{file}» se añadió a los archivos de la banda y se colocó en la página.",
  "canvas.image.alreadyPresent":
    "La banda ya tiene esta imagen (como «{file}»); se colocó en la página.",
  "canvas.image.repaired": "Su archivo guardado faltaba o estaba dañado y se ha vuelto a escribir.",
  "canvas.image.noSize": "No se puede leer el tamaño de «{file}», así que no se puede colocar.",

  "canvas.pdf.title": "Añadir una vista PDF",
  "canvas.pdf.intro":
    "Elige un PDF de la banda y la página que se mostrará. La vista se coloca en el centro de la página; muévela y cambia su tamaño después.",
  "canvas.pdf.page": "Página del PDF",
  "canvas.pdf.pageHint": "Una página de 1 a {pages}.",
  "canvas.pdf.pageError": "Elige una página de 1 a {pages}.",
  "canvas.pdf.submit": "Añadir la vista PDF",
  "canvas.pdf.added": "Se colocó en la página una vista de la página {page} de «{file}».",

  "canvas.element.text_box": "Cuadro de texto {n}",
  "canvas.element.image": "Imagen {n}",
  "canvas.element.pdf_view": "Vista PDF {n}",
  "canvas.element.unknown": "Elemento {n}",
  "fit.selectHint": "Elige un problema para seleccionar su elemento.",
  "problem.inElement": "{element}: {problem}",
  "problem.box_line_too_wide": "la línea {line} es {px} px más ancha que el cuadro.",
  "problem.box_too_tall": "el texto es {px} px más alto que el cuadro.",
  "problem.box_chord_past_right_edge":
    "línea {line}: un acorde sobrepasa el borde del cuadro en {px} px.",
  "problem.box_chords_overlap": "línea {line}: dos acordes se superponen ({a} y {b}).",
  "problem.element_outside_frame": "sobrepasa el borde del escenario en {px} px.",
  "problem.element_too_small": "es {px} px demasiado pequeño (al menos 8 × 8 px).",
  "problem.unknown_asset": "su archivo no está en los datos de esta banda.",
  "problem.wrong_asset_type":
    "su archivo es del tipo equivocado (una imagen necesita PNG o JPEG, una vista PDF un PDF).",
  "problem.pdf_page_out_of_range": "muestra una página que el PDF no tiene.",
  "problem.element_invalid": "no es válido ({detail}).",

  "error.image_empty": "El archivo está vacío.",
  "error.image_too_large": "La imagen ocupa más de 20 MB.",
  "error.not_an_image": "El archivo no es una imagen PNG o JPEG.",
  "error.image_unsupported":
    "Este tipo de imagen no se puede usar: elige un PNG o un JPEG (no GIF, WebP, HEIC, BMP ni SVG).",
  "error.image_malformed": "La imagen está dañada o incompleta.",
  "error.image_dimensions_too_large":
    "La imagen tiene demasiados píxeles (como máximo 16.384 por lado y 50 megapíxeles).",

  "action.add_image": "Imagen «{file}» añadida",
};
