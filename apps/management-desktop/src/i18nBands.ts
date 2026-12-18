// UI strings of bands in the app (M3.3h): the welcome screen, creating a band, the band name in
// the settings, the empty band and the undo text. Merged into the tables of i18n.ts. Every
// locale is typed against the `en` keys. fr/it/es: drafts – native-speaker review required
// before release (ADR-0016).

export const bandsEn = {
  "band.create": "Create a band",
  "band.createMenu": "Create a band…",
  "undo.createBandRefused":
    "Undo cannot remove “{band}” any more: the band already has data (songs, pages, sets …) or was changed. Deleting a band is not available yet.",
  "action.create_band": "Band “{band}” created",

  "welcome.title": "Welcome to Centerstage",
  "welcome.text":
    "Centerstage keeps your band's songs, lyrics and set lists on this computer. Start with a band of your own, or bring in band data you already have.",
  "welcome.createHint":
    "A new, empty band on this computer. Then add songs and their pages. Sharing it with the other members comes later.",
  "welcome.importHint": "Band data from a folder, for example from another Centerstage computer.",

  "createBand.title": "Create a band",
  "createBand.intro": "You can change the name and these settings later in Settings.",
  "createBand.name": "Band name",
  "createBand.sameName":
    "Another band on this computer has this name. That is allowed – each band stays separate.",
  "createBand.locale": "Language of the band",
  "createBand.localeHint": "Used on the band's stage display.",
  "createBand.create": "Create band",
  "createBand.creating": "Creating…",
  "createBand.cancel": "Cancel",

  "settings.bandName": "Band name",
  "settings.bandNameHint": "Enter or leaving the field saves the name, Escape restores it.",
  "settings.bandNameStale":
    "The band settings were changed elsewhere. The current settings are shown; your typed name is kept – press Enter to save it again.",

  "library.emptyBandTitle": "This band has no songs yet",
  "library.emptyBandNewSong": "Create the first one with “New song”.",
  "library.emptyBandImportText":
    "To bring in lyrics from a text or ChordPro file, open the song's pages (“Pages…”) and choose “Import text…”.",
} as const;

export type BandsKey = keyof typeof bandsEn;

export const bandsDe: Record<BandsKey, string> = {
  "band.create": "Band anlegen",
  "band.createMenu": "Band anlegen…",
  "undo.createBandRefused":
    "Rückgängig kann „{band}“ nicht mehr entfernen: Die Band hat schon Daten (Songs, Seiten, Sets …) oder wurde geändert. Bands löschen ist noch nicht möglich.",
  "action.create_band": "Band „{band}“ angelegt",

  "welcome.title": "Willkommen bei Centerstage",
  "welcome.text":
    "Centerstage verwaltet die Songs, Texte und Setlisten deiner Band auf diesem Computer. Leg eine eigene Band an oder übernimm Banddaten, die du schon hast.",
  "welcome.createHint":
    "Eine neue, leere Band auf diesem Computer. Danach Songs und ihre Seiten anlegen. Das Teilen mit den anderen Mitgliedern kommt später.",
  "welcome.importHint":
    "Banddaten aus einem Ordner, zum Beispiel von einem anderen Centerstage-Computer.",

  "createBand.title": "Band anlegen",
  "createBand.intro": "Name und Einstellungen kannst du später unter Einstellungen ändern.",
  "createBand.name": "Name der Band",
  "createBand.sameName":
    "Eine andere Band auf diesem Computer hat diesen Namen. Das ist erlaubt – jede Band bleibt getrennt.",
  "createBand.locale": "Sprache der Band",
  "createBand.localeHint": "Gilt für die Bühnenanzeige der Band.",
  "createBand.create": "Band anlegen",
  "createBand.creating": "Wird angelegt…",
  "createBand.cancel": "Abbrechen",

  "settings.bandName": "Name der Band",
  "settings.bandNameHint":
    "Enter oder Verlassen des Felds speichert den Namen, Escape stellt ihn wieder her.",
  "settings.bandNameStale":
    "Die Einstellungen der Band wurden anderswo geändert. Die aktuellen Einstellungen werden angezeigt; dein eingegebener Name bleibt – drücke Enter, um ihn erneut zu speichern.",

  "library.emptyBandTitle": "Diese Band hat noch keine Songs",
  "library.emptyBandNewSong": "Leg den ersten mit „Neuer Song“ an.",
  "library.emptyBandImportText":
    "Um Texte aus einer Text- oder ChordPro-Datei zu übernehmen, öffne die Seiten des Songs („Seiten…“) und wähle „Text importieren…“.",
};

