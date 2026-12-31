# Changelog

## 0.8.0

- Nouveau design, paramètres réorganisés, barre d'outils personnalisable / New design, reorganised settings, customisable toolbar
- Traduction des pages et de la sélection / Page and selection translation
- Mode développeur avec journal / Developer mode with log
- Import des favoris corrigé (barre, compte Google) / Bookmark import fixes (bar, Google account)
- Assistant IA désactivé par défaut / AI assistant off by default
- L'installateur Windows ajoute WebView2 s'il manque / Windows installer adds WebView2 when missing

## 0.7.1 — correctif sélecteur de fichiers & import CSV / file picker & CSV import fix

- Sélecteur de fichiers natif (Explorateur Windows `IFileOpenDialog` avec repli `GetOpenFileNameW`, Linux `zenity`/`kdialog`, macOS `osascript`) pour l'import de mots de passe CSV, de favoris HTML et les fonds d'écran / Native file picker dialog (Windows `IFileOpenDialog` with `GetOpenFileNameW` fallback, Linux `zenity`/`kdialog`, macOS `osascript`) for CSV password import, HTML bookmark import and wallpapers
- Import CSV des mots de passe : prise en charge du BOM UTF-8, des encodages UTF-16/Latin-1 et du séparateur `;` (exports Excel) / Password CSV import: added support for UTF-8 BOM, UTF-16/Latin-1 encodings and semicolon `;` separator (Excel exports)

## 0.7.0 — toutes les plateformes / all platforms

- Windows x64, x86, ARM64 (installateurs, portables, installateur universel) / installers, portable builds, universal installer
- macOS Apple Silicon, Intel, universel / universal
- Linux x64, x86, ARM64, ARMv7 (Raspberry Pi)
- Application Android et iOS (édition mobile simplifiée) / Android and iOS apps (simplified mobile edition)
- Mode portable Windows / Windows portable mode

## 0.6.0 — première version publique / first public release

- Édition locale : compte, synchronisation et cloud retirés / Local edition: account, sync and cloud removed
- Interface en français, anglais, espagnol et allemand / UI in French, English, Spanish and German

## Versions précédentes (développement) / Earlier development versions

- **0.5.3** Import depuis Floorp, Zen, LibreWolf, Waterfox / Import from Floorp, Zen, LibreWolf, Waterfox
- **0.5.2** Import de favoris HTML, message clair si un antivirus bloque un profil / HTML bookmark import, clear antivirus message
- **0.5.1** Nouveau design / New design
- **0.5.0** Import d'autres navigateurs, chiffrement AES-256, code Windows, SmartScreen, passkeys / Browser import, AES-256 encryption, Windows PIN, SmartScreen, passkeys
- **0.4.2** Favicons, couleur libre du navigateur / Favicons, custom browser color
- **0.4.1** Fermer le dernier onglet quitte / Closing the last tab quits
- **0.2.1 – 0.4.0** Onglets, favoris, historique, mots de passe, extensions, assistant IA / Tabs, bookmarks, history, passwords, extensions, AI assistant
