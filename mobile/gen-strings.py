"""Textes des applications mobiles (Android et iOS). Relancer après modification."""
import io
import os

HERE = os.path.dirname(os.path.abspath(__file__))
KEYS = ['hint', 'tabs', 'newtab', 'reload', 'forward', 'addbm', 'bookmarks', 'history', 'share', 'desktop', 'engine',
        'clear', 'updates', 'about', 'empty', 'cleared', 'added', 'close', 'remove', 'cancel', 'download', 'local', 'menu', 'back',
        'allow', 'block', 'camera', 'microphone', 'location', 'insecure', 'loadfail', 'downloadfail', 'saved', 'ok']
TEXT = {
    'en': ['Search or enter address', 'Tabs', 'New tab', 'Reload', 'Forward', 'Add bookmark', 'Bookmarks', 'History', 'Share', 'Desktop site', 'Search engine', 'Clear browsing data', 'Check for updates', 'About', 'Nothing here yet', 'Data cleared', 'Bookmark added', 'Close', 'Remove', 'Cancel', 'Download started', 'Local browser: no account, no cloud.', 'Menu', 'Back',
           'Allow', 'Block', 'This site wants to use your camera.', 'This site wants to use your microphone.', 'This site wants to know your location.', 'Insecure connection blocked (invalid certificate).', 'Unable to load this page.', 'Download failed', 'Saved to downloads', 'OK'],
    'fr': ['Rechercher ou saisir une adresse', 'Onglets', 'Nouvel onglet', 'Actualiser', 'Suivant', 'Ajouter aux favoris', 'Favoris', 'Historique', 'Partager', 'Version ordinateur', 'Moteur de recherche', 'Effacer les données de navigation', 'Vérifier les mises à jour', 'À propos', 'Rien pour le moment', 'Données effacées', 'Favori ajouté', 'Fermer', 'Supprimer', 'Annuler', 'Téléchargement lancé', 'Navigateur local : sans compte ni cloud.', 'Menu', 'Retour',
           'Autoriser', 'Bloquer', 'Ce site veut utiliser votre caméra.', 'Ce site veut utiliser votre micro.', 'Ce site veut connaître votre position.', 'Connexion non sécurisée bloquée (certificat invalide).', 'Impossible de charger cette page.', 'Échec du téléchargement', 'Enregistré dans les téléchargements', 'OK'],
    'es': ['Buscar o escribir una dirección', 'Pestañas', 'Nueva pestaña', 'Recargar', 'Adelante', 'Añadir a marcadores', 'Marcadores', 'Historial', 'Compartir', 'Versión de escritorio', 'Motor de búsqueda', 'Borrar datos de navegación', 'Buscar actualizaciones', 'Acerca de', 'Todavía no hay nada', 'Datos borrados', 'Marcador añadido', 'Cerrar', 'Eliminar', 'Cancelar', 'Descarga iniciada', 'Navegador local: sin cuenta ni nube.', 'Menú', 'Atrás',
           'Permitir', 'Bloquear', 'Este sitio quiere usar la cámara.', 'Este sitio quiere usar el micrófono.', 'Este sitio quiere conocer tu ubicación.', 'Conexión no segura bloqueada (certificado no válido).', 'No se puede cargar esta página.', 'Error en la descarga', 'Guardado en descargas', 'OK'],
    'de': ['Suchen oder Adresse eingeben', 'Tabs', 'Neuer Tab', 'Neu laden', 'Vorwärts', 'Lesezeichen hinzufügen', 'Lesezeichen', 'Verlauf', 'Teilen', 'Desktop-Website', 'Suchmaschine', 'Browserdaten löschen', 'Nach Updates suchen', 'Über', 'Noch nichts vorhanden', 'Daten gelöscht', 'Lesezeichen hinzugefügt', 'Schließen', 'Entfernen', 'Abbrechen', 'Download gestartet', 'Lokaler Browser: kein Konto, keine Cloud.', 'Menü', 'Zurück',
           'Zulassen', 'Blockieren', 'Diese Website möchte die Kamera verwenden.', 'Diese Website möchte das Mikrofon verwenden.', 'Diese Website möchte Ihren Standort erfahren.', 'Unsichere Verbindung blockiert (ungültiges Zertifikat).', 'Diese Seite kann nicht geladen werden.', 'Download fehlgeschlagen', 'In Downloads gespeichert', 'OK'],
}


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with io.open(path, 'w', encoding='utf-8', newline='\n') as f:
        f.write(text)


def android(value):
    return value.replace('&', '&amp;').replace('<', '&lt;').replace("'", "\\'")


for lang, values in TEXT.items():
    assert len(values) == len(KEYS), lang
    folder = 'values' if lang == 'en' else 'values-' + lang
    write(os.path.join(HERE, 'android', 'res', folder, 'strings.xml'),
          '<resources>\n' + ''.join(f'  <string name="{k}">{android(v)}</string>\n' for k, v in zip(KEYS, values)) + '</resources>\n')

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
