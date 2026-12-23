// Généré par mobile/gen-strings.py.
import Foundation

let strings: [String: [String: String]] = [
  "en": ["hint": "Search or enter address", "tabs": "Tabs", "newtab": "New tab", "reload": "Reload", "forward": "Forward", "addbm": "Add bookmark", "bookmarks": "Bookmarks", "history": "History", "share": "Share", "desktop": "Desktop site", "engine": "Search engine", "clear": "Clear browsing data", "updates": "Check for updates", "about": "About", "empty": "Nothing here yet", "cleared": "Data cleared", "added": "Bookmark added", "close": "Close", "remove": "Remove", "cancel": "Cancel", "download": "Download started", "local": "Local browser: no account, no cloud.", "menu": "Menu", "back": "Back"],
  "fr": ["hint": "Rechercher ou saisir une adresse", "tabs": "Onglets", "newtab": "Nouvel onglet", "reload": "Actualiser", "forward": "Suivant", "addbm": "Ajouter aux favoris", "bookmarks": "Favoris", "history": "Historique", "share": "Partager", "desktop": "Version ordinateur", "engine": "Moteur de recherche", "clear": "Effacer les données de navigation", "updates": "Vérifier les mises à jour", "about": "À propos", "empty": "Rien pour le moment", "cleared": "Données effacées", "added": "Favori ajouté", "close": "Fermer", "remove": "Supprimer", "cancel": "Annuler", "download": "Téléchargement lancé", "local": "Navigateur local : sans compte ni cloud.", "menu": "Menu", "back": "Retour"],
  "es": ["hint": "Buscar o escribir una dirección", "tabs": "Pestañas", "newtab": "Nueva pestaña", "reload": "Recargar", "forward": "Adelante", "addbm": "Añadir a marcadores", "bookmarks": "Marcadores", "history": "Historial", "share": "Compartir", "desktop": "Versión de escritorio", "engine": "Motor de búsqueda", "clear": "Borrar datos de navegación", "updates": "Buscar actualizaciones", "about": "Acerca de", "empty": "Todavía no hay nada", "cleared": "Datos borrados", "added": "Marcador añadido", "close": "Cerrar", "remove": "Eliminar", "cancel": "Cancelar", "download": "Descarga iniciada", "local": "Navegador local: sin cuenta ni nube.", "menu": "Menú", "back": "Atrás"],
  "de": ["hint": "Suchen oder Adresse eingeben", "tabs": "Tabs", "newtab": "Neuer Tab", "reload": "Neu laden", "forward": "Vorwärts", "addbm": "Lesezeichen hinzufügen", "bookmarks": "Lesezeichen", "history": "Verlauf", "share": "Teilen", "desktop": "Desktop-Website", "engine": "Suchmaschine", "clear": "Browserdaten löschen", "updates": "Nach Updates suchen", "about": "Über", "empty": "Noch nichts vorhanden", "cleared": "Daten gelöscht", "added": "Lesezeichen hinzugefügt", "close": "Schließen", "remove": "Entfernen", "cancel": "Abbrechen", "download": "Download gestartet", "local": "Lokaler Browser: kein Konto, keine Cloud.", "menu": "Menü", "back": "Zurück"],
]

let appLanguage: String = {
  let code = String((Locale.preferredLanguages.first ?? "en").prefix(2))
  return strings[code] != nil ? code : "en"
}()

func L(_ key: String) -> String { strings[appLanguage]?[key] ?? key }
