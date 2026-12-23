"""Textes des applications mobiles (Android et iOS). Relancer après modification."""
import io
import os

HERE = os.path.dirname(os.path.abspath(__file__))
KEYS = ['hint', 'tabs', 'newtab', 'reload', 'forward', 'addbm', 'bookmarks', 'history', 'share', 'desktop', 'engine',
        'clear', 'updates', 'about', 'empty', 'cleared', 'added', 'close', 'remove', 'cancel', 'download', 'local', 'menu', 'back']
TEXT = {
    'en': ['Search or enter address', 'Tabs', 'New tab', 'Reload', 'Forward', 'Add bookmark', 'Bookmarks', 'History', 'Share', 'Desktop site', 'Search engine', 'Clear browsing data', 'Check for updates', 'About', 'Nothing here yet', 'Data cleared', 'Bookmark added', 'Close', 'Remove', 'Cancel', 'Download started', 'Local browser: no account, no cloud.', 'Menu', 'Back'],
    'fr': ['Rechercher ou saisir une adresse', 'Onglets', 'Nouvel onglet', 'Actualiser', 'Suivant', 'Ajouter aux favoris', 'Favoris', 'Historique', 'Partager', 'Version ordinateur', 'Moteur de recherche', 'Effacer les données de navigation', 'Vérifier les mises à jour', 'À propos', 'Rien pour le moment', 'Données effacées', 'Favori ajouté', 'Fermer', 'Supprimer', 'Annuler', 'Téléchargement lancé', 'Navigateur local : sans compte ni cloud.', 'Menu', 'Retour'],
    'es': ['Buscar o escribir una dirección', 'Pestañas', 'Nueva pestaña', 'Recargar', 'Adelante', 'Añadir a marcadores', 'Marcadores', 'Historial', 'Compartir', 'Versión de escritorio', 'Motor de búsqueda', 'Borrar datos de navegación', 'Buscar actualizaciones', 'Acerca de', 'Todavía no hay nada', 'Datos borrados', 'Marcador añadido', 'Cerrar', 'Eliminar', 'Cancelar', 'Descarga iniciada', 'Navegador local: sin cuenta ni nube.', 'Menú', 'Atrás'],
    'de': ['Suchen oder Adresse eingeben', 'Tabs', 'Neuer Tab', 'Neu laden', 'Vorwärts', 'Lesezeichen hinzufügen', 'Lesezeichen', 'Verlauf', 'Teilen', 'Desktop-Website', 'Suchmaschine', 'Browserdaten löschen', 'Nach Updates suchen', 'Über', 'Noch nichts vorhanden', 'Daten gelöscht', 'Lesezeichen hinzugefügt', 'Schließen', 'Entfernen', 'Abbrechen', 'Download gestartet', 'Lokaler Browser: kein Konto, keine Cloud.', 'Menü', 'Zurück'],
}


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with io.open(path, 'w', encoding='utf-8', newline='\n') as f:
        f.write(text)


for lang, values in TEXT.items():
    assert len(values) == len(KEYS), lang
    folder = 'values' if lang == 'en' else 'values-' + lang
    write(os.path.join(HERE, 'android', 'res', folder, 'strings.xml'),
          '<resources>\n' + ''.join(f'  <string name="{k}">{v}</string>\n' for k, v in zip(KEYS, values)) + '</resources>\n')

swift = '// Généré par mobile/gen-strings.py.\nimport Foundation\n\nlet strings: [String: [String: String]] = [\n'
for lang, values in TEXT.items():
    swift += '  "%s": [%s],\n' % (lang, ', '.join(f'"{k}": "{v}"' for k, v in zip(KEYS, values)))
swift += ''']

let appLanguage: String = {
  let code = String((Locale.preferredLanguages.first ?? "en").prefix(2))
  return strings[code] != nil ? code : "en"
}()

func L(_ key: String) -> String { strings[appLanguage]?[key] ?? key }
'''
write(os.path.join(HERE, 'ios', 'Strings.swift'), swift)