export const bandsFr: Record<BandsKey, string> = {
  "band.create": "Créer un groupe",
  "band.createMenu": "Créer un groupe…",
  "undo.createBandRefused":
    "L’annulation ne peut plus supprimer « {band} » : le groupe contient déjà des données (morceaux, pages, sets …) ou a été modifié. La suppression d’un groupe n’est pas encore disponible.",
  "action.create_band": "Groupe « {band} » créé",

  "welcome.title": "Bienvenue dans Centerstage",
  "welcome.text":
    "Centerstage conserve les morceaux, paroles et listes de morceaux de votre groupe sur cet ordinateur. Commencez par votre propre groupe ou importez des données de groupe existantes.",
  "welcome.createHint":
    "Un nouveau groupe vide sur cet ordinateur. Ajoutez ensuite des morceaux et leurs pages. Le partage avec les autres membres viendra plus tard.",
  "welcome.importHint":
    "Des données de groupe depuis un dossier, par exemple d’un autre ordinateur Centerstage.",

  "createBand.title": "Créer un groupe",
  "createBand.intro": "Vous pourrez modifier le nom et ces réglages plus tard dans Réglages.",
  "createBand.name": "Nom du groupe",
  "createBand.sameName":
    "Un autre groupe sur cet ordinateur porte ce nom. C’est permis – chaque groupe reste séparé.",
  "createBand.locale": "Langue du groupe",
  "createBand.localeHint": "Utilisée sur l’affichage de scène du groupe.",
  "createBand.create": "Créer le groupe",
  "createBand.creating": "Création…",
  "createBand.cancel": "Annuler",

  "settings.bandName": "Nom du groupe",
  "settings.bandNameHint": "Entrée ou quitter le champ enregistre le nom, Échap le rétablit.",
  "settings.bandNameStale":
    "Les réglages du groupe ont été modifiés ailleurs. Les réglages actuels sont affichés ; le nom saisi est conservé – appuyez sur Entrée pour l’enregistrer de nouveau.",

  "library.emptyBandTitle": "Ce groupe n’a pas encore de morceau",
  "library.emptyBandNewSong": "Créez le premier avec « Nouveau morceau ».",
  "library.emptyBandImportText":
    "Pour reprendre des paroles d’un fichier texte ou ChordPro, ouvrez les pages du morceau (« Pages… ») et choisissez « Importer un texte… ».",
};

export const bandsIt: Record<BandsKey, string> = {
  "band.create": "Crea una band",
  "band.createMenu": "Crea una band…",
  "undo.createBandRefused":
    "Annulla non può più rimuovere “{band}”: la band ha già dei dati (brani, pagine, scalette …) o è stata modificata. Eliminare una band non è ancora possibile.",
  "action.create_band": "Band “{band}” creata",

  "welcome.title": "Benvenuto in Centerstage",
  "welcome.text":
    "Centerstage conserva brani, testi e scalette della tua band su questo computer. Inizia con una band tua o importa dati di band che hai già.",
  "welcome.createHint":
    "Una nuova band vuota su questo computer. Poi aggiungi brani e le loro pagine. La condivisione con gli altri membri arriverà più avanti.",
  "welcome.importHint":
    "Dati di band da una cartella, per esempio da un altro computer Centerstage.",

  "createBand.title": "Crea una band",
  "createBand.intro": "Potrai cambiare il nome e queste impostazioni più tardi in Impostazioni.",
  "createBand.name": "Nome della band",
  "createBand.sameName":
    "Un’altra band su questo computer ha questo nome. È permesso – ogni band resta separata.",
  "createBand.locale": "Lingua della band",
  "createBand.localeHint": "Usata sul display di palco della band.",
  "createBand.create": "Crea band",
  "createBand.creating": "Creazione…",
  "createBand.cancel": "Annulla",

  "settings.bandName": "Nome della band",
  "settings.bandNameHint": "Invio o uscire dal campo salva il nome, Esc lo ripristina.",
  "settings.bandNameStale":
    "Le impostazioni della band sono state cambiate altrove. Sono mostrate quelle attuali; il nome digitato resta – premi Invio per salvarlo di nuovo.",

  "library.emptyBandTitle": "Questa band non ha ancora brani",
  "library.emptyBandNewSong": "Crea il primo con “Nuovo brano”.",
  "library.emptyBandImportText":
    "Per importare testi da un file di testo o ChordPro, apri le pagine del brano (“Pagine…”) e scegli “Importa testo…”.",
};

export const bandsEs: Record<BandsKey, string> = {
  "band.create": "Crear una banda",
  "band.createMenu": "Crear una banda…",
  "undo.createBandRefused":
    "Deshacer ya no puede quitar «{band}»: la banda ya tiene datos (canciones, páginas, sets …) o se cambió. Aún no se puede eliminar una banda.",
  "action.create_band": "Banda «{band}» creada",

  "welcome.title": "Bienvenido a Centerstage",
  "welcome.text":
    "Centerstage guarda las canciones, letras y listas de tu banda en este ordenador. Empieza con tu propia banda o trae datos de banda que ya tengas.",
  "welcome.createHint":
    "Una banda nueva y vacía en este ordenador. Después añade canciones y sus páginas. Compartirla con los demás miembros llegará más adelante.",
  "welcome.importHint":
    "Datos de banda desde una carpeta, por ejemplo de otro ordenador con Centerstage.",

  "createBand.title": "Crear una banda",
  "createBand.intro": "Puedes cambiar el nombre y estos ajustes más tarde en Ajustes.",
  "createBand.name": "Nombre de la banda",
  "createBand.sameName":
    "Otra banda de este ordenador tiene este nombre. Está permitido: cada banda sigue separada.",
  "createBand.locale": "Idioma de la banda",
  "createBand.localeHint": "Se usa en la pantalla de escenario de la banda.",
  "createBand.create": "Crear banda",
  "createBand.creating": "Creando…",
  "createBand.cancel": "Cancelar",

  "settings.bandName": "Nombre de la banda",
  "settings.bandNameHint": "Intro o salir del campo guarda el nombre, Esc lo restablece.",
  "settings.bandNameStale":
    "Los ajustes de la banda se cambiaron en otro lugar. Se muestran los actuales; el nombre escrito se mantiene: pulsa Intro para guardarlo de nuevo.",

  "library.emptyBandTitle": "Esta banda aún no tiene canciones",
  "library.emptyBandNewSong": "Crea la primera con «Nueva canción».",
  "library.emptyBandImportText":
    "Para traer letras de un archivo de texto o ChordPro, abre las páginas de la canción («Páginas…») y elige «Importar texto…».",
};
